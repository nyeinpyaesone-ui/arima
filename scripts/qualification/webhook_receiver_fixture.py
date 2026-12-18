#!/usr/bin/env python3
"""Deterministic reference fixture for the ARIMA outbox receiver contract.

This is a test double, not a production service. It mirrors the Rust worker's
HS256 delivery token, canonical payload hash, header/body correlation, replay
window, bounded payload and event-id deduplication semantics.
"""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from typing import Any

FIXTURE_SECRET = "fixture-only-outbox-webhook-secret-32-chars"
MAX_PAYLOAD_BYTES = 1024 * 1024
TOKEN_TTL_SECONDS = 300
CLOCK_SKEW_SECONDS = 30
DEDUPE_RETENTION_SECONDS = 30 * 24 * 60 * 60

REQUIRED_CLAIMS = (
    "sub",
    "tenant_id",
    "event_id",
    "event_type",
    "aggregate_type",
    "aggregate_id",
    "payload_sha256",
    "iat",
    "exp",
)


class DeliveryRejected(Exception):
    """Rejected delivery with an HTTP status and stable error code."""

    def __init__(self, status: int, code: str) -> None:
        super().__init__(f"{status} {code}")
        self.status = status
        self.code = code


def _b64url_encode(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def _b64url_decode(value: str) -> bytes:
    padding = "=" * (-len(value) % 4)
    try:
        return base64.urlsafe_b64decode(value + padding)
    except (ValueError, TypeError) as exc:
        raise ValueError("invalid base64url segment") from exc


def canonical_payload_bytes(payload: Any) -> bytes:
    """Canonical UTF-8 JSON bytes used for payload_sha256."""
    return json.dumps(
        payload,
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=False,
    ).encode("utf-8")


def payload_sha256(payload: Any) -> str:
    return hashlib.sha256(canonical_payload_bytes(payload)).hexdigest()


def sign_delivery_token(
    claims: Mapping[str, Any],
    secret: str = FIXTURE_SECRET,
    header: Mapping[str, Any] | None = None,
) -> str:
    header_value = dict(header or {"alg": "HS256", "typ": "JWT"})
    header_part = _b64url_encode(
        json.dumps(header_value, separators=(",", ":"), sort_keys=True).encode("utf-8")
    )
    claims_part = _b64url_encode(
        json.dumps(dict(claims), separators=(",", ":"), sort_keys=True).encode("utf-8")
    )
    signing_input = f"{header_part}.{claims_part}".encode("ascii")
    signature = hmac.new(secret.encode("utf-8"), signing_input, hashlib.sha256).digest()
    return f"{header_part}.{claims_part}.{_b64url_encode(signature)}"


def build_delivery(
    event: Mapping[str, Any],
    *,
    secret: str = FIXTURE_SECRET,
    now: int = 1_700_000_000,
    token_ttl: int = TOKEN_TTL_SECONDS,
    extra_claims: Mapping[str, Any] | None = None,
    header_override: Mapping[str, Any] | None = None,
) -> tuple[dict[str, str], bytes]:
    """Build headers and compact JSON body for an outbox event."""
    event_id = str(event["id"])
    claims: dict[str, Any] = {
        "sub": "arima-outbox-worker",
        "tenant_id": str(event["tenant_id"]),
        "event_id": event_id,
        "event_type": str(event["event_type"]),
        "aggregate_type": str(event["aggregate_type"]),
        "aggregate_id": str(event["aggregate_id"]),
        "payload_sha256": payload_sha256(event["payload"]),
        "iat": int(now),
        "exp": int(now + token_ttl),
    }
    if extra_claims:
        claims.update(extra_claims)
    token = sign_delivery_token(claims, secret=secret, header=header_override)
    headers = {
        "Content-Type": "application/json",
        "X-Arima-Event-Id": event_id,
        "Idempotency-Key": event_id,
        "X-Arima-Delivery-Token": token,
    }
    body = json.dumps(dict(event), separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    return headers, body


def classify_retry_status(status: int) -> str:
    """Mirror the Rust worker's retryable/permanent HTTP status classification."""
    if 200 <= status < 300:
        return "acknowledged"
    if status == 408 or status == 425 or status == 429 or 500 <= status < 600:
        return "retryable"
    return "permanent"


@dataclass
class _DedupeRecord:
    payload_hash: str
    response: dict[str, Any]


class WebhookReceiverFixture:
    """In-memory deterministic receiver contract implementation for tests."""

    def __init__(
        self,
        *,
        secret: str = FIXTURE_SECRET,
        clock: Callable[[], int] | None = None,
        max_body_bytes: int = MAX_PAYLOAD_BYTES,
        clock_skew_seconds: int = CLOCK_SKEW_SECONDS,
        token_ttl_seconds: int = TOKEN_TTL_SECONDS,
    ) -> None:
        self.secret = secret
        self.clock = clock or (lambda: 1_700_000_000)
        self.max_body_bytes = max_body_bytes
        self.clock_skew_seconds = clock_skew_seconds
        self.token_ttl_seconds = token_ttl_seconds
        self.accepted_events: list[dict[str, Any]] = []
        self._dedupe: dict[tuple[str, str], _DedupeRecord] = {}

    def _header(self, headers: Mapping[str, str], name: str) -> str | None:
        wanted = name.lower()
        for key, value in headers.items():
            if key.lower() == wanted:
                return value
        return None

    def _verify_token(self, token: str, now: int) -> dict[str, Any]:
        parts = token.split(".")
        if len(parts) != 3 or any(not part for part in parts):
            raise DeliveryRejected(401, "invalid_delivery_token")
        try:
            header = json.loads(_b64url_decode(parts[0]))
            claims = json.loads(_b64url_decode(parts[1]))
            signature = _b64url_decode(parts[2])
        except (ValueError, json.JSONDecodeError, UnicodeDecodeError) as exc:
            raise DeliveryRejected(401, "invalid_delivery_token") from exc
        if not isinstance(header, dict) or not isinstance(claims, dict):
            raise DeliveryRejected(401, "invalid_delivery_token")
        if header.get("alg") != "HS256" or header.get("typ") != "JWT":
            raise DeliveryRejected(401, "unsupported_delivery_algorithm")
        expected = hmac.new(
            self.secret.encode("utf-8"),
            f"{parts[0]}.{parts[1]}".encode("ascii"),
            hashlib.sha256,
        ).digest()
        if not hmac.compare_digest(signature, expected):
            raise DeliveryRejected(401, "invalid_delivery_signature")
        for claim in REQUIRED_CLAIMS:
            if claim not in claims:
                raise DeliveryRejected(401, "missing_delivery_claim")
        iat, exp = claims.get("iat"), claims.get("exp")
        if (
            not isinstance(iat, int)
            or isinstance(iat, bool)
            or not isinstance(exp, int)
            or isinstance(exp, bool)
        ):
            raise DeliveryRejected(401, "invalid_delivery_claim")
        if exp <= iat:
            raise DeliveryRejected(401, "invalid_delivery_claim")
        if exp - iat > self.token_ttl_seconds:
            raise DeliveryRejected(401, "invalid_delivery_claim")
        if iat > now + self.clock_skew_seconds or exp + self.clock_skew_seconds < now:
            raise DeliveryRejected(401, "delivery_token_expired_or_future")
        if claims.get("sub") != "arima-outbox-worker":
            raise DeliveryRejected(401, "invalid_delivery_subject")
        hex_digest = claims.get("payload_sha256")
        if not isinstance(hex_digest, str) or len(hex_digest) != 64 or any(
            char not in "0123456789abcdef" for char in hex_digest
        ):
            raise DeliveryRejected(401, "invalid_payload_hash")
        return claims

    def process(
        self,
        headers: Mapping[str, str],
        body: bytes,
        *,
        side_effect: Callable[[dict[str, Any]], None] | None = None,
    ) -> tuple[int, dict[str, Any]]:
        """Validate and process one delivery; raises DeliveryRejected on rejection."""
        if len(body) > self.max_body_bytes:
            raise DeliveryRejected(413, "payload_too_large")
        try:
            event = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise DeliveryRejected(400, "invalid_json") from exc
        if not isinstance(event, dict):
            raise DeliveryRejected(400, "invalid_event")
        required_event_keys = (
            "id",
            "tenant_id",
            "event_type",
            "aggregate_type",
            "aggregate_id",
            "occurred_at",
            "attempt",
            "payload",
        )
        if any(key not in event for key in required_event_keys):
            raise DeliveryRejected(400, "invalid_event")
        if event["attempt"] < 1:
            raise DeliveryRejected(400, "invalid_event")

        token = self._header(headers, "X-Arima-Delivery-Token")
        event_header = self._header(headers, "X-Arima-Event-Id")
        idempotency_key = self._header(headers, "Idempotency-Key")
        if not token:
            raise DeliveryRejected(401, "missing_delivery_token")
        if not event_header or not idempotency_key:
            raise DeliveryRejected(400, "missing_event_headers")
        event_id = str(event["id"])
        if event_header != event_id or idempotency_key != event_id:
            raise DeliveryRejected(400, "event_header_mismatch")

        claims = self._verify_token(token, self.clock())
        if claims["event_id"] != event_id:
            raise DeliveryRejected(401, "event_claim_mismatch")
        for event_field, claim_field in (
            ("tenant_id", "tenant_id"),
            ("event_type", "event_type"),
            ("aggregate_type", "aggregate_type"),
            ("aggregate_id", "aggregate_id"),
        ):
            if str(event[event_field]) != str(claims[claim_field]):
                raise DeliveryRejected(401, "event_claim_mismatch")
        computed_hash = payload_sha256(event["payload"])
        if not hmac.compare_digest(computed_hash, claims["payload_sha256"]):
            raise DeliveryRejected(401, "payload_hash_mismatch")

        dedupe_key = (str(event["tenant_id"]), event_id)
        prior = self._dedupe.get(dedupe_key)
        if prior is not None:
            if prior.payload_hash != computed_hash:
                raise DeliveryRejected(409, "idempotency_conflict")
            return 200, {"status": "duplicate", "event_id": event_id}
        if side_effect is not None:
            side_effect(event)
        self.accepted_events.append(event)
        response = {"status": "accepted", "event_id": event_id}
        self._dedupe[dedupe_key] = _DedupeRecord(
            payload_hash=computed_hash,
            response=response,
        )
        return 200, response
