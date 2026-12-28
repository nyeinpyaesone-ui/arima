//! AP payment controls: approval rules, payment approval/reject with segregation of duties,
//! holds and vendor bank-detail verification.
//!
//! Supplier payments are created DRAFT (`finance_ops::create_supplier_payment`) and posted
//! through `settlement::post_supplier_payment`. This module adds the control layer:
//! configurable approval rules by amount threshold, single/dual approval with SoD
//! (requester != approver), holds with reason, and vendor bank-detail change verification.
//! Posting requires the payment to be approved (or auto-approved below threshold).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{AppState, domain};

use crate::validation::positive_decimal;

#[derive(Deserialize)]
struct ApprovalRuleInput {
    min_amount: String,
    max_amount: String,
    requires_dual_approval: Option<bool>,
    auto_approve: Option<bool>,
}

#[derive(Deserialize)]
struct ApproveInput {
    comment: Option<String>,
}

#[derive(Deserialize)]
struct HoldInput {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct VerifyBankDetailInput {
    decision: String, // VERIFIED or REJECTED
    comment: Option<String>,
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/finance/ap/approval-rules",
            get(list_approval_rules).post(create_approval_rule),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/approve",
            post(approve_payment),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/reject",
            post(reject_payment),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/hold",
            post(hold_payment),
        )
        .route(
            "/finance/supplier-payments/{payment_id}/release-hold",
            post(release_hold),
        )
        .route(
            "/finance/ap/vendor-bank-detail-changes",
            get(list_vendor_bank_detail_changes),
        )
        .route(
            "/finance/ap/vendor-bank-detail-changes/{change_id}/verify",
            post(verify_vendor_bank_detail_change),
        )
}

/// Look up the active approval rule (narrowest matching amount range) for a payment.
/// Returns (rule_id, requires_dual_approval, auto_approve).
async fn matching_rule(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant: Uuid,
    amount: &str,
) -> Result<Option<(Uuid, bool, bool)>, StatusCode> {
    let row = sqlx::query(
        "SELECT id, requires_dual_approval, auto_approve
          FROM ap_payment_approval_rules
         WHERE tenant_id = $1
           AND is_active = true
           AND min_amount <= $2::numeric
           AND max_amount >= $2::numeric
         ORDER BY (max_amount - min_amount) ASC, created_at ASC
         LIMIT 1",
    )
    .bind(tenant)
    .bind(amount)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(row.map(|r| {
        (
            r.get::<Uuid, _>("id"),
            r.get::<bool, _>("requires_dual_approval"),
            r.get::<bool, _>("auto_approve"),
        )
    }))
}

fn required_approvals(requires_dual: bool) -> i64 {
    if requires_dual { 2 } else { 1 }
}

// Approval-rule minimum amounts historically accepted only "0" or "0.0000" as
// zero (plus any positive decimal); keep that exact contract instead of
// broadening it to every zero spelling.
fn approval_rule_min_amount(value: &str) -> bool {
    value == "0" || value == "0.0000" || positive_decimal(value)
}

async fn create_approval_rule(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ApprovalRuleInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.ap.approval_rules.configure").await
    {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    if !approval_rule_min_amount(&input.min_amount) || !positive_decimal(&input.max_amount) {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "min_amount must be a nonnegative decimal and max_amount a positive decimal",
        );
    }
    let min = input.min_amount.trim();
    let max = input.max_amount.trim();
    let id = Uuid::new_v4();
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.ap.approval_rules.configure") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let dual = input.requires_dual_approval.unwrap_or(false);
    let auto = input.auto_approve.unwrap_or(false);
    let req = json!({"min_amount":min,"max_amount":max,"requires_dual_approval":dual,"auto_approve":auto});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let result = sqlx::query(
        "INSERT INTO ap_payment_approval_rules(id,tenant_id,min_amount,max_amount,requires_dual_approval,auto_approve,created_by)
          VALUES($1,$2,$3::numeric,$4::numeric,$5,$6,$7)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(min)
    .bind(max)
    .bind(dual)
    .bind(auto)
    .bind(p.user_id)
    .execute(&mut *tx)
    .await;
    if result.is_err() {
        return domain::error_response(
            StatusCode::CONFLICT,
            "approval rule overlaps an existing range for this tenant",
        )
        .into_response();
    }
    let response = json!({"id":id,"min_amount":min,"max_amount":max,"requires_dual_approval":dual,"auto_approve":auto,"is_active":true});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "ap_approval_rule.created",
        "ap_payment_approval_rule",
        id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 201, response.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::CREATED, Json(response)).into_response()
}

