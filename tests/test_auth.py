from fastapi import HTTPException
from fastapi.testclient import TestClient

from app import auth
from app.main import app

client = TestClient(app)


def test_protected_route_rejects_missing_bearer_token() -> None:
    response = client.get("/api/v1/me")
    assert response.status_code == 401
    assert response.headers["www-authenticate"] == "Bearer"


def test_protected_route_returns_verified_user(monkeypatch) -> None:
    async def fake_lookup(access_token: str) -> dict[str, str]:
        assert access_token == "valid-access-token"
        return {"id": "user-123", "email": "user@example.com"}

    monkeypatch.setattr(auth, "lookup_supabase_user", fake_lookup)

    response = client.get(
        "/api/v1/me",
        headers={"Authorization": "Bearer valid-access-token"},
    )

    assert response.status_code == 200
    assert response.json() == {
        "id": "user-123",
        "email": "user@example.com",
    }


def test_protected_route_rejects_invalid_token(monkeypatch) -> None:
    async def fake_lookup(_access_token: str) -> dict[str, str]:
        raise HTTPException(status_code=401, detail="Invalid or expired access token")

    monkeypatch.setattr(auth, "lookup_supabase_user", fake_lookup)

    response = client.get(
        "/api/v1/me",
        headers={"Authorization": "Bearer invalid-access-token"},
    )

    assert response.status_code == 401
