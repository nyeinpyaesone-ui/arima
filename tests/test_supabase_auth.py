"""Tests for Supabase JWT authentication dependency."""

import os
from unittest.mock import Mock, patch

import pytest
from fastapi import HTTPException
from fastapi.security import HTTPAuthorizationCredentials

from app.auth.supabase import get_current_user, _jwks_client


@pytest.fixture(autouse=True)
def reset_jwks_cache():
    _jwks_client.cache_clear()
    yield
    _jwks_client.cache_clear()


def test_missing_bearer_token_is_rejected():
    with pytest.raises(HTTPException) as exc:
        get_current_user(None)
    assert exc.value.status_code == 401


def test_missing_supabase_configuration_is_unavailable():
    credentials = HTTPAuthorizationCredentials(scheme="Bearer", credentials="token")
    with patch.dict(os.environ, {}, clear=True):
        with pytest.raises(HTTPException) as exc:
            get_current_user(credentials)
    assert exc.value.status_code == 503


def test_valid_supabase_claims_are_returned():
    credentials = HTTPAuthorizationCredentials(scheme="Bearer", credentials="signed-token")
    signing_key = Mock(key="public-key")
    jwks = Mock()
    jwks.get_signing_key_from_jwt.return_value = signing_key
    claims = {"sub": "user-123", "aud": "authenticated", "iss": "https://cbfuumwdwcnkyrlvryvt.supabase.co/auth/v1"}
    with patch.dict(os.environ, {"SUPABASE_URL": "https://cbfuumwdwcnkyrlvryvt.supabase.co"}):
        with patch("app.auth.supabase._jwks_client", return_value=jwks):
            with patch("app.auth.supabase.jwt.decode", return_value=claims) as decode:
                assert get_current_user(credentials) == claims
    decode.assert_called_once()
    assert decode.call_args.kwargs["audience"] == "authenticated"
    assert decode.call_args.kwargs["issuer"].endswith("/auth/v1")


def test_invalid_token_fails_closed():
    credentials = HTTPAuthorizationCredentials(scheme="Bearer", credentials="bad-token")
    jwks = Mock()
    jwks.get_signing_key_from_jwt.side_effect = Exception("network or key error")
    with patch.dict(os.environ, {"SUPABASE_URL": "https://cbfuumwdwcnkyrlvryvt.supabase.co"}):
        with patch("app.auth.supabase._jwks_client", return_value=jwks):
            with pytest.raises(HTTPException) as exc:
                get_current_user(credentials)
    assert exc.value.status_code == 401