async fn list_approval_rules(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.ap.approval_rules.configure").await
    {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.ap.approval_rules.configure") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows = sqlx::query(
        "SELECT id,min_amount::text AS min_amount,max_amount::text AS max_amount,requires_dual_approval,auto_approve,is_active,created_at::text AS created_at
          FROM ap_payment_approval_rules
         WHERE tenant_id = $1
         ORDER BY min_amount, max_amount",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id"),
                        "min_amount": r.get::<String, _>("min_amount"),
                        "max_amount": r.get::<String, _>("max_amount"),
                        "requires_dual_approval": r.get::<bool, _>("requires_dual_approval"),
                        "auto_approve": r.get::<bool, _>("auto_approve"),
                        "is_active": r.get::<bool, _>("is_active"),
                        "created_at": r.get::<String, _>("created_at"),
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn approve_payment(
    Path(payment_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ApproveInput>,
) -> Response {
    vote_on_payment(
        s,
        h,
        payment_id,
        input.comment,
        "APPROVED",
        "finance.supplier_payments.approve",
        "payment.approved",
    )
    .await
}

async fn reject_payment(
    Path(payment_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<ApproveInput>,
) -> Response {
    vote_on_payment(
        s,
        h,
        payment_id,
        input.comment,
        "REJECTED",
        "finance.supplier_payments.approve",
        "payment.rejected",
    )
    .await
}

async fn vote_on_payment(
    s: AppState,
    h: HeaderMap,
    payment_id: Uuid,
    comment: Option<String>,
    decision: &str,
    permission: &str,
    audit_action: &str,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    // Authenticate first so p.tenant_id is available to set RLS before the in-transaction check.
    let p = match domain::require_principal(&h, &pool, permission).await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let comment = comment.unwrap_or_default().trim().to_owned();
    if comment.len() > 1000 {
        return domain::error_response(StatusCode::BAD_REQUEST, "comment is too long");
    }
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, permission) {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let req = json!({"payment_id":payment_id,"decision":decision,"comment":comment});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    // Lock the payment and reject if not in a votable state.
    let row = sqlx::query(
        "SELECT id,tenant_id,created_by,status,approval_status FROM supplier_payments
          WHERE id=$1 FOR UPDATE",
    )
    .bind(payment_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let payment_tenant: Uuid = row.get("tenant_id");
    if payment_tenant != p.tenant_id {
        return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
    }
    let payment_status: String = row.get("status");
    let approval_status: String = row.get("approval_status");
    let created_by: Uuid = row.get("created_by");
    if payment_status != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only a draft supplier payment can be approved or rejected",
        )
        .into_response();
    }
    if approval_status != "PENDING" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "payment already has a non-pending approval decision",
        )
        .into_response();
    }
    // Segregation of duties: the approver cannot be the payment creator.
    if p.user_id == created_by {
        return domain::error_response(
            StatusCode::FORBIDDEN,
            "payment creator cannot approve or reject their own payment",
        )
        .into_response();
    }
    // One decision per approver per payment.
    let existing = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM ap_payment_approvals
                      WHERE tenant_id=$1 AND payment_id=$2 AND approver_id=$3 AND decision=$4)",
    )
    .bind(p.tenant_id)
    .bind(payment_id)
    .bind(p.user_id)
    .bind(decision)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(existing, Ok(false)) {
        return domain::error_response(
            StatusCode::CONFLICT,
            "approver has already recorded this decision on the payment",
        )
        .into_response();
    }
    let id = Uuid::new_v4();
    if sqlx::query(
        "INSERT INTO ap_payment_approvals(id,tenant_id,payment_id,approver_id,decision,comment)
          VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(payment_id)
    .bind(p.user_id)
    .bind(decision)
    .bind(&comment)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "payment approval could not be recorded",
        )
        .into_response();
    }
    // Recompute the payment's aggregate approval status.
    let new_status = match recompute_approval_status(&mut tx, payment_id, p.user_id).await {
        Ok(s) => s,
        Err(status) => return domain::error_response(status, "approval status recompute failed"),
    };
    let response = json!({"id":payment_id,"decision":decision,"approval_status":new_status});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        audit_action,
        "supplier_payment",
        payment_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::OK, Json(response)).into_response()
}

