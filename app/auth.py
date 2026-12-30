"""Provider-agnostic OIDC access-token verification for ARIMA."""

import os
import time
from dataclasses import dataclass
from typing import Any
from urllib.parse import urlsplit
from uuid import UUID

import httpx
import jwt

JWKS_CACHE_TTL_SECONDS = 10800  # 3h
_ALLOWED_ALGORITHMS = {"RS256", "ES256"}
_JWKS_CACHE: dict[str, tuple[float, list[dict[str, Any]]]] = {}


def _origin(url: str) -> tuple[str, str, int]:
    """Return (scheme, hostname, effective_port) origin tuple for URL comparison.

    Uses the scheme's default port when none is explicit, so
    https://host and https://host:443 compare as the same origin —
    matching Rust's reqwest::Url::origin() behaviour.
    """
    parts = urlsplit(url)
    scheme = parts.scheme.lower()
    port = parts.port
    if port is None:
        port = 443 if scheme == "https" else 80
    return (scheme, parts.hostname or "", port)


def _has_unsafe_url_parts(url: str) -> bool:
    """Return True if the URL contains userinfo, query, or fragment components."""
    parts = urlsplit(url)
    return bool(parts.username or parts.password or parts.query or parts.fragment)


class OIDCConfigurationError(RuntimeError):
    """The service lacks valid OIDC provider configuration."""


class InvalidAccessToken(ValueError):
    """The bearer token failed cryptographic or claim validation."""


@dataclass(frozen=True)
class VerifiedToken:
    issuer: str
    subject: str
    tenant_id: UUID
    claims: dict[str, Any]


def _nested_claim(claims: dict[str, Any], claim_path: str) -> Any:
    """Resolve a dotted JWT claim path without accepting user-editable metadata."""
    segments = claim_path.split(".")
    if (
        not claim_path
        or any(not segment for segment in segments)
        or segments[0] == "user_metadata"
    ):
        return None

    value: Any = claims
    for segment in segments:
        if not isinstance(value, dict):
            return None
        value = value.get(segment)
    return value


async def load_jwks(issuer: str, force_refresh: bool = False) -> list[dict[str, Any]]:
    cached = _JWKS_CACHE.get(issuer)
    if not force_refresh and cached and cached[0] > time.monotonic():
        return cached[1]

    discovery_url = f"{issuer.rstrip('/')}/.well-known/openid-configuration"
    try:
        async with httpx.AsyncClient(timeout=30.0, follow_redirects=False) as client:
            discovery_response = await client.get(discovery_url)
            discovery_response.raise_for_status()
            discovery = discovery_response.json()
            if not isinstance(discovery, dict):
                raise OIDCConfigurationError("OIDC discovery document is not a JSON object")
            if discovery.get("issuer") != issuer:
                raise OIDCConfigurationError("OIDC discovery issuer does not match configuration")

            jwks_uri = discovery.get("jwks_uri")
            if not isinstance(jwks_uri, str) or not jwks_uri.startswith("https://"):
                raise OIDCConfigurationError("OIDC discovery must provide an HTTPS jwks_uri")
            if _has_unsafe_url_parts(issuer) or _has_unsafe_url_parts(jwks_uri):
                raise OIDCConfigurationError(
                    "OIDC issuer or JWKS URI contains unsafe URL components"
                )
            if _origin(issuer) != _origin(jwks_uri):
                raise OIDCConfigurationError(
                    "OIDC JWKS URI origin does not match issuer origin"
                )

            jwks_response = await client.get(jwks_uri)
            jwks_response.raise_for_status()
            jwks_document = jwks_response.json()
            if not isinstance(jwks_document, dict):
                raise OIDCConfigurationError("OIDC JWKS document is not a JSON object")
            keys = jwks_document.get("keys")
    except OIDCConfigurationError:
        raise
    except (httpx.HTTPError, ValueError, TypeError) as exc:
        raise OIDCConfigurationError("OIDC discovery or JWKS retrieval failed") from exc

    if not isinstance(keys, list) or not keys:
        raise OIDCConfigurationError("OIDC JWKS contains no signing keys")

    _JWKS_CACHE[issuer] = (time.monotonic() + JWKS_CACHE_TTL_SECONDS, keys)
    return keys


async def verify_access_token(token: str) -> VerifiedToken:
    issuer = os.getenv("ARIMA_OIDC_ISSUER")
    audience = os.getenv("ARIMA_OIDC_AUDIENCE")
    tenant_claim = os.getenv("ARIMA_OIDC_TENANT_CLAIM", "tenant_id")

    if not issuer or not audience:
        raise OIDCConfigurationError("ARIMA_OIDC_ISSUER and ARIMA_OIDC_AUDIENCE are required")
    if not issuer.startswith("https://"):
        raise OIDCConfigurationError("ARIMA_OIDC_ISSUER must use HTTPS")
    if not token or len(token) > 16_384:
        raise InvalidAccessToken("Bearer token is empty or too large")

    try:
        header = jwt.get_unverified_header(token)
    except jwt.PyJWTError as exc:
        raise InvalidAccessToken("Malformed bearer token") from exc

    algorithm = header.get("alg")
    key_id = header.get("kid")
    if algorithm not in _ALLOWED_ALGORITHMS or not isinstance(key_id, str):
        raise InvalidAccessToken("Unsupported signing algorithm or missing key identifier")

    keys = await load_jwks(issuer)
    signing_jwk = next(
        (
            key
            for key in keys
            if key.get("kid") == key_id and key.get("use", "sig") == "sig"
        ),
        None,
    )
    if signing_jwk is None:
        # Refresh once so provider key rotation does not require an application restart.
        keys = await load_jwks(issuer, force_refresh=True)
        signing_jwk = next(
            (
                key
                for key in keys
                if key.get("kid") == key_id and key.get("use", "sig") == "sig"
            ),
            None,
        )
    if signing_jwk is None:
        raise InvalidAccessToken("Signing key is not present in the issuer JWKS")

    try:
        signing_key = jwt.PyJWK.from_dict(signing_jwk, algorithm=algorithm).key
        claims = jwt.decode(
            token,
            signing_key,
            algorithms=[algorithm],
            audience=audience,
            issuer=issuer,
            leeway=30,
            options={"require": ["exp", "iat", "iss", "sub"]},
        )
    except jwt.PyJWTError as exc:
        raise InvalidAccessToken("Bearer token validation failed") from exc

    subject = claims.get("sub")
    raw_tenant_id = _nested_claim(claims, tenant_claim)
    if not isinstance(subject, str) or not subject.strip():
        raise InvalidAccessToken("Bearer token has no subject")
    if not isinstance(raw_tenant_id, str):
        raise InvalidAccessToken(f"Bearer token has no {tenant_claim} tenant claim")
    try:
        tenant_id = UUID(raw_tenant_id)
    except ValueError as exc:
        raise InvalidAccessToken("Tenant claim is not a valid UUID") from exc

    return VerifiedToken(
        issuer=issuer,
        subject=subject,
        tenant_id=tenant_id,
        claims=claims,
    )
