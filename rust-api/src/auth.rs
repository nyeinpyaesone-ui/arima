use std::{
    collections::HashMap,
    env,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use uuid::Uuid;

const JWKS_TTL: Duration = Duration::from_secs(300);
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const MAX_TOKEN_BYTES: usize = 16_384;
#[cfg(test)]
const TEST_OIDC_PRIVATE_KEY: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQCglUQHjXGTFm7l
wUyfV44e14IARwkluvkFWYDXQ7LmvmW8VWuaBDO/eUoP2iC5RcVU2jTjTXLqfONy
ebMx9ySA8Rgg5oa8GUSIktwloADvREQdQP6CgXCTPeN9NViA0mQH7hjY/LWsIcF4
eXY1v+SYrF9CwJknBnSn2vSvqqSSyo+9a9E0D7qsou98dN5WN7tJc3aBnNBYgD+W
XQ5CmA21FOgErdWxikaEg4P7zh/9l7bqRE9nRVvs6zjvC09q4cXZrzaCanIlbcBu
o+NIK3iiyfSnwRY+0ES/cZZsj2D4zs2IRfTGt32FhMa47XgN62CDhA6XEMBuijDg
FAl9D2UHAgMBAAECggEAA3mQrDD0kl6Ce4LQMy09lm4AyGymJLVzHONqxfOeFAR7
4YUp/y13yP0TfoTY8czGPAKcJxvfWqwo2o/G4WFwLwsqObW3iuGEQIFf/79g/WCu
bRIoSrFMkpgm7tqg7WM7DpfSBRctXcGBPXiEpsz/pUykUtyRcHqXBTle03snCUSh
2+hDlOqhRdEzyoEeJEtdLOG9Wz+ZTBH9P6KMNzzJ6ftIEBSFyQCINJ+qKU6p8Cpr
Xtfc4o479SSMlZZHdYyjg6/wfSNd9O8Gb2f1bFG24ovXlh/6Y2+fDArW3wmoOzIe
3rhS3R67S01rr//MY9mJ+wMTLLMG4FeUGh2+k0fhqQKBgQDWIOmGu6LmrbcMXHKn
7QV0A3tyAZWe7z55Ee8LKJeteymIOFFBM3N19Ffz8P726U4C4C5owtmmKmfceROf
+ugmvOITAjzd/NQ/asbB2ky4xZ2L3D0KRr2K3mAfJfOgr8UwEFHs71WyeTmOMTTH
Vs3H69hsLL3Xd8oFVym9vjzd8wKBgQC/++nDAOA6pcjLmz3PA9OCH+eiFUZ5fyli
4iUNu9jt+QDAqRfnYMw70YfkgA117J1HxJoRkUiWeNZynuSs3+ffOOiLmMrPV45X
JKCo/AQKmRUvMobGnTvhy7/24A5W8pU8rKEAgKo4IWYvnlwXZbc8d8j/D4uGrXlg
C0aACv5dnQKBgCmocYZCzuht92SyP6Qn2p29Z7DAWil3hgHr2UOkfA3GHkhgHH7A
0b+q78mHozLKJOEuWBkNf2ZybY5ZB9Zh6/RNXvYvw0O0wl4sGcrw+2gfGg1xpXZw
WMPBi5XDvmgOiiBVrHqZ/WQhbW8aZ5g4bQRt/8bb1Xsr1OPBF1/QuOq9AoGAVvcP
GhVwfUCR56FH61mJWv2G2MYYaXrvzWoxbLo19v5/l8ZBHL+dZE9y5lAXSN7JFDR7
sg+EuRy9z6goYCMBDv3hYTLyU+AOi2z9Fe8rCX30ua+Cm7+n242HRJaUCFDUx2pP
eEHQWaLPfiyW/MZHra15MAjjpDs6qwYQhnn0ZYUCgYAZ/Ndwc+zh8ZNJhwhHvqQR
2X94qsITNZR8Zoy+8z2tjfC25s9Z7lTOgJI4OvU3dpJsXp7YxLBbecKni65fzupK
86SNhztMT7ddQwmNLrrY9uHoTgOKn7LTE1TY7T9jaJzbZT7Urp3x5Eip/StaZDoQ
OTPUfvmZQwEhVNSWVgcQxQ==
-----END PRIVATE KEY-----"#;

#[cfg(test)]
const TEST_OIDC_JWKS: &str = r#"{"keys":[{"kty":"RSA","kid":"rotated-key","use":"sig","alg":"RS256","n":"oJVEB41xkxZu5cFMn1eOHteCAEcJJbr5BVmA10Oy5r5lvFVrmgQzv3lKD9oguUXFVNo0401y6nzjcnmzMfckgPEYIOaGvBlEiJLcJaAA70REHUD-goFwkz3jfTVYgNJkB-4Y2Py1rCHBeHl2Nb_kmKxfQsCZJwZ0p9r0r6qkksqPvWvRNA-6rKLvfHTeVje7SXN2gZzQWIA_ll0OQpgNtRToBK3VsYpGhIOD-84f_Ze26kRPZ0Vb7Os47wtPauHF2a82gmpyJW3AbqPjSCt4osn0p8EWPtBEv3GWbI9g-M7NiEX0xrd9hYTGuO14Detgg4QOlxDAboow4BQJfQ9lBw","e":"AQAB"}]}"#;

#[cfg(test)]
pub(crate) static TEST_AUTH_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
pub(crate) async fn signed_test_oidc_token(
    tenant_id: Uuid,
    subject: &str,
) -> (String, String, tokio::task::JoinHandle<()>) {
    use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
    use serde::Serialize;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[derive(Serialize)]
    struct Claims {
        iss: String,
        aud: String,
        exp: u64,
        iat: u64,
        sub: String,
        tenant_id: String,
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must be after Unix epoch")
        .as_secs();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind isolated JWKS test server");
    let address = listener
        .local_addr()
        .expect("read JWKS test server address");
    let issuer = format!("http://127.0.0.1:{}/issuer", address.port());
    let jwks_url = format!("http://127.0.0.1:{}/jwks", address.port());
    let jwks = TEST_OIDC_JWKS.to_owned();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept JWKS request");
        let mut request = [0u8; 2048];
        let _ = socket.read(&mut request).await.expect("read JWKS request");
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            jwks.len(),
            jwks
        );
        socket
            .write_all(response.as_bytes())
            .await
            .expect("write JWKS response");
    });
    unsafe {
        env::set_var("ARIMA_TEST_ALLOW_HTTP", "1");
        env::set_var("ARIMA_OIDC_ISSUER", &issuer);
        env::set_var("ARIMA_OIDC_AUDIENCE", "arima-test");
        env::set_var("ARIMA_OIDC_TENANT_CLAIM", "tenant_id");
        env::set_var("SUPABASE_JWKS_URL", &jwks_url);
    }
    cache().write().await.insert(
        issuer.clone(),
        CachedJwks {
            expires_at: tokio::time::Instant::now() + JWKS_TTL,
            last_refresh_attempt: tokio::time::Instant::now() - JWKS_REFRESH_COOLDOWN,
            set: Some(
                serde_json::from_str(r#"{"keys":[]}"#).expect("parse empty JWKS cache fixture"),
            ),
        },
    );
    let claims = Claims {
        iss: issuer.clone(),
        aud: "arima-test".to_owned(),
        exp: now + 300,
        iat: now,
        sub: subject.to_owned(),
        tenant_id: tenant_id.to_string(),
    };
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("rotated-key".to_owned());
    let token = encode(
        &header,
        &claims,
        &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes())
            .expect("parse isolated test signing key"),
    )
    .expect("sign isolated OIDC test token");
    (token, issuer, server)
}

