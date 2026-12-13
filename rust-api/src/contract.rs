//! Contract-layer types aligned with `api/openapi.yaml`.
//! Staged for handler adoption; routes still use their existing response types.

#![allow(dead_code)]

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

#[cfg(test)]
const OPENAPI_SPEC: &str = include_str!("../../api/openapi.yaml");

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

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PaginationRequest {
    pub(crate) cursor: Option<String>,
    pub(crate) limit: u8,
}

impl PaginationRequest {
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

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PaginationResponse<T> {
    pub(crate) items: Vec<T>,
    pub(crate) next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct IdempotencyContext {
    pub(crate) key: String,
    pub(crate) request_hash: String,
}

impl IdempotencyContext {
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
    fn openapi_spec_declares_contract_boundaries() {
        assert!(OPENAPI_SPEC.contains("openapi: 3.1.0"));
        assert!(OPENAPI_SPEC.contains("operationId: getLiveHealth"));
        assert!(OPENAPI_SPEC.contains("operationId: getReadyHealth"));
        assert!(OPENAPI_SPEC.contains("name: Idempotency-Key"));
        assert!(OPENAPI_SPEC.contains("DecimalString:"));
        assert!(OPENAPI_SPEC.contains("InvoicePostingRequest:"));
        assert!(OPENAPI_SPEC.contains("SettlementPostingRequest:"));
        assert!(OPENAPI_SPEC.contains("ReturnDraftRequest:"));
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
            "/api/v1/pos/sales/{sale_id}/tenders",
            "/api/v1/pos/sessions/{session_id}/close",
            "/api/v1/sales/returns",
            "/api/v1/sales/returns/{id}/post",
            "/api/v1/procurement/returns",
            "/api/v1/procurement/returns/{id}/post",
            "/api/v1/sales/invoices/{invoice_id}/post",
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
