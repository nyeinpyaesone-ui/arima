import asyncio
import json
from datetime import UTC, datetime, timedelta
from unittest.mock import AsyncMock, MagicMock, patch
from uuid import uuid4

import jwt
import pytest
from cryptography.hazmat.primitives.asymmetric import rsa
from fastapi import HTTPException
from fastapi.testclient import TestClient
from sqlalchemy import text

from app.auth import (
    _JWKS_CACHE,
    InvalidAccessToken,
    OIDCConfigurationError,
    VerifiedToken,
    load_jwks,
    verify_access_token,
)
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


def _mock_discovery_response(issuer: str, jwks_uri: str) -> MagicMock:
    response = MagicMock()
    response.json.return_value = {"issuer": issuer, "jwks_uri": jwks_uri}
    return response


def _mock_jwks_response() -> MagicMock:
    response = MagicMock()
    response.json.return_value = {"keys": [{"kid": "test-key", "kty": "RSA", "use": "sig"}]}
    return response


def test_load_jwks_accepts_matching_origin(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.side_effect = [
        _mock_discovery_response(ISSUER, f"{ISSUER}/jwks"),
        _mock_jwks_response(),
    ]

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        keys = asyncio.run(load_jwks(ISSUER, force_refresh=True))
        assert len(keys) == 1


def test_load_jwks_rejects_cross_origin_jwks_uri(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        ISSUER, "https://attacker.example.test/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="origin does not match issuer origin"
        ):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))


def test_load_jwks_rejects_jwks_uri_with_userinfo(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        ISSUER, "https://user:pass@identity.example.test/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))


def test_load_jwks_rejects_jwks_uri_with_query(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        ISSUER, "https://identity.example.test/jwks?token=evil"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))


def test_load_jwks_rejects_jwks_uri_with_fragment(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        ISSUER, "https://identity.example.test/jwks#section"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))


def test_load_jwks_rejects_issuer_with_userinfo(monkeypatch: pytest.MonkeyPatch) -> None:
    issuer_with_userinfo = "https://user:pass@identity.example.test"
    monkeypatch.setenv("ARIMA_OIDC_ISSUER", issuer_with_userinfo)
    monkeypatch.setenv("ARIMA_OIDC_AUDIENCE", AUDIENCE)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        issuer_with_userinfo, f"{issuer_with_userinfo}/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(issuer_with_userinfo, force_refresh=True))


def test_load_jwks_rejects_issuer_with_query(monkeypatch: pytest.MonkeyPatch) -> None:
    issuer_with_query = "https://identity.example.test?evil=1"
    monkeypatch.setenv("ARIMA_OIDC_ISSUER", issuer_with_query)
    monkeypatch.setenv("ARIMA_OIDC_AUDIENCE", AUDIENCE)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        issuer_with_query, f"{issuer_with_query}/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(issuer_with_query, force_refresh=True))


def test_load_jwks_rejects_issuer_with_fragment(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    issuer_with_fragment = "https://identity.example.test#section"
    monkeypatch.setenv("ARIMA_OIDC_ISSUER", issuer_with_fragment)
    monkeypatch.setenv("ARIMA_OIDC_AUDIENCE", AUDIENCE)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        issuer_with_fragment, f"{issuer_with_fragment}/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="unsafe URL components"
        ):
            asyncio.run(load_jwks(issuer_with_fragment, force_refresh=True))


def test_load_jwks_rejects_http_jwks_uri(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    mock_client = AsyncMock()
    mock_client.get.return_value = _mock_discovery_response(
        ISSUER, "http://identity.example.test/jwks"
    )

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(
            OIDCConfigurationError, match="HTTPS jwks_uri"
        ):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))


def test_load_jwks_accepts_effective_port_equivalence(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    # Issuer has no explicit port; JWKS URI uses explicit :443. These must
    # compare as the same origin under effective-port rules.
    issuer = "https://identity.example.test"
    jwks_uri = "https://identity.example.test:443/jwks"

    mock_client = AsyncMock()
    mock_client.get.side_effect = [
        _mock_discovery_response(issuer, jwks_uri),
        _mock_jwks_response(),
    ]

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        keys = asyncio.run(load_jwks(issuer, force_refresh=True))
        assert len(keys) == 1


def test_load_jwks_rejects_redirect_discovery(monkeypatch: pytest.MonkeyPatch) -> None:
    _configure_oidc(monkeypatch)
    _JWKS_CACHE.clear()

    redirect_response = MagicMock()
    redirect_response.status_code = 302
    redirect_response.headers = {"location": "https://attacker.example.test/"}
    redirect_response.raise_for_status.return_value = None
    redirect_response.json.side_effect = ValueError("not json")

    mock_client = AsyncMock()
    mock_client.get.return_value = redirect_response

    with patch("app.auth.httpx.AsyncClient") as mock_client_class:
        mock_client_class.return_value.__aenter__.return_value = mock_client
        with pytest.raises(OIDCConfigurationError):
            asyncio.run(load_jwks(ISSUER, force_refresh=True))
        # follow_redirects=False: the client must NOT follow the redirect
        # to the attacker-controlled location.
        assert mock_client.get.call_count == 1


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
