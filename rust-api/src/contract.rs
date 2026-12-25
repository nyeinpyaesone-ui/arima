//! Contract-layer types aligned with `api/openapi.yaml`.

use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const REQUEST_ID_HEADER: &str = "x-request-id";
const MAX_REQUEST_ID_LEN: usize = 128;

#[cfg(test)]
const OPENAPI_SPEC: &str = include_str!("../../api/openapi.yaml");

pub(crate) fn error_code_for_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "INVALID_REQUEST",
        StatusCode::UNAUTHORIZED => "UNAUTHENTICATED",
        StatusCode::FORBIDDEN => "PERMISSION_DENIED",
        StatusCode::NOT_FOUND => "NOT_FOUND",
        StatusCode::METHOD_NOT_ALLOWED => "METHOD_NOT_ALLOWED",
        StatusCode::CONFLICT => "CONFLICT",
        StatusCode::UNPROCESSABLE_ENTITY => "VALIDATION_FAILED",
        StatusCode::TOO_MANY_REQUESTS => "RATE_LIMITED",
        StatusCode::INTERNAL_SERVER_ERROR => "INTERNAL_ERROR",
        StatusCode::BAD_GATEWAY => "BAD_GATEWAY",
        StatusCode::SERVICE_UNAVAILABLE => "SERVICE_UNAVAILABLE",
        StatusCode::GATEWAY_TIMEOUT => "GATEWAY_TIMEOUT",
        _ => "HTTP_ERROR",
    }
}

pub(crate) fn error_title_for_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "Bad request",
        StatusCode::UNAUTHORIZED => "Authentication required",
        StatusCode::FORBIDDEN => "Permission denied",
        StatusCode::NOT_FOUND => "Not found",
        StatusCode::METHOD_NOT_ALLOWED => "Method not allowed",
        StatusCode::CONFLICT => "Conflict",
        StatusCode::UNPROCESSABLE_ENTITY => "Unprocessable entity",
        StatusCode::TOO_MANY_REQUESTS => "Too many requests",
        StatusCode::INTERNAL_SERVER_ERROR => "Internal server error",
        StatusCode::BAD_GATEWAY => "Bad gateway",
        StatusCode::SERVICE_UNAVAILABLE => "Service unavailable",
        StatusCode::GATEWAY_TIMEOUT => "Gateway timeout",
        _ => "Request failed",
    }
}

