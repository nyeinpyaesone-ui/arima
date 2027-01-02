//! Shared helpers for the HR, manufacturing planning and integrations modules
//! split out of the former `erp_extensions.rs` monolith.

use axum::{http::HeaderMap, response::Response};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain;

pub(crate) async fn begin<'a>(
    pool: &'a PgPool,
    tenant: Uuid,
) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, Response> {
    domain::begin_tenant_detailed(pool, tenant)
        .await
        .map_err(|(status, detail)| domain::error_response(status, detail))
}

pub(crate) async fn actor(
    headers: &HeaderMap,
    pool: &PgPool,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize(headers, pool, permission)
        .await
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

pub(crate) fn actor_in_tx(
    principal: &crate::auth::Principal,
    permission: &str,
) -> Result<crate::auth::Principal, Response> {
    domain::authorize_principal(principal, permission)
        .map_err(|status| domain::error_response(status, "authorization failed"))
}

pub(crate) fn chrono_date_invalid(value: &str) -> bool {
    value.len() != 10
        || value.as_bytes().get(4) != Some(&b'-')
        || value.as_bytes().get(7) != Some(&b'-')
        || !value
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}
pub(crate) fn chrono_timestamp_invalid(value: &str) -> bool {
    value.len() < 20
        || !value.contains('T')
        || !(value.ends_with('Z')
            || value.contains('+')
            || value.rfind('-').is_some_and(|i| i > 10))
}
pub(crate) fn valid_nonnegative_percent(value: &str) -> bool {
    value
        .parse::<f64>()
        .is_ok_and(|n| n.is_finite() && (0.0..=100.0).contains(&n))
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::positive_decimal;
    #[test]
    fn rejects_nonpositive_or_exponent_quantities() {
        assert!(positive_decimal("1.2500"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("-1"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("1.00000"));
    }
    #[test]
    fn validates_iso_date_and_timestamp_shapes() {
        assert!(!chrono_date_invalid("2026-12-03"));
        assert!(chrono_date_invalid("03-12-2026"));
        assert!(!chrono_timestamp_invalid("2026-12-03T10:30:00Z"));
        assert!(chrono_timestamp_invalid("not-a-time"));
    }
}
