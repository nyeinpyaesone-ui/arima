use std::{
    collections::HashMap,
    env,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use uuid::Uuid;

const JWKS_TTL: Duration = Duration::from_secs(300);
const MAX_TOKEN_BYTES: usize = 16_384;

#[derive(Clone)]
struct CachedJwks {
    expires_at: tokio::time::Instant,
    set: JwkSet,
}

static JWKS_CACHE: OnceLock<RwLock<HashMap<String, CachedJwks>>> = OnceLock::new();

#[derive(Debug)]
pub enum AuthError {
    Configuration,
    InvalidToken,
    Database,
}

#[derive(Debug, Deserialize)]
struct Discovery {
    issuer: String,
    jwks_uri: String,
}

#[derive(serde::Serialize)]
pub struct Principal {
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub permissions: Vec<String>,
}

fn cache() -> &'static RwLock<HashMap<String, CachedJwks>> {
    JWKS_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn supabase_issuer(project_url: &str) -> Result<String, AuthError> {
    let base = project_url.trim_end_matches('/');
    if !base.starts_with("https://") || base.len() <= "https://".len() {
        return Err(AuthError::Configuration);
    }

    if base.ends_with("/auth/v1") {
        Ok(base.to_owned())
    } else {
        Ok(format!("{base}/auth/v1"))
    }
}

fn configured_issuer() -> Result<String, AuthError> {
    if let Some(issuer) = env::var("ARIMA_OIDC_ISSUER")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(issuer);
    }

    let project_url = env::var("SUPABASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or(AuthError::Configuration)?;
    supabase_issuer(&project_url)
}

fn configured_audience() -> Result<String, AuthError> {
    if let Some(audience) = env::var("ARIMA_OIDC_AUDIENCE")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(audience);
    }

    if env::var("SUPABASE_URL")
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Ok("authenticated".to_owned());
    }

    Err(AuthError::Configuration)
}

async fn fetch_jwks(issuer: &str) -> Result<JwkSet, AuthError> {
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| AuthError::Configuration)?;

    if let Some(jwks_url) = env::var("SUPABASE_JWKS_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        if !jwks_url.starts_with("https://") {
            return Err(AuthError::Configuration);
        }
        return client
            .get(jwks_url)
            .send()
            .await
            .map_err(|_| AuthError::Configuration)?
            .error_for_status()
            .map_err(|_| AuthError::Configuration)?
            .json::<JwkSet>()
            .await
            .map_err(|_| AuthError::Configuration);
    }

    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    let discovery = client
        .get(discovery_url)
        .send()
        .await
        .map_err(|_| AuthError::Configuration)?
        .error_for_status()
        .map_err(|_| AuthError::Configuration)?
        .json::<Discovery>()
        .await
        .map_err(|_| AuthError::Configuration)?;
    if discovery.issuer != issuer || !discovery.jwks_uri.starts_with("https://") {
        return Err(AuthError::Configuration);
    }
    client
        .get(discovery.jwks_uri)
        .send()
        .await
        .map_err(|_| AuthError::Configuration)?
        .error_for_status()
        .map_err(|_| AuthError::Configuration)?
        .json::<JwkSet>()
        .await
        .map_err(|_| AuthError::Configuration)
}

async fn signing_key(issuer: &str, kid: &str) -> Result<jsonwebtoken::jwk::Jwk, AuthError> {
    {
        let guard = cache().read().await;
        if let Some(entry) = guard.get(issuer) {
            if entry.expires_at > tokio::time::Instant::now() {
                if let Some(key) = entry.set.find(kid) {
                    return Ok(key.clone());
                }
            }
        }
    }

    // Refresh on expiry and once on an unknown kid to support provider key rotation.
    let set = fetch_jwks(issuer).await?;
    let key = set.find(kid).cloned().ok_or(AuthError::InvalidToken)?;
    cache().write().await.insert(
        issuer.to_owned(),
        CachedJwks {
            expires_at: tokio::time::Instant::now() + JWKS_TTL,
            set,
        },
    );
    Ok(key)
}

fn supported_algorithm(algorithm: Algorithm) -> bool {
    matches!(algorithm, Algorithm::RS256 | Algorithm::ES256)
}

fn tenant_from_claim(claims: &Value, claim_name: &str) -> Result<Uuid, AuthError> {
    claims.get(claim_name).and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
        .ok_or(AuthError::InvalidToken)
}

