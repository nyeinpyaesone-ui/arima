import asyncio
import json
from datetime import UTC, datetime, timedelta
from uuid import uuid4

import jwt
import pytest
from cryptography.hazmat.primitives.asymmetric import rsa
from fastapi import HTTPException
from fastapi.testclient import TestClient
from sqlalchemy import text

from app.auth import InvalidAccessToken, OIDCConfigurationError, VerifiedToken, verify_access_token
from app.dependencies import Principal, require_permission

ISSUER = "https://identity.example.test"
AUDIENCE = "arima-api"
TENANT_ID = str(uuid4())


def _signing_material() -> tuple[object, dict[str, object]]:
    private_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    public_jwk = json.loads(jwt.algorithms.RSAAlgorithm.to_jwk(private_key.public_key()))
    public_jwk.update({"kid": "test-key", "alg": "RS256", "use": "sig"})
    return private_key, public_jwk


def _token(private_key: object, **overrides: object) -> str:
    now = datetime.now(UTC)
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


def test_verifies_admin_controlled_nested_tenant_claim(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)
    monkeypatch.setenv("ARIMA_OIDC_TENANT_CLAIM", "app_metadata.tenant_id")

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        return [public_jwk]

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    token = _token(
        private_key,
        tenant_id=None,
        app_metadata={"tenant_id": TENANT_ID},
    )

    verified = asyncio.run(verify_access_token(token))

    assert str(verified.tenant_id) == TENANT_ID


def test_rejects_user_editable_tenant_metadata(monkeypatch: pytest.MonkeyPatch) -> None:
    private_key, public_jwk = _signing_material()
    _configure_oidc(monkeypatch)
    monkeypatch.setenv("ARIMA_OIDC_TENANT_CLAIM", "user_metadata.tenant_id")

    async def fake_load_jwks(issuer: str, force_refresh: bool = False):
        return [public_jwk]

    monkeypatch.setattr("app.auth.load_jwks", fake_load_jwks)
    token = _token(
        private_key,
        tenant_id=None,
        user_metadata={"tenant_id": TENANT_ID},
    )

    with pytest.raises(InvalidAccessToken):
        asyncio.run(verify_access_token(token))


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


def test_me_endpoint_requires_bearer_token(client: TestClient) -> None:
    response = client.get("/api/v1/me")
    assert response.status_code == 401


def test_me_endpoint_fails_closed_when_oidc_is_unconfigured(
    monkeypatch: pytest.MonkeyPatch,
    client: TestClient,
) -> None:
    monkeypatch.delenv("ARIMA_OIDC_ISSUER", raising=False)
    monkeypatch.delenv("ARIMA_OIDC_AUDIENCE", raising=False)

    response = client.get(
        "/api/v1/me",
        headers={"Authorization": "Bearer not-a-real-token"},
    )
    assert response.status_code == 503


def test_current_user_endpoint_resolves_tenant_identity_and_permissions(
    monkeypatch: pytest.MonkeyPatch,
    client: TestClient,
    sync_engine,
) -> None:
    tenant_id, user_id, role_id, permission_id = uuid4(), uuid4(), uuid4(), uuid4()
    issuer = "https://identity.example.test"
    subject = f"oidc-subject-{uuid4()}"
    permission_code = f"finance.read.{uuid4()}"

    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Auth tenant', :slug)"),
            {"id": tenant_id, "slug": f"auth-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'OIDC User')
                """
            ),
            {
                "id": user_id,
                "tenant_id": tenant_id,
                "email": f"{user_id}@example.test",
            },
        )
        connection.execute(
            text(
                """
                INSERT INTO user_identities (id, tenant_id, user_id, issuer, subject)
                VALUES (:id, :tenant_id, :user_id, :issuer, :subject)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "user_id": user_id,
                "issuer": issuer,
                "subject": subject,
            },
        )
        connection.execute(
            text("INSERT INTO roles (id, tenant_id, name) VALUES (:id, :tenant_id, 'Finance Reader')"),
            {"id": role_id, "tenant_id": tenant_id},
        )
        connection.execute(
            text("INSERT INTO permissions (id, code, description) VALUES (:id, :code, 'Test permission')"),
            {"id": permission_id, "code": permission_code},
        )
        connection.execute(
            text(
                """
                INSERT INTO user_roles (tenant_id, user_id, role_id)
                VALUES (:tenant_id, :user_id, :role_id)
                """
            ),
            {"tenant_id": tenant_id, "user_id": user_id, "role_id": role_id},
        )
        connection.execute(
            text(
                """
                INSERT INTO role_permissions (tenant_id, role_id, permission_id)
                VALUES (:tenant_id, :role_id, :permission_id)
                """
            ),
            {"tenant_id": tenant_id, "role_id": role_id, "permission_id": permission_id},
        )

    async def fake_verify_access_token(token: str) -> VerifiedToken:
        return VerifiedToken(
            issuer=issuer,
            subject=subject,
            tenant_id=tenant_id,
            claims={"sub": subject},
        )

    monkeypatch.setattr("app.dependencies.verify_access_token", fake_verify_access_token)
    response = client.get(
        "/api/v1/me",
        headers={"Authorization": "Bearer test-token"},
    )

    assert response.status_code == 200
    assert response.json() == {
        "user_id": str(user_id),
        "tenant_id": str(tenant_id),
        "permissions": [permission_code],
    }


def test_permission_dependency_allows_and_denies() -> None:
    principal = Principal(
        user_id=uuid4(),
        tenant_id=uuid4(),
        issuer=ISSUER,
        subject="subject",
        permissions=frozenset({"finance.read"}),
    )

    allowed = asyncio.run(require_permission("finance.read")(principal))
    assert allowed == principal

    with pytest.raises(HTTPException) as error:
        asyncio.run(require_permission("finance.write")(principal))
    assert error.value.status_code == 403