// Recompute supplier_payments.approval_status based on recorded approvals and the matching rule.
// Returns the new approval_status string.
async fn recompute_approval_status(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    payment_id: Uuid,
    approved_by: Uuid,
) -> Result<String, StatusCode> {
    let row = sqlx::query(
        "SELECT tenant_id, amount::text AS amount, status FROM supplier_payments WHERE id=$1 FOR UPDATE",
    )
    .bind(payment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let tenant: Uuid = row.get("tenant_id");
    let amount: String = row.get("amount");
    let status: String = row.get("status");
    if status != "DRAFT" {
        return Ok(status);
    }
    let rule = matching_rule(tx, tenant, &amount).await?;
    let (requires_dual, auto) = match rule {
        Some((_id, dual, auto)) => (dual, auto),
        None => (false, true),
    };
    if auto {
        // An explicit rejection must never be overridden by auto-approval. Check for
        // any recorded REJECTED decision before auto-approving; the non-auto path below
        // already honors rejections, so this keeps both branches consistent.
        let rejected_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ap_payment_approvals
              WHERE tenant_id=$1 AND payment_id=$2 AND decision='REJECTED'",
        )
        .bind(tenant)
        .bind(payment_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        if rejected_count > 0 {
            sqlx::query(
                "UPDATE supplier_payments SET approval_status='REJECTED', approved_by=NULL, approved_at=NULL WHERE id=$1",
            )
            .bind(payment_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            return Ok("REJECTED".to_owned());
        }
        sqlx::query(
            "UPDATE supplier_payments SET approval_status='APPROVED', approved_by=$2, approved_at=now() WHERE id=$1",
        )
        .bind(payment_id)
        .bind(approved_by)
        .execute(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        return Ok("APPROVED".to_owned());
    }
    let needed = required_approvals(requires_dual);
    let approved_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ap_payment_approvals
          WHERE tenant_id=$1 AND payment_id=$2 AND decision='APPROVED'",
    )
    .bind(tenant)
    .bind(payment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let rejected_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM ap_payment_approvals
          WHERE tenant_id=$1 AND payment_id=$2 AND decision='REJECTED'",
    )
    .bind(tenant)
    .bind(payment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let new_status = if rejected_count > 0 {
        "REJECTED"
    } else if approved_count >= needed {
        "APPROVED"
    } else {
        "PENDING"
    };
    if new_status == "APPROVED" {
        sqlx::query(
            "UPDATE supplier_payments SET approval_status='APPROVED', approved_by=$2, approved_at=now() WHERE id=$1",
        )
        .bind(payment_id)
        .bind(approved_by)
        .execute(&mut **tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    } else {
        sqlx::query("UPDATE supplier_payments SET approval_status=$1::text WHERE id=$2")
            .bind(new_status)
            .bind(payment_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    }
    Ok(new_status.to_owned())
}

async fn hold_payment(
    Path(payment_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<HoldInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.supplier_payments.hold").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let reason = input.reason.unwrap_or_default().trim().to_owned();
    if reason.is_empty() || reason.len() > 1000 {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "hold reason is required (1-1000 chars)",
        );
    }
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.supplier_payments.hold") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let req = json!({"payment_id":payment_id,"operation":"hold","reason":reason});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let row = sqlx::query(
        "SELECT tenant_id,status,approval_status FROM supplier_payments WHERE id=$1 FOR UPDATE",
    )
    .bind(payment_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let payment_tenant: Uuid = row.get("tenant_id");
    if payment_tenant != p.tenant_id {
        return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
    }
    let payment_status: String = row.get("status");
    let approval_status: String = row.get("approval_status");
    if payment_status != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only a draft supplier payment can be held",
        )
        .into_response();
    }
    if approval_status != "PENDING" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "payment cannot be held after an approval decision",
        )
        .into_response();
    }
    if sqlx::query(
        "UPDATE supplier_payments SET approval_status='HELD', hold_reason=$1, hold_by=$2 WHERE id=$3",
    )
    .bind(&reason)
    .bind(p.user_id)
    .bind(payment_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "payment hold could not be applied")
            .into_response();
    }
    let response =
        json!({"id":payment_id,"approval_status":"HELD","hold_reason":reason,"hold_by":p.user_id});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "payment.hold_applied",
        "supplier_payment",
        payment_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::OK, Json(response)).into_response()
}