async fn verified_claims(token: &str) -> Result<(String, Uuid), AuthError> {
    let issuer = configured_issuer()?;
    let audience = configured_audience()?;
    let tenant_claim =
        env::var("ARIMA_OIDC_TENANT_CLAIM").unwrap_or_else(|_| "tenant_id".to_owned());
    if !issuer.starts_with("https://") || audience.trim().is_empty() {
        return Err(AuthError::Configuration);
    }
    if token.is_empty() || token.len() > MAX_TOKEN_BYTES {
        return Err(AuthError::InvalidToken);
    }

    let header = decode_header(token).map_err(|_| AuthError::InvalidToken)?;
    if !supported_algorithm(header.alg) {
        return Err(AuthError::InvalidToken);
    }
    let kid = header.kid.ok_or(AuthError::InvalidToken)?;
    let jwk = signing_key(&issuer, &kid).await?;
    let key = DecodingKey::from_jwk(&jwk).map_err(|_| AuthError::InvalidToken)?;
    let mut validation = Validation::new(header.alg);
    validation.set_issuer(&[issuer.as_str()]);
    validation.set_audience(&[audience.as_str()]);
    validation.leeway = 30;
    validation.required_spec_claims = ["exp", "iat", "iss", "sub"]
        .into_iter()
        .map(str::to_owned)
        .collect();

    let claims = decode::<Value>(token, &key, &validation)
        .map_err(|_| AuthError::InvalidToken)?
        .claims;
    let subject = claims
        .get("sub")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or(AuthError::InvalidToken)?
        .to_owned();
    let issued_at = claims
        .get("iat")
        .and_then(Value::as_i64)
        .ok_or(AuthError::InvalidToken)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| AuthError::InvalidToken)?
        .as_secs() as i64;
    if issued_at > now + 30 {
        return Err(AuthError::InvalidToken);
    }
    let tenant_id = tenant_from_claim(&claims, &tenant_claim)?;
    Ok((subject, tenant_id))
}

pub async fn authenticate(
    authorization: Option<&str>,
    pool: &PgPool,
) -> Result<Principal, AuthError> {
    let token = authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(AuthError::InvalidToken)?;
    let issuer = configured_issuer()?;
    let (subject, tenant_id) = verified_claims(token).await?;

    let mut tx = pool.begin().await.map_err(|_| AuthError::Database)?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| AuthError::Database)?;

    let identity = sqlx::query(
        "SELECT u.id AS user_id, u.is_active AS user_is_active, t.is_active AS tenant_is_active
         FROM user_identities i
         JOIN users u ON u.tenant_id = i.tenant_id AND u.id = i.user_id
         JOIN tenants t ON t.id = u.tenant_id
         WHERE i.tenant_id = $1 AND i.issuer = $2 AND i.subject = $3",
    )
    .bind(tenant_id)
    .bind(&issuer)
    .bind(&subject)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| AuthError::Database)?
    .ok_or(AuthError::InvalidToken)?;

    let user_id: Uuid = identity.try_get("user_id").map_err(|_| AuthError::Database)?;
    let user_active: bool = identity.try_get("user_is_active").map_err(|_| AuthError::Database)?;
    let tenant_active: bool = identity.try_get("tenant_is_active").map_err(|_| AuthError::Database)?;
    if !user_active || !tenant_active {
        return Err(AuthError::InvalidToken);
    }

    let rows = sqlx::query(
        "SELECT DISTINCT p.code
         FROM user_roles ur
         JOIN role_permissions rp
           ON rp.tenant_id = ur.tenant_id AND rp.role_id = ur.role_id
         JOIN permissions p ON p.id = rp.permission_id
         WHERE ur.tenant_id = $1 AND ur.user_id = $2
         ORDER BY p.code",
    )
    .bind(tenant_id)
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| AuthError::Database)?;
    let permissions = rows
        .iter()
        .map(|row| row.try_get::<String, _>("code"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AuthError::Database)?;

    tx.commit().await.map_err(|_| AuthError::Database)?;
    Ok(Principal {
        user_id,
        tenant_id,
        permissions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_the_supabase_auth_issuer_from_project_url() {
        assert_eq!(
            supabase_issuer("https://example.supabase.co").unwrap(),
            "https://example.supabase.co/auth/v1"
        );
        assert_eq!(
            supabase_issuer("https://example.supabase.co/auth/v1/").unwrap(),
            "https://example.supabase.co/auth/v1"
        );
    }

    #[test]
    fn accepts_only_asymmetric_oidc_signing_algorithms() {
        assert!(supported_algorithm(Algorithm::RS256));
        assert!(supported_algorithm(Algorithm::ES256));
        assert!(!supported_algorithm(Algorithm::HS256));
        assert!(!supported_algorithm(Algorithm::HS384));
        assert!(!supported_algorithm(Algorithm::HS512));
    }

    #[test]
    fn tenant_claim_must_be_a_uuid_string() {
        let tenant = Uuid::new_v4();
        let claims = serde_json::json!({"tenant_id": tenant.to_string()});
        assert_eq!(tenant_from_claim(&claims, "tenant_id").unwrap(), tenant);
        assert!(tenant_from_claim(&claims, "org_id").is_err());
        assert!(tenant_from_claim(&serde_json::json!({"tenant_id":"not-a-uuid"}), "tenant_id").is_err());
    }

    #[test]
    fn rejects_non_https_supabase_project_urls() {
        assert!(supabase_issuer("http://example.supabase.co").is_err());
    }
}