#[cfg(test)]
pub(crate) async fn test_select_issuer(issuer: &str) {
    // Re-point the process-global OIDC env at a previously-seeded test identity's issuer and
    // evict its (possibly empty) JWKS cache entry so the next validation fetches the live
    // JWKS from that identity's test server.
    //
    // `signed_test_oidc_token` clobbers `ARIMA_OIDC_ISSUER`/`SUPABASE_JWKS_URL` per call, so
    // after seeding several identities the env only matches the last one. Without this, a
    // token signed for an earlier identity fails `verified_claims`' `set_issuer` check with
    // `AuthError::InvalidToken` (HTTP 401) instead of reaching authorization (HTTP 403).
    // The cached empty JWKS entry (inserted by `signed_test_oidc_token`) must also be
    // removed, otherwise its 30s refresh cooldown blocks the fresh fetch and returns 401 too.
    let jwks_url = issuer.replace("/issuer", "/jwks");
    unsafe {
        env::set_var("ARIMA_OIDC_ISSUER", issuer);
        env::set_var("SUPABASE_JWKS_URL", &jwks_url);
    }
    // Evict only an empty (unrefreshed) JWKS cache entry so it is lazily replaced with a
    // live fetch. Never evict an entry that already holds real keys: each test JWKS server
    // handles exactly one request, and re-fetching would fail once the server has already
    // responded and shut down. Empty entries are safe to replace because their refresh
    // cooldown has elapsed by the time they are first used.
    let mut guard = cache().write().await;
    if let Some(entry) = guard.get(issuer)
        && entry.set.is_none()
    {
        guard.remove(issuer);
    }
}