async fn release_hold(
    Path(payment_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(_input): Json<HoldInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.supplier_payments.release_hold")
        .await
    {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.supplier_payments.release_hold") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let req = json!({"payment_id":payment_id,"operation":"release_hold"});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let row = sqlx::query(
        "SELECT tenant_id,status,approval_status,hold_by FROM supplier_payments WHERE id=$1 FOR UPDATE",
    )
    .bind(payment_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let payment_tenant: Uuid = row.get("tenant_id");
    if payment_tenant != p.tenant_id {
        return domain::error_response(StatusCode::NOT_FOUND, "supplier payment not found");
    }
    let payment_status: String = row.get("status");
    let approval_status: String = row.get("approval_status");
    let hold_by: Option<Uuid> = row.get("hold_by");
    if payment_status != "DRAFT" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "only a draft supplier payment can have a hold released",
        )
        .into_response();
    }
    if approval_status != "HELD" {
        return domain::error_response(StatusCode::CONFLICT, "payment is not on hold")
            .into_response();
    }
    // Segregation of duties: the user who placed the hold cannot release it.
    if hold_by == Some(p.user_id) {
        return domain::error_response(
            StatusCode::FORBIDDEN,
            "hold placer cannot release their own hold",
        )
        .into_response();
    }
    if sqlx::query(
        "UPDATE supplier_payments SET approval_status='PENDING', hold_reason=NULL, hold_by=NULL WHERE id=$1",
    )
    .bind(payment_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(StatusCode::CONFLICT, "payment hold could not be released")
            .into_response();
    }
    let response =
        json!({"id":payment_id,"approval_status":"PENDING","hold_reason":null,"hold_by":null});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "payment.hold_released",
        "supplier_payment",
        payment_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::OK, Json(response)).into_response()
}

async fn list_vendor_bank_detail_changes(State(s): State<AppState>, h: HeaderMap) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.ap.bank_details.verify").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.ap.bank_details.verify") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let rows = sqlx::query(
        "SELECT id,supplier_id,bank_account_id,status,verified_by,verified_at::text AS verified_at,created_by,created_at::text AS created_at
          FROM ap_vendor_bank_detail_changes
         WHERE tenant_id = $1
         ORDER BY created_at DESC",
    )
    .bind(p.tenant_id)
    .fetch_all(&mut *tx)
    .await;
    match rows {
        Ok(rows) => Json(Value::Array(
            rows.iter()
                .map(|r| {
                    json!({
                        "id": r.get::<Uuid, _>("id"),
                        "supplier_id": r.get::<Uuid, _>("supplier_id"),
                        "bank_account_id": r.get::<Uuid, _>("bank_account_id"),
                        "status": r.get::<String, _>("status"),
                        "verified_by": r
                            .try_get::<Option<Uuid>, _>("verified_by")
                            .ok()
                            .flatten()
                            .map(|u| u.to_string()),
                        "verified_at": r
                            .try_get::<Option<String>, _>("verified_at")
                            .ok()
                            .flatten(),
                        "created_by": r.get::<Uuid, _>("created_by").to_string(),
                        "created_at": r.get::<String, _>("created_at"),
                    })
                })
                .collect(),
        ))
        .into_response(),
        Err(_) => domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response(),
    }
}

