import asyncio
import json
from datetime import datetime, timedelta, timezone
from uuid import uuid4

import jwt
import pytest
from cryptography.hazmat.primitives.asymmetric import rsa
from fastapi.testclient import TestClient

from app.auth import InvalidAccessToken, OIDCConfigurationError, verify_access_token
from app.main import app


ISSUER = "https://identity.example.test"
AUDIENCE = "arima-api"
TENANT_ID = str(uuid4())


def _signing_material() -> tuple[object, dict[str, object]]:
    private_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    public_jwk = json.loads(jwt.algorithms.RSAAlgorithm.to_jwk(private_key.public_key()))
    public_jwk.update({"kid": "test-key", "alg": "RS256", "use": "sig"})
    return private_key, public_jwk


def _token(private_key: object, **overrides: object) -> str:
    now = datetime.now(timezone.utc)
    claims: dict[str, object] = {
        "iss": ISSUER,
        "aud": AUDIENCE,
        "sub": "oidc-user-123",
        "tenant_id": TENANT_ID,
        "iat": now,
        "exp": now + timedelta(minutes=5),
    }
    claims.update(overrides)
    return jwt.encode(claims, private_key, algorithm="RS256", headers={"kid": "test-key"})


def _configure_oidc(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("ARIMA_OIDC_ISSUER", ISSUER)
    monkeypatch.setenv("ARIMA_OIDC_AUDIENCE", AUDIENCE)
    monkeypatch.setenv("ARIMA_OIDC_TENANT_CLAIM", "tenant_id")


def test_verifies_signed_oidc_token(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        assert issuer == ISSUER
        return [public_jwk]

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    verified = asyncio.run(verify_access_token(_token(private_key)))

    assert verified.issuer == ISSUER
    assert verified.subject == "oidc-user-123"
    assert str(verified.tenant_id) == TENANT_ID


def test_rejects_wrong_audience(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        return [public_jwk]

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    token = _token(private_key, aud="another-api")

    with pytest.raises(InvalidAccessToken):
        asyncio.run(verify_access_token(token))


def test_rejects_missing_tenant_claim(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        return [public_jwk]

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    token = _token(private_key, tenant_id=None)

    with pytest.raises(InvalidAccessToken):
        asyncio.run(verify_access_token(token))


def test_refreshes_jwks_when_key_rotates(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)
    calls = 0

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        nonlocal calls
        calls += 1
        return [public_jwk] if force_refresh else []

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    verified = asyncio.run(verify_access_token(_token(private_key)))

    assert verified.subject == "oidc-user-123"
    assert calls == 2


def test_missing_oidc_configuration_is_unavailable(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("ARIMA_OIDC_ISSUER", raising=False)
    monkeypatch.delenv("ARIMA_OIDC_AUDIENCE", raising=False)

    with pytest.raises(OIDCConfigurationError):
        asyncio.run(verify_access_token("not-used"))


def test_me_endpoint_requires_bearer_token() -> None:
    response = TestClient(app).get("/api/v1/me")
    assert response.status_code == 401


def test_me_endpoint_fails_closed_when_oidc_is_unconfigured(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("ARIMA_OIDC_ISSUER", raising=False)
    monkeypatch.delenv("ARIMA_OIDC_AUDIENCE", raising=False)

    response = TestClient(app).get(
        "/api/v1/me",
        headers={"Authorization": "Bearer not-a-real-token"},
    )
    assert response.status_code == 503