fn trusted_issuer_url(value: &str) -> bool {
    value.starts_with("https://")
        || (cfg!(test)
            && env::var("ARIMA_TEST_ALLOW_HTTP").ok().as_deref() == Some("1")
            && value.starts_with("http://127.0.0.1:"))
}

fn jwks_url_matches_issuer(issuer: &str, jwks_url: &str) -> bool {
    let Ok(issuer_url) = reqwest::Url::parse(issuer) else {
        return false;
    };
    let Ok(jwks_url) = reqwest::Url::parse(jwks_url) else {
        return false;
    };

    issuer_url.origin() == jwks_url.origin()
        && issuer_url.username().is_empty()
        && issuer_url.password().is_none()
        && issuer_url.query().is_none()
        && issuer_url.fragment().is_none()
        && jwks_url.username().is_empty()
        && jwks_url.password().is_none()
        && jwks_url.query().is_none()
        && jwks_url.fragment().is_none()
}

#[derive(Clone)]
struct CachedJwks {
    expires_at: tokio::time::Instant,
    last_refresh_attempt: tokio::time::Instant,
    set: Option<JwkSet>,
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

pub(crate) fn configured_issuer() -> Result<String, AuthError> {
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
        if !trusted_issuer_url(&jwks_url) || !jwks_url_matches_issuer(issuer, &jwks_url) {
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
    if discovery.issuer != issuer
        || !trusted_issuer_url(&discovery.jwks_uri)
        || !jwks_url_matches_issuer(issuer, &discovery.jwks_uri)
    {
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

fn cached_key(
    entry: &CachedJwks,
    kid: &str,
    now: tokio::time::Instant,
) -> Option<jsonwebtoken::jwk::Jwk> {
    if entry.expires_at <= now {
        return None;
    }
    entry.set.as_ref().and_then(|set| set.find(kid).cloned())
}

async fn signing_key(issuer: &str, kid: &str) -> Result<jsonwebtoken::jwk::Jwk, AuthError> {
    let now = tokio::time::Instant::now();
    {
        let guard = cache().read().await;
        if let Some(entry) = guard.get(issuer) {
            if let Some(key) = cached_key(entry, kid, now) {
                return Ok(key);
            }
            if now.duration_since(entry.last_refresh_attempt) < JWKS_REFRESH_COOLDOWN {
                return Err(AuthError::InvalidToken);
            }
        }
    }

    // Claim the refresh attempt under the cache lock before the networked fetch so
    // repeated unknown kids or failed refreshes cannot force a request storm.
    {
        let mut guard = cache().write().await;
        let now = tokio::time::Instant::now();
        if let Some(entry) = guard.get_mut(issuer) {
            if let Some(key) = cached_key(entry, kid, now) {
                return Ok(key);
            }
            if now.duration_since(entry.last_refresh_attempt) < JWKS_REFRESH_COOLDOWN {
                return Err(AuthError::InvalidToken);
            }
            entry.last_refresh_attempt = now;
        } else {
            guard.insert(
                issuer.to_owned(),
                CachedJwks {
                    expires_at: now,
                    last_refresh_attempt: now,
                    set: None,
                },
            );
        }
    }

    let set = fetch_jwks(issuer).await?;
    let fetched_at = tokio::time::Instant::now();
    let key = set.find(kid).cloned();
    cache().write().await.insert(
        issuer.to_owned(),
        CachedJwks {
            expires_at: fetched_at + JWKS_TTL,
            last_refresh_attempt: fetched_at,
            set: Some(set),
        },
    );
    key.ok_or(AuthError::InvalidToken)
}

fn supported_algorithm(algorithm: Algorithm) -> bool {
    matches!(algorithm, Algorithm::RS256 | Algorithm::ES256)
}

fn tenant_from_claim(claims: &Value, claim_name: &str) -> Result<Uuid, AuthError> {
    // Supabase app_metadata is admin-controlled; user_metadata is user-editable
    // and must never be accepted as an authorization claim.
    if claim_name == "user_metadata" || claim_name.starts_with("user_metadata.") {
        return Err(AuthError::InvalidToken);
    }

    let value = claim_name
        .split('.')
        .try_fold(claims, |current, segment| current.get(segment))
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok());

    value.ok_or(AuthError::InvalidToken)
}

async fn verified_claims(token: &str) -> Result<(String, Uuid), AuthError> {
    let issuer = configured_issuer()?;
    let audience = configured_audience()?;
    let tenant_claim =
        env::var("ARIMA_OIDC_TENANT_CLAIM").unwrap_or_else(|_| "tenant_id".to_owned());
    if !trusted_issuer_url(&issuer) || audience.trim().is_empty() {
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
    // Token verification may fetch JWKS over HTTP on a cache miss; never hold
    // a pooled connection across that network call, so verify before begin().
    let token = authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(AuthError::InvalidToken)?;
    let issuer = configured_issuer()?;
    let (subject, tenant_id) = verified_claims(token).await?;
    let mut tx = pool.begin().await.map_err(|_| AuthError::Database)?;
    let principal = load_principal_in_transaction(&issuer, subject, tenant_id, &mut tx).await?;
    tx.commit().await.map_err(|_| AuthError::Database)?;
    Ok(principal)
}

pub async fn authenticate_in_transaction(
    authorization: Option<&str>,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<Principal, AuthError> {
    let token = authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(AuthError::InvalidToken)?;
    let issuer = configured_issuer()?;
    let (subject, tenant_id) = verified_claims(token).await?;
    load_principal_in_transaction(&issuer, subject, tenant_id, tx).await
}

// The DB-side half of authentication, shared by both entry points. Kept
// separate so authenticate() can complete token verification (and any JWKS
// fetch) before a transaction exists.
async fn load_principal_in_transaction(
    issuer: &str,
    subject: String,
    tenant_id: Uuid,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<Principal, AuthError> {
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut **tx)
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
    .bind(issuer)
    .bind(&subject)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| AuthError::Database)?
    .ok_or(AuthError::InvalidToken)?;

    let user_id: Uuid = identity
        .try_get("user_id")
        .map_err(|_| AuthError::Database)?;
    let user_active: bool = identity
        .try_get("user_is_active")
        .map_err(|_| AuthError::Database)?;
    let tenant_active: bool = identity
        .try_get("tenant_is_active")
        .map_err(|_| AuthError::Database)?;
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
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| AuthError::Database)?;
    let permissions = rows
        .iter()
        .map(|row| row.try_get::<String, _>("code"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AuthError::Database)?;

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
        assert!(
            tenant_from_claim(&serde_json::json!({"tenant_id":"not-a-uuid"}), "tenant_id").is_err()
        );

        let app_metadata_claim = serde_json::json!({
            "app_metadata": {"tenant_id": tenant.to_string()}
        });
        assert_eq!(
            tenant_from_claim(&app_metadata_claim, "app_metadata.tenant_id").unwrap(),
            tenant
        );
        let user_metadata_claim = serde_json::json!({
            "user_metadata": {"tenant_id": tenant.to_string()}
        });
        assert!(tenant_from_claim(&user_metadata_claim, "user_metadata.tenant_id").is_err());
    }

    #[tokio::test]
    async fn verifies_signed_oidc_token_and_refreshes_unknown_cached_kid() {
        use jsonwebtoken::{EncodingKey, Header, encode};
        use serde::Serialize;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        #[derive(Serialize)]
        struct Claims {
            iss: String,
            aud: String,
            exp: u64,
            iat: u64,
            sub: String,
            tenant_id: String,
        }

        let _guard = TEST_AUTH_ENV_LOCK.lock().await;
        let tenant = Uuid::new_v4();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let issuer = format!("http://127.0.0.1:{}/issuer", address.port());
        let jwks_url = format!("http://127.0.0.1:{}/jwks", address.port());
        let jwks = TEST_OIDC_JWKS;

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 2048];
            let _ = socket.read(&mut request).await.unwrap();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                jwks.len(),
                jwks
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        unsafe {
            env::set_var("ARIMA_TEST_ALLOW_HTTP", "1");
            env::set_var("ARIMA_OIDC_ISSUER", &issuer);
            env::set_var("ARIMA_OIDC_AUDIENCE", "arima-test");
            env::set_var("ARIMA_OIDC_TENANT_CLAIM", "tenant_id");
            env::set_var("SUPABASE_JWKS_URL", &jwks_url);
        }
        let empty: JwkSet = serde_json::from_str(r#"{"keys":[]}"#).unwrap();
        cache().write().await.insert(
            issuer.clone(),
            CachedJwks {
                expires_at: tokio::time::Instant::now() + JWKS_TTL,
                last_refresh_attempt: tokio::time::Instant::now() - JWKS_REFRESH_COOLDOWN,
                set: Some(empty),
            },
        );
        let claims = Claims {
            iss: issuer.clone(),
            aud: "arima-test".into(),
            exp: now + 300,
            iat: now,
            sub: "test-subject".into(),
            tenant_id: tenant.to_string(),
        };
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("rotated-key".into());
        let token = encode(
            &header,
            &claims,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        let verified = verified_claims(&token).await.unwrap();
        assert_eq!(verified.0, "test-subject");
        assert_eq!(verified.1, tenant);
        server.await.unwrap();

        let expired = Claims {
            exp: now.saturating_sub(60),
            ..claims
        };
        let expired_token = encode(
            &header,
            &expired,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            verified_claims(&expired_token).await,
            Err(AuthError::InvalidToken)
        ));
        let wrong_audience = Claims {
            iss: issuer.clone(),
            aud: "wrong-audience".into(),
            exp: now + 300,
            iat: now,
            sub: "test-subject".into(),
            tenant_id: tenant.to_string(),
        };
        let wrong_audience_token = encode(
            &header,
            &wrong_audience,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            verified_claims(&wrong_audience_token).await,
            Err(AuthError::InvalidToken)
        ));
        let wrong_issuer = Claims {
            iss: format!("{issuer}/wrong"),
            aud: "arima-test".into(),
            exp: now + 300,
            iat: now,
            sub: "test-subject".into(),
            tenant_id: tenant.to_string(),
        };
        let wrong_issuer_token = encode(
            &header,
            &wrong_issuer,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            verified_claims(&wrong_issuer_token).await,
            Err(AuthError::InvalidToken)
        ));
        let future_iat = Claims {
            iss: issuer.clone(),
            aud: "arima-test".into(),
            exp: now + 300,
            iat: now + 3600,
            sub: "test-subject".into(),
            tenant_id: tenant.to_string(),
        };
        let future_iat_token = encode(
            &header,
            &future_iat,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            verified_claims(&future_iat_token).await,
            Err(AuthError::InvalidToken)
        ));
        unsafe {
            env::remove_var("ARIMA_TEST_ALLOW_HTTP");
            env::remove_var("ARIMA_OIDC_ISSUER");
            env::remove_var("ARIMA_OIDC_AUDIENCE");
            env::remove_var("ARIMA_OIDC_TENANT_CLAIM");
            env::remove_var("SUPABASE_JWKS_URL");
        }
        cache().write().await.remove(&issuer);
    }