pub(crate) fn normalize_request_id(headers: &HeaderMap) -> String {
    headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= MAX_REQUEST_ID_LEN
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                })
        })
        .map(str::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string())
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ErrorBody {
    r#type: &'static str,
    title: &'static str,
    status: u16,
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace_id: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ApiError {
    pub(crate) status: StatusCode,
    pub(crate) code: &'static str,
    pub(crate) title: &'static str,
    pub(crate) detail: Option<String>,
    pub(crate) trace_id: Option<String>,
}

impl ApiError {
    pub(crate) fn new(
        status: StatusCode,
        detail: Option<String>,
        trace_id: Option<String>,
    ) -> Self {
        Self {
            status,
            code: error_code_for_status(status),
            title: error_title_for_status(status),
            detail,
            trace_id,
        }
    }

    #[cfg(test)]
    pub(crate) fn forbidden(trace_id: Option<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "PERMISSION_DENIED",
            title: "Permission denied",
            detail: Some("The requested operation is not permitted.".to_owned()),
            trace_id,
        }
    }

    pub(crate) fn body(self) -> ErrorBody {
        ErrorBody {
            r#type: "about:blank",
            title: self.title,
            status: self.status.as_u16(),
            code: self.code,
            detail: self.detail,
            trace_id: self.trace_id,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status;
        (status, Json(self.body())).into_response()
    }
}

pub(crate) fn error_json(status: StatusCode, detail: &'static str) -> Json<Value> {
    Json(error_value(status, Some(detail.to_owned()), None))
}

pub(crate) fn error_value(
    status: StatusCode,
    detail: Option<String>,
    trace_id: Option<String>,
) -> Value {
    serde_json::to_value(ApiError::new(status, detail, trace_id).body())
        .unwrap_or_else(|_| json!({"status": status.as_u16()}))
}

pub(crate) fn error_response(status: StatusCode, detail: &'static str) -> Response {
    (status, error_json(status, detail)).into_response()
}

/// Add the stable error envelope to an existing JSON error body without removing
/// legacy fields such as `detail`, and bind `trace_id` to the current request id.
pub(crate) fn normalize_error_json(status: StatusCode, existing: Value, request_id: &str) -> Value {
    let mut object = match existing {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    object.entry("type").or_insert_with(|| json!("about:blank"));
    if !object.get("type").is_some_and(Value::is_string) {
        object.insert("type".to_owned(), json!("about:blank"));
    }
    object
        .entry("title")
        .or_insert_with(|| json!(error_title_for_status(status)));
    if !object.get("title").is_some_and(Value::is_string) {
        object.insert("title".to_owned(), json!(error_title_for_status(status)));
    }
    object.insert("status".to_owned(), json!(status.as_u16()));
    object
        .entry("code")
        .or_insert_with(|| json!(error_code_for_status(status)));
    if !object.get("code").is_some_and(Value::is_string) {
        object.insert("code".to_owned(), json!(error_code_for_status(status)));
    }
    object.insert("trace_id".to_owned(), json!(request_id));
    Value::Object(object)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PaginationRequest {
    pub(crate) cursor: Option<String>,
    pub(crate) limit: u8,
}

impl PaginationRequest {
    #[allow(dead_code)]
    pub(crate) fn validated(self) -> Result<Self, &'static str> {
        if !(1..=100).contains(&self.limit) {
            return Err("limit must be between 1 and 100");
        }
        if self.cursor.as_ref().is_some_and(|value| value.len() > 200) {
            return Err("cursor must be at most 200 characters");
        }
        Ok(self)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PaginationResponse<T> {
    pub(crate) items: Vec<T>,
    pub(crate) next_cursor: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct IdempotencyContext {
    pub(crate) key: String,
    pub(crate) request_hash: String,
}

impl IdempotencyContext {
    #[allow(dead_code)]
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        let length = self.key.trim().len();
        if !(8..=200).contains(&length) {
            return Err("idempotency key must contain 8 to 200 characters");
        }
        if self.request_hash.len() != 64
            || !self
                .request_hash
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("request hash must be a 64-character hex digest");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pagination_accepts_bounded_request() {
        let request = PaginationRequest {
            cursor: Some("cursor-1".to_owned()),
            limit: 100,
        };
        assert!(request.validated().is_ok());
    }

    #[test]
    fn pagination_rejects_out_of_range_values() {
        assert_eq!(
            PaginationRequest {
                cursor: None,
                limit: 0,
            }
            .validated(),
            Err("limit must be between 1 and 100")
        );
        assert_eq!(
            PaginationRequest {
                cursor: Some("x".repeat(201)),
                limit: 1,
            }
            .validated(),
            Err("cursor must be at most 200 characters")
        );
    }

    #[test]
    fn idempotency_context_validates_key_and_digest() {
        let valid = IdempotencyContext {
            key: "valid-key".to_owned(),
            request_hash: "a".repeat(64),
        };
        assert!(valid.validate().is_ok());

        let short_key = IdempotencyContext {
            key: "short".to_owned(),
            request_hash: "a".repeat(64),
        };
        assert_eq!(
            short_key.validate(),
            Err("idempotency key must contain 8 to 200 characters")
        );

        let bad_digest = IdempotencyContext {
            key: "valid-key".to_owned(),
            request_hash: "z".repeat(64),
        };
        assert_eq!(
            bad_digest.validate(),
            Err("request hash must be a 64-character hex digest")
        );
    }

    #[test]
    fn error_body_matches_openapi_error_schema() {
        let body = ApiError::forbidden(Some("trace-1".to_owned())).body();
        let value = serde_json::to_value(body).expect("error body must serialize");
        assert_eq!(value["type"], json!("about:blank"));
        assert_eq!(value["title"], json!("Permission denied"));
        assert_eq!(value["status"], json!(403));
        assert_eq!(value["code"], json!("PERMISSION_DENIED"));
        assert_eq!(value["trace_id"], json!("trace-1"));
    }

    #[test]
    fn error_envelope_preserves_legacy_detail_and_binds_trace_id() {
        let normalized = normalize_error_json(
            StatusCode::BAD_REQUEST,
            json!({"detail": "valid Idempotency-Key required"}),
            "req-123",
        );
        assert_eq!(
            normalized["detail"],
            json!("valid Idempotency-Key required")
        );
        assert_eq!(normalized["type"], json!("about:blank"));
        assert_eq!(normalized["title"], json!("Bad request"));
        assert_eq!(normalized["status"], json!(400));
        assert_eq!(normalized["code"], json!("INVALID_REQUEST"));
        assert_eq!(normalized["trace_id"], json!("req-123"));
    }

    #[test]
    fn request_id_accepts_bounded_safe_values_and_replaces_unsafe_values() {
        let mut headers = HeaderMap::new();
        headers.insert(REQUEST_ID_HEADER, "client.req:123".parse().unwrap());
        assert_eq!(normalize_request_id(&headers), "client.req:123");

        let mut headers = HeaderMap::new();
        headers.insert(REQUEST_ID_HEADER, "contains spaces".parse().unwrap());
        let generated = normalize_request_id(&headers);
        assert_ne!(generated, "contains spaces");
        assert!(!generated.is_empty());
    }

    #[test]
    fn openapi_spec_declares_contract_boundaries() {
        assert!(OPENAPI_SPEC.contains("openapi: 3.1.0"));
        assert!(OPENAPI_SPEC.contains("operationId: getLiveHealth"));
        assert!(OPENAPI_SPEC.contains("operationId: getReadyHealth"));
        assert!(OPENAPI_SPEC.contains("name: Idempotency-Key"));
        assert!(OPENAPI_SPEC.contains("TooManyRequests:"));
        assert!(OPENAPI_SPEC.contains("DecimalString:"));
        assert!(OPENAPI_SPEC.contains("InvoicePostingRequest:"));
        assert!(OPENAPI_SPEC.contains("SettlementPostingRequest:"));
        assert!(OPENAPI_SPEC.contains("ReturnDraftRequest:"));
        assert!(OPENAPI_SPEC.contains("DunningLevelCreateRequest:"));
        assert!(OPENAPI_SPEC.contains("DunningActionCreateRequest:"));
        assert!(OPENAPI_SPEC.contains("CustomerPromiseCreateRequest:"));
        assert!(OPENAPI_SPEC.contains("CustomerPromiseResolveRequest:"));
        assert!(OPENAPI_SPEC.contains("x-arima-status: contract-only"));
    }

    #[test]
    fn openapi_spec_covers_registered_routes() {
        let operations = OPENAPI_SPEC
            .lines()
            .filter(|line| line.contains("operationId:"))
            .count();
        assert!(
            operations >= 72,
            "expected at least 72 declared operations, found {operations}"
        );
        for path in [
            "/health/live",
            "/api/v1/me",
            "/api/v1/inventory/stock/balances",
            "/api/v1/inventory/stock/reconciliation",
            "/api/v1/inventory/stock/reconciliation/repair",
            "/api/v1/pos/sales/{sale_id}/tenders",
            "/api/v1/pos/sessions/{session_id}/close",
            "/api/v1/sales/returns",
            "/api/v1/sales/returns/{id}/post",
            "/api/v1/procurement/returns",
            "/api/v1/procurement/returns/{id}/post",
            "/api/v1/sales/invoices/{invoice_id}/post",
            "/api/v1/finance/customers/{customer_id}/credit-exposure",
            "/api/v1/finance/collections/worklist",
            "/api/v1/finance/dunning-levels",
            "/api/v1/finance/dunning-levels/{level_id}/deactivate",
            "/api/v1/finance/dunning-actions",
            "/api/v1/finance/customer-promises",
            "/api/v1/finance/customer-promises/{promise_id}/resolve",
            "/api/v1/finance/supplier-invoices/{invoice_id}/post",
            "/api/v1/finance/customer-receipts/{receipt_id}/post",
            "/api/v1/finance/supplier-payments/{payment_id}/post",
        ] {
            assert!(
                OPENAPI_SPEC.contains(&format!("  {path}:")),
                "missing OpenAPI path: {path}"
            );
        }
    }
}