async fn verify_vendor_bank_detail_change(
    Path(change_id): Path<Uuid>,
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<VerifyBankDetailInput>,
) -> Response {
    let Some(pool) = s.database else {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable");
    };
    let p = match domain::require_principal(&h, &pool, "finance.ap.bank_details.verify").await {
        Ok(p) => p,
        Err(e) => return e.into_response(),
    };
    let idem = match domain::idempotency_key(&h) {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "Idempotency-Key required").into_response(),
    };
    let decision = input.decision.trim().to_uppercase();
    if decision != "VERIFIED" && decision != "REJECTED" {
        return domain::error_response(
            StatusCode::BAD_REQUEST,
            "decision must be VERIFIED or REJECTED",
        );
    }
    let comment = input.comment.unwrap_or_default().trim().to_owned();
    if comment.len() > 1000 {
        return domain::error_response(StatusCode::BAD_REQUEST, "comment is too long");
    }
    let mut tx = match domain::begin_tenant(&pool, p.tenant_id).await {
        Ok(t) => t,
        Err(status) => {
            return domain::error_response(status, "database unavailable").into_response();
        }
    };
    let p = match domain::authorize_principal(&p, "finance.ap.bank_details.verify") {
        Ok(p) => p,
        Err(status) => {
            return domain::error_response(status, "authorization failed").into_response();
        }
    };
    let req = json!({"change_id":change_id,"decision":decision,"comment":comment});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &req).await {
        Ok(v) => v,
        Err(c) => return domain::error_response(c, "idempotency conflict").into_response(),
    };
    let iid = match claim.into_new_id() {
        Ok(value) => value,
        Err(response) => return response,
    };
    let row = sqlx::query(
        "SELECT tenant_id,status FROM ap_vendor_bank_detail_changes WHERE id=$1 FOR UPDATE",
    )
    .bind(change_id)
    .fetch_optional(&mut *tx)
    .await;
    let row = match row {
        Ok(Some(r)) => r,
        Ok(None) => {
            return domain::error_response(
                StatusCode::NOT_FOUND,
                "vendor bank-detail change not found",
            );
        }
        Err(_) => {
            return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
                .into_response();
        }
    };
    let change_tenant: Uuid = row.get("tenant_id");
    if change_tenant != p.tenant_id {
        return domain::error_response(
            StatusCode::NOT_FOUND,
            "vendor bank-detail change not found",
        );
    }
    let status: String = row.get("status");
    if status != "PENDING" {
        return domain::error_response(
            StatusCode::CONFLICT,
            "bank-detail change already has a decision",
        )
        .into_response();
    }
    let new_status = if decision == "VERIFIED" {
        "VERIFIED"
    } else {
        "REJECTED"
    };
    if sqlx::query(
        "UPDATE ap_vendor_bank_detail_changes SET status=$1, verified_by=$2, verified_at=now() WHERE id=$3",
    )
    .bind(new_status)
    .bind(p.user_id)
    .bind(change_id)
    .execute(&mut *tx)
    .await
    .is_err()
    {
        return domain::error_response(
            StatusCode::CONFLICT,
            "bank-detail change decision could not be recorded",
        )
        .into_response();
    }
    let response = json!({"id":change_id,"status":new_status,"verified_by":p.user_id.to_string()});
    if domain::audit(
        &mut tx,
        p.tenant_id,
        p.user_id,
        "ap_vendor_bank_detail_change.decided",
        "ap_vendor_bank_detail_change",
        change_id,
        response.clone(),
    )
    .await
    .is_err()
        || domain::complete_idempotency(&mut tx, iid, 200, response.clone())
            .await
            .is_err()
    {
        return domain::error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "audit/idempotency write failed",
        )
        .into_response();
    }
    if tx.commit().await.is_err() {
        return domain::error_response(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            .into_response();
    }
    (StatusCode::OK, Json(response)).into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        AppState, StatusCode, approval_rule_min_amount, positive_decimal, required_approvals,
        routes,
    };
    use crate::test_support::{connect_pools, seed_identity, send_json};
    use axum::{Router, http::Method};
    use serde_json::json;
    use sqlx::{PgPool, Row};
    use uuid::Uuid;

    async fn seed_creator(admin: &PgPool, tenant: Uuid) -> Uuid {
        let creator = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
             VALUES($1,$2,$3,'test-only','Payment creator')",
        )
        .bind(creator)
        .bind(tenant)
        .bind(format!("creator-{creator}@example.test"))
        .execute(admin)
        .await
        .expect("seed payment creator");
        creator
    }

    async fn seed_supplier(admin: &PgPool, tenant: Uuid) -> Uuid {
        let supplier = Uuid::new_v4();
        sqlx::query("INSERT INTO suppliers(id,tenant_id,code,name) VALUES($1,$2,$3,'AP fixture')")
            .bind(supplier)
            .bind(tenant)
            .bind(format!("SUP-{}", supplier.simple()))
            .execute(admin)
            .await
            .expect("seed supplier");
        supplier
    }

    async fn seed_approval_rule(
        admin: &PgPool,
        tenant: Uuid,
        created_by: Uuid,
        min_amount: &str,
        max_amount: &str,
        auto_approve: bool,
    ) {
        sqlx::query(
            "INSERT INTO ap_payment_approval_rules
                (id,tenant_id,min_amount,max_amount,requires_dual_approval,auto_approve,created_by)
             VALUES($1,$2,$3::numeric,$4::numeric,false,$5,$6)",
        )
        .bind(Uuid::new_v4())
        .bind(tenant)
        .bind(min_amount)
        .bind(max_amount)
        .bind(auto_approve)
        .bind(created_by)
        .execute(admin)
        .await
        .expect("seed approval rule");
    }

    async fn seed_supplier_payment(
        admin: &PgPool,
        tenant: Uuid,
        supplier: Uuid,
        created_by: Uuid,
        amount: &str,
    ) -> Uuid {
        let payment = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO supplier_payments
                (id,tenant_id,supplier_id,payment_number,currency,amount,paid_on,created_by)
             VALUES($1,$2,$3,$4,'MMK',$5::numeric,CURRENT_DATE,$6)",
        )
        .bind(payment)
        .bind(tenant)
        .bind(supplier)
        .bind(format!("PAY-{}", payment.simple()))
        .bind(amount)
        .bind(created_by)
        .execute(admin)
        .await
        .expect("seed supplier payment");
        payment
    }

    #[tokio::test]
    async fn auto_approve_never_overrides_rejection_or_allows_posting() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "ap-auto-reject",
            &[
                "finance.supplier_payments.approve",
                "finance.supplier_payments.post",
            ],
        )
        .await;
        let tenant = identity.tenant;
        let creator = seed_creator(&admin, tenant).await;
        let supplier = seed_supplier(&admin, tenant).await;
        seed_approval_rule(&admin, tenant, identity.user, "0", "1000", true).await;
        let payment = seed_supplier_payment(&admin, tenant, supplier, creator, "100.0000").await;
        let app = Router::new()
            .merge(routes())
            .merge(crate::settlement::routes())
            .with_state(AppState {
                database: Some(runtime.clone()),
                ..AppState::default()
            });

        let (status, rejected) = send_json(
            &app,
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/reject"),
            &identity.token,
            Some("ap-reject-auto-0001"),
            Some(json!({"comment": "explicit rejection"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "reject response: {rejected}");
        assert_eq!(rejected["decision"], "REJECTED");
        assert_eq!(rejected["approval_status"], "REJECTED");

        let row = sqlx::query(
            "SELECT approval_status,approved_by,approved_at IS NOT NULL AS has_approved_at
               FROM supplier_payments WHERE tenant_id=$1 AND id=$2",
        )
        .bind(tenant)
        .bind(payment)
        .fetch_one(&admin)
        .await
        .expect("read payment approval state");
        assert_eq!(row.get::<String, _>("approval_status"), "REJECTED");
        assert!(row.get::<Option<Uuid>, _>("approved_by").is_none());
        assert!(!row.get::<bool, _>("has_approved_at"));

        let (status, posting) = send_json(
            &app,
            Method::POST,
            &format!("/finance/supplier-payments/{payment}/post"),
            &identity.token,
            Some("ap-post-rejected-0001"),
            Some(json!({
                "bank_account_id": Uuid::new_v4(),
                "control_account_id": Uuid::new_v4(),
                "period_id": Uuid::new_v4(),
                "allocations": [{"invoice_id": Uuid::new_v4(), "amount": "100.0000"}]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "post response: {posting}");
        assert_eq!(
            posting["detail"],
            "payment was rejected and cannot be posted"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn approval_paths_record_approved_by_and_timestamp() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "ap-approved-by",
            &["finance.supplier_payments.approve"],
        )
        .await;
        let tenant = identity.tenant;
        let creator = seed_creator(&admin, tenant).await;
        let supplier = seed_supplier(&admin, tenant).await;
        seed_approval_rule(&admin, tenant, identity.user, "0", "1000", true).await;
        seed_approval_rule(&admin, tenant, identity.user, "1001", "2000", false).await;
        let auto_payment =
            seed_supplier_payment(&admin, tenant, supplier, creator, "100.0000").await;
        let manual_payment =
            seed_supplier_payment(&admin, tenant, supplier, creator, "1500.0000").await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });

        for (payment, key) in [
            (auto_payment, "ap-approve-auto-0001"),
            (manual_payment, "ap-approve-manual-0001"),
        ] {
            let (status, approved) = send_json(
                &app,
                Method::POST,
                &format!("/finance/supplier-payments/{payment}/approve"),
                &identity.token,
                Some(key),
                Some(json!({"comment": "approved"})),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "approve response: {approved}");
            assert_eq!(approved["approval_status"], "APPROVED");

            let row = sqlx::query(
                "SELECT approval_status,approved_by,approved_at IS NOT NULL AS has_approved_at
                   FROM supplier_payments WHERE tenant_id=$1 AND id=$2",
            )
            .bind(tenant)
            .bind(payment)
            .fetch_one(&admin)
            .await
            .expect("read approved payment state");
            assert_eq!(row.get::<String, _>("approval_status"), "APPROVED");
            assert_eq!(
                row.get::<Option<Uuid>, _>("approved_by"),
                Some(identity.user)
            );
            assert!(row.get::<bool, _>("has_approved_at"));
        }

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[tokio::test]
    async fn invalid_idempotency_key_is_rejected_before_body_validation() {
        let _guard = crate::auth::TEST_AUTH_ENV_LOCK.lock().await;
        let (admin, runtime) = connect_pools().await;
        let identity = seed_identity(
            &admin,
            "ap-idempotency",
            &["finance.ap.approval_rules.configure"],
        )
        .await;
        let app = Router::new().merge(routes()).with_state(AppState {
            database: Some(runtime.clone()),
            ..AppState::default()
        });
        let body = json!({
            "min_amount": "not-a-decimal",
            "max_amount": "not-a-decimal"
        });
        let (status, response) = send_json(
            &app,
            Method::POST,
            "/finance/ap/approval-rules",
            &identity.token,
            Some("short"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(response["detail"], "Idempotency-Key required");

        let (status, response) = send_json(
            &app,
            Method::POST,
            "/finance/ap/approval-rules",
            &identity.token,
            Some("ap-approval-rule-key-001"),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            response["detail"],
            "min_amount must be a nonnegative decimal and max_amount a positive decimal"
        );

        identity.finish().await;
        admin.close().await;
        runtime.close().await;
    }

    #[test]
    fn positive_decimal_rejects_invalid_and_negative() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("1250.2500"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("0.0000"));
        assert!(!positive_decimal("-1.00"));
        assert!(!positive_decimal("+1.00"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("1.00000"));
        assert!(!positive_decimal(".25"));
        assert!(!positive_decimal("1."));
    }

    #[test]
    fn approval_rule_min_amount_accepts_only_legacy_zero_shapes() {
        assert!(approval_rule_min_amount("0"));
        assert!(approval_rule_min_amount("0.0000"));
        assert!(approval_rule_min_amount("100"));
        assert!(approval_rule_min_amount("0.0001"));
        assert!(!approval_rule_min_amount("0.0"));
        assert!(!approval_rule_min_amount("0.00"));
        assert!(!approval_rule_min_amount("00"));
        assert!(!approval_rule_min_amount("0000"));
        assert!(!approval_rule_min_amount("0.00000"));
        assert!(!approval_rule_min_amount("-1"));
        assert!(!approval_rule_min_amount("abc"));
    }

    #[test]
    fn required_approvals_follows_dual_flag() {
        assert_eq!(required_approvals(false), 1);
        assert_eq!(required_approvals(true), 2);
    }
}
