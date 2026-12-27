"""Contract tests for the outbox webhook receiver reference fixture."""
from __future__ import annotations

import copy
import importlib.util
import json
import sys
from pathlib import Path

import pytest

_MODULE_PATH = Path(__file__).resolve().parents[1] / "scripts" / "qualification" / "webhook_receiver_fixture.py"
_SPEC = importlib.util.spec_from_file_location("webhook_receiver_fixture", _MODULE_PATH)
assert _SPEC is not None and _SPEC.loader is not None
fixture = importlib.util.module_from_spec(_SPEC)
sys.modules[_SPEC.name] = fixture
_SPEC.loader.exec_module(fixture)

NOW = 1_700_000_000
EVENT = {
    "id": "11111111-1111-4111-8111-111111111111",
    "tenant_id": "22222222-2222-4222-8222-222222222222",
    "event_type": "sales.order.confirmed",
    "aggregate_type": "sales_order",
    "aggregate_id": "33333333-3333-4333-8333-333333333333",
    "occurred_at": "2026-12-15 12:00:00+00",
    "attempt": 1,
    "payload": {"order_number": "SO-1", "total": "10.0000"},
}


def _token_claims(token: str) -> dict:
    claims_part = token.split(".")[1]
    return json.loads(fixture._b64url_decode(claims_part))


def test_valid_delivery_claims_dedupe_and_conflict() -> None:
    receiver = fixture.WebhookReceiverFixture(clock=lambda: NOW)
    headers, body = fixture.build_delivery(EVENT, now=NOW)
    token = headers["X-Arima-Delivery-Token"]
    claims = _token_claims(token)
    assert set(fixture.REQUIRED_CLAIMS) <= set(claims)
    assert claims["sub"] == "arima-outbox-worker"
    assert claims["tenant_id"] == EVENT["tenant_id"]
    assert claims["event_id"] == EVENT["id"]
    assert claims["event_type"] == EVENT["event_type"]
    assert claims["aggregate_type"] == EVENT["aggregate_type"]
    assert claims["aggregate_id"] == EVENT["aggregate_id"]
    assert claims["payload_sha256"] == fixture.payload_sha256(EVENT["payload"])
    assert claims["exp"] - claims["iat"] == 300

    effects: list[dict] = []
    status, response = receiver.process(headers, body, side_effect=effects.append)
    assert status == 200
    assert response["status"] == "accepted"
    assert len(effects) == 1
    assert len(receiver.accepted_events) == 1

    # Redelivery with the same payload is acknowledged without repeating side effects.
    status, response = receiver.process(headers, body, side_effect=effects.append)
    assert status == 200
    assert response["status"] == "duplicate"
    assert len(effects) == 1
    assert len(receiver.accepted_events) == 1

    # Reusing the event identity with a different payload is a conflict.
    changed = copy.deepcopy(EVENT)
    changed["payload"]["total"] = "11.0000"
    changed_headers, changed_body = fixture.build_delivery(changed, now=NOW)
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(changed_headers, changed_body, side_effect=effects.append)
    assert excinfo.value.status == 409
    assert excinfo.value.code == "idempotency_conflict"
    assert len(effects) == 1


def test_header_body_and_claim_mismatches_are_rejected() -> None:
    receiver = fixture.WebhookReceiverFixture(clock=lambda: NOW)
    headers, body = fixture.build_delivery(EVENT, now=NOW)

    bad_headers = dict(headers)
    bad_headers["X-Arima-Event-Id"] = "44444444-4444-4444-8444-444444444444"
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(bad_headers, body)
    assert excinfo.value.status == 400

    bad_headers = dict(headers)
    bad_headers["Idempotency-Key"] = "44444444-4444-4444-8444-444444444444"
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(bad_headers, body)
    assert excinfo.value.status == 400

    wrong_claim_event = fixture.build_delivery(
        EVENT,
        now=NOW,
        extra_claims={"event_type": "other.event"},
    )
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(*wrong_claim_event)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "event_claim_mismatch"

    event = json.loads(body)
    event["payload"]["total"] = "99.0000"
    tampered_body = json.dumps(event).encode()
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(headers, tampered_body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "payload_hash_mismatch"


def test_token_validation_rejects_alg_and_expiry_problems() -> None:
    receiver = fixture.WebhookReceiverFixture(clock=lambda: NOW)

    headers, body = fixture.build_delivery(
        EVENT,
        now=NOW,
        header_override={"alg": "none", "typ": "JWT"},
    )
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(headers, body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "unsupported_delivery_algorithm"

    headers, body = fixture.build_delivery(EVENT, now=NOW, secret="wrong-secret-" + "x" * 32)
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(headers, body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "invalid_delivery_signature"

    stale = fixture.WebhookReceiverFixture(clock=lambda: NOW + 301 + 31)
    headers, body = fixture.build_delivery(EVENT, now=NOW)
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        stale.process(headers, body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "delivery_token_expired_or_future"

    overlong = fixture.WebhookReceiverFixture(clock=lambda: NOW)
    headers, body = fixture.build_delivery(EVENT, now=NOW, token_ttl=301)
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        overlong.process(headers, body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "invalid_delivery_claim"

    future = fixture.WebhookReceiverFixture(clock=lambda: NOW)
    headers, body = fixture.build_delivery(EVENT, now=NOW + 31)
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        future.process(headers, body)
    assert excinfo.value.status == 401
    assert excinfo.value.code == "delivery_token_expired_or_future"


def test_bounded_body_and_retry_classification() -> None:
    receiver = fixture.WebhookReceiverFixture(clock=lambda: NOW, max_body_bytes=32)
    headers, body = fixture.build_delivery(EVENT, now=NOW)
    # The serialized delivery envelope is larger than the tiny body limit.
    with pytest.raises(fixture.DeliveryRejected) as excinfo:
        receiver.process(headers, body)
    assert excinfo.value.status == 413
    assert excinfo.value.code == "payload_too_large"

    assert fixture.classify_retry_status(200) == "acknowledged"
    assert fixture.classify_retry_status(204) == "acknowledged"
    for status in (408, 425, 429, 500, 503):
        assert fixture.classify_retry_status(status) == "retryable"
    for status in (400, 401, 403, 409, 413, 422):
        assert fixture.classify_retry_status(status) == "permanent"