    #[tokio::test]
    async fn throttles_repeated_unknown_kid_refreshes() {
        use jsonwebtoken::{EncodingKey, Header, encode};
        use serde::Serialize;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        #[derive(Serialize)]
        struct Claims {
            iss: String,
            aud: String,
            exp: u64,
            iat: u64,
            sub: String,
            tenant_id: String,
        }

        let _guard = TEST_AUTH_ENV_LOCK.lock().await;
        let tenant = Uuid::new_v4();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let issuer = format!("http://127.0.0.1:{}/issuer", address.port());
        let jwks_url = format!("http://127.0.0.1:{}/jwks", address.port());
        let jwks = TEST_OIDC_JWKS;

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("first JWKS request");
            let mut request = [0u8; 2048];
            let _ = socket.read(&mut request).await.expect("read JWKS request");
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                jwks.len(),
                jwks
            );
            socket
                .write_all(response.as_bytes())
                .await
                .expect("write JWKS response");
            assert!(
                tokio::time::timeout(Duration::from_millis(200), listener.accept())
                    .await
                    .is_err(),
                "a repeated unknown kid must not trigger another JWKS request"
            );
        });
        unsafe {
            env::set_var("ARIMA_TEST_ALLOW_HTTP", "1");
            env::set_var("ARIMA_OIDC_ISSUER", &issuer);
            env::set_var("ARIMA_OIDC_AUDIENCE", "arima-test");
            env::set_var("ARIMA_OIDC_TENANT_CLAIM", "tenant_id");
            env::set_var("SUPABASE_JWKS_URL", &jwks_url);
        }
        let empty: JwkSet = serde_json::from_str(r#"{"keys":[]}"#).unwrap();
        let cached_at = tokio::time::Instant::now();
        cache().write().await.insert(
            issuer.clone(),
            CachedJwks {
                expires_at: cached_at + JWKS_TTL,
                last_refresh_attempt: cached_at - JWKS_REFRESH_COOLDOWN,
                set: Some(empty),
            },
        );
        let claims = Claims {
            iss: issuer.clone(),
            aud: "arima-test".into(),
            exp: now + 300,
            iat: now,
            sub: "test-subject".into(),
            tenant_id: tenant.to_string(),
        };
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("missing-kid".into());
        let token = encode(
            &header,
            &claims,
            &EncodingKey::from_rsa_pem(TEST_OIDC_PRIVATE_KEY.as_bytes()).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            verified_claims(&token).await,
            Err(AuthError::InvalidToken)
        ));
        assert!(matches!(
            verified_claims(&token).await,
            Err(AuthError::InvalidToken)
        ));
        server.await.unwrap();
        unsafe {
            env::remove_var("ARIMA_TEST_ALLOW_HTTP");
            env::remove_var("ARIMA_OIDC_ISSUER");
            env::remove_var("ARIMA_OIDC_AUDIENCE");
            env::remove_var("ARIMA_OIDC_TENANT_CLAIM");
            env::remove_var("SUPABASE_JWKS_URL");
        }
        cache().write().await.remove(&issuer);
    }

    #[test]
    fn jwks_endpoint_must_share_issuer_origin_and_reject_unsafe_url_parts() {
        let issuer = "https://tenant.supabase.co/auth/v1";

        assert!(jwks_url_matches_issuer(
            issuer,
            "https://tenant.supabase.co/auth/v1/.well-known/jwks.json"
        ));
        assert!(!jwks_url_matches_issuer(
            issuer,
            "https://attacker.example/.well-known/jwks.json"
        ));
        assert!(!jwks_url_matches_issuer(
            issuer,
            "https://tenant.supabase.co.attacker.example/.well-known/jwks.json"
        ));
        assert!(!jwks_url_matches_issuer(
            issuer,
            "https://tenant.supabase.co/auth/v1/.well-known/jwks.json?host=attacker.example"
        ));
        assert!(!jwks_url_matches_issuer(
            issuer,
            "https://user@tenant.supabase.co/auth/v1/.well-known/jwks.json"
        ));
        assert!(!jwks_url_matches_issuer(
            issuer,
            "http://tenant.supabase.co/auth/v1/.well-known/jwks.json"
        ));
    }

    #[test]
    fn rejects_non_https_supabase_project_urls() {
        assert!(supabase_issuer("http://example.supabase.co").is_err());
    }
}
