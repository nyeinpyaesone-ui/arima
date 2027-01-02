//! Shared helpers for PostgreSQL-backed Rust HTTP route tests.

use std::env;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

pub(crate) struct TestIdentity {
    pub(crate) tenant: Uuid,
    pub(crate) user: Uuid,
    pub(crate) token: String,
    /// OIDC issuer that signed `token`. `signed_test_oidc_token` clobbers process-global
    /// OIDC env vars per call, so callers must re-point `ARIMA_OIDC_ISSUER` (and the JWKS
    /// URL) at this issuer before using `token`, otherwise JWT validation fails with 401
    /// instead of reaching authorization (403).
    pub(crate) issuer: String,
    pub(crate) server: tokio::task::JoinHandle<()>,
}

impl TestIdentity {
    /// Wait for the local JWKS response and remove test-scoped OIDC env vars.
    pub(crate) async fn finish(self) {
        self.server.await.expect("complete local JWKS response");
        unsafe {
            for name in [
                "ARIMA_TEST_ALLOW_HTTP",
                "ARIMA_OIDC_ISSUER",
                "ARIMA_OIDC_AUDIENCE",
                "ARIMA_OIDC_TENANT_CLAIM",
                "ARIMA_OIDC_JWKS_URL",
            ] {
                env::remove_var(name);
            }
        }
    }
}

pub(crate) async fn connect_pools() -> (PgPool, PgPool) {
    let admin_url =
        env::var("ARIMA_DB_ADMIN_URL").expect("isolated PostgreSQL admin URL is required");
    let runtime_url = env::var("RUST_DATABASE_URL")
        .or_else(|_| env::var("DATABASE_URL"))
        .expect("non-owner runtime database URL is required");
    let admin = PgPoolOptions::new()
        .max_connections(4)
        .connect(&admin_url)
        .await
        .expect("connect as isolated fixture administrator");
    let runtime = PgPoolOptions::new()
        .max_connections(6)
        .connect(&runtime_url)
        .await
        .expect("connect as non-owner runtime role");
    (admin, runtime)
}

pub(crate) async fn seed_identity(
    admin: &PgPool,
    suffix: &str,
    permissions: &[&str],
) -> TestIdentity {
    let tenant = Uuid::new_v4();
    let user = Uuid::new_v4();
    let role = Uuid::new_v4();
    let subject = format!("{suffix}-subject-{user}");
    let (token, issuer, server) = crate::auth::signed_test_oidc_token(tenant, &subject).await;

    sqlx::query("INSERT INTO tenants(id,name,slug) VALUES($1,$2,$3)")
        .bind(tenant)
        .bind(format!("Route fixture {suffix}"))
        .bind(format!("{suffix}-{tenant}"))
        .execute(admin)
        .await
        .expect("create isolated tenant");
    sqlx::query(
        "INSERT INTO users(id,tenant_id,email,password_hash,display_name)
         VALUES($1,$2,$3,'test-only','Route fixture user')",
    )
    .bind(user)
    .bind(tenant)
    .bind(format!("{user}@example.test"))
    .execute(admin)
    .await
    .expect("create tenant user");
    sqlx::query("INSERT INTO roles(id,tenant_id,name) VALUES($1,$2,'Route fixture role')")
        .bind(role)
        .bind(tenant)
        .execute(admin)
        .await
        .expect("create tenant role");
    sqlx::query("INSERT INTO user_roles(tenant_id,user_id,role_id) VALUES($1,$2,$3)")
        .bind(tenant)
        .bind(user)
        .bind(role)
        .execute(admin)
        .await
        .expect("assign role to tenant user");
    sqlx::query(
        "INSERT INTO user_identities(id,tenant_id,user_id,issuer,subject) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(user)
    .bind(&issuer)
    .bind(&subject)
    .execute(admin)
    .await
    .expect("link signed OIDC subject");

    for permission in permissions {
        let granted = sqlx::query(
            "INSERT INTO role_permissions(tenant_id,role_id,permission_id)
             SELECT $2,$1,id FROM permissions WHERE code=$3
             ON CONFLICT DO NOTHING",
        )
        .bind(role)
        .bind(tenant)
        .bind(*permission)
        .execute(admin)
        .await
        .expect("grant fixture permission");
        assert_eq!(
            granted.rows_affected(),
            1,
            "fixture permission {permission} must exist"
        );
    }

    TestIdentity {
        tenant,
        user,
        token,
        issuer,
        server,
    }
}

pub(crate) async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    idempotency_key: Option<&str>,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).expect("build test request"))
        .await
        .expect("dispatch test request");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read test response body");
    let value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("response body must be JSON")
    };
    (status, value)
}

/// Same request as `send_json`, but returns only the status code. Use this for cases where
/// the framework produces a non-JSON rejection body (e.g. axum's default `Json` extractor
/// errors), which must not be parsed as JSON.
pub(crate) async fn send_status_only(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    idempotency_key: Option<&str>,
    body: Option<serde_json::Value>,
) -> StatusCode {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    app.clone()
        .oneshot(builder.body(body).expect("build test request"))
        .await
        .expect("dispatch test request")
        .status()
}

pub(crate) async fn seed_stock_receipt(
    admin: &PgPool,
    tenant: Uuid,
    warehouse: Uuid,
    item: Uuid,
    user: Uuid,
    quantity: &str,
) {
    let mut tx = admin
        .begin()
        .await
        .expect("begin stock fixture transaction");
    sqlx::query("SELECT set_config('app.tenant_id',$1,true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .expect("set tenant context for stock fixture");
    sqlx::query(
        "INSERT INTO stock_movements
         (id,tenant_id,warehouse_id,item_id,movement_type,direction,quantity,source_type,source_id,created_by)
         VALUES($1,$2,$3,$4,'RECEIPT','IN',$5::numeric,'TEST_FIXTURE',$6,$7)",
    )
    .bind(Uuid::new_v4())
    .bind(tenant)
    .bind(warehouse)
    .bind(item)
    .bind(quantity)
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .execute(&mut *tx)
    .await
    .expect("seed stock receipt movement");
    tx.commit().await.expect("commit stock fixture transaction");
}
