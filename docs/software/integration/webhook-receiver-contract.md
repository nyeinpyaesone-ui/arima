# Outbox webhook receiver contract

## Scope and decision

There is **no production inbound receiver service** in ARIMA v0.1.0. This document defines the
contract an external staging/production receiver must implement, and
`scripts/qualification/webhook_receiver_fixture.py` plus
`tests/test_webhook_receiver_contract.py` provide a deterministic reference test double. A
repository-hosted receiver requires a separate accepted ADR (see
[ADR-015](../architecture/adr/ADR-015-inbound-webhook-receiver-scope.md)).

## Delivery request

The outbox worker sends one HTTP `POST` to the configured receiver URL with:

| Header | Value |
|---|---|
| `Content-Type` | `application/json` |
| `X-Arima-Event-Id` | event UUID from the outbox row |
| `Idempotency-Key` | same event UUID |
| `X-Arima-Delivery-Token` | short-lived HS256 JWT described below |

Body (JSON object):

```json
{
  "id": "<event-uuid>",
  "tenant_id": "<tenant-uuid>",
  "event_type": "sales.order.confirmed",
  "aggregate_type": "sales_order",
  "aggregate_id": "<aggregate-uuid>",
  "occurred_at": "<postgres timestamp string>",
  "attempt": 1,
  "payload": {"example": "event-specific data"}
}
```

The worker does not follow redirects, times out after 10 seconds, delivers at most eight events
concurrently, and uses the receiver URL only over HTTPS (HTTP is allowed only for loopback
development). The URL must not contain credentials, a query string or a fragment. The shared
webhook secret must be at least 32 characters and is provisioned out-of-band; never log it.

## Delivery token (HS256 JWT)

The token uses `alg=HS256` with HMAC-SHA-256 over `base64url(header).base64url(claims)` signed
with `ARIMA_OUTBOX_WEBHOOK_SECRET`. Required header: `alg: "HS256"`, `typ: "JWT"`. Required
claims:

| Claim | Requirement |
|---|---|
| `sub` | exactly `arima-outbox-worker` |
| `tenant_id` | matches body `tenant_id` |
| `event_id` | matches body `id`, `X-Arima-Event-Id` and `Idempotency-Key` |
| `event_type` | matches body `event_type` |
| `aggregate_type` | matches body `aggregate_type` |
| `aggregate_id` | matches body `aggregate_id` |
| `payload_sha256` | lowercase 64-character SHA-256 hex of canonical `payload` bytes |
| `iat` | integer issued-at Unix seconds |
| `exp` | integer expiry Unix seconds; `exp - iat` must be no more than 300 seconds |

Canonical payload bytes are UTF-8 JSON with object keys sorted lexicographically, no insignificant
whitespace, and no ASCII-escaping of non-ASCII characters (`json.dumps(payload, sort_keys=True,
separators=(",", ":"), ensure_ascii=False).encode("utf-8")`; Rust `serde_json::to_vec` on
`serde_json::Value` produces the same representation for contract payloads). Event payloads must
not contain binary floating-point money/quantity values.

The receiver must reject missing, malformed, unsupported-algorithm (`none`), incorrectly signed,
expired/future-dated (allow only a small configured clock skew) or mismatched tokens with HTTP
`401`/`403`; these are permanent failures for the worker. The token lifetime bounds replay of
the signed request, while durable event deduplication is required for the full operator replay
horizon (at least 30 days, matching the idempotency retention policy).

## Bounded payload

Receivers must enforce a request body limit (the reference fixture uses **1 MiB**) and return
`413` before processing oversized requests. The worker treats `413` as permanent and dead-letters
the event. Do not buffer unbounded bodies in memory.

## Deduplication and replay

Delivery is **at least once**: a crash after receiver acceptance and before worker
acknowledgement causes redelivery. The receiver must atomically record a deduplication key for
`(tenant_id, event_id)` (equivalently `X-Arima-Event-Id` / `Idempotency-Key`) in durable storage
with the canonical payload hash and side-effect/response result:

- first valid delivery: perform the side effect idempotently within a transaction, persist the
  dedupe record and return `2xx`;
- repeated valid delivery with the same event ID and **same canonical payload**: do not repeat the
  side effect; return the same `2xx` result (or a benign duplicate `200`);
- same event ID/Idempotency-Key with a **different canonical payload**: reject with `409` and do
  not apply a second side effect;
- expired/mismatched token or headers: reject before dedupe mutation.

The fixture implements this in-memory contract deterministically with a fixed clock; it is not a
production server and does not provide persistence, TLS termination or rate limiting.

## Response and retry classification

The worker acknowledges an event only on `2xx`. Its classification matches the reference fixture:

| Receiver outcome | Worker behavior |
|---|---|
| Any `2xx` | Acknowledge event in PostgreSQL (`published_at`, lease cleared) |
| `408`, `425`, `429` or any `5xx` | Retryable failure; bounded exponential retry, dead-letter after max attempts |
| Transport timeout/connection failure | Retryable failure; bounded exponential retry |
| Other `4xx` (including `400`, `401`, `403`, `409`, `413`, `422`) | Permanent failure; dead-letter immediately |

The receiver should make side effects idempotent before returning `2xx`; returning success before
durable processing risks silent event loss. A `2xx` received after lease loss is not acknowledged
by the worker, so redelivery and receiver dedupe remain the correctness boundary.

## Reference fixture and qualification

- `scripts/qualification/webhook_receiver_fixture.py`: deterministic HS256 token builder,
  canonical payload hash, claim/header/body validation, replay window, bounded body and dedupe
  test double, plus retry status classifier.
- `tests/test_webhook_receiver_contract.py`: verifies valid delivery/dedupe, conflicting replay,
  tampered/unsupported/expired tokens, mismatched header/body/claims, oversized body and retry
  classification. It runs in the Python test suite without starting a service or database.

Use these artifacts when building a staging receiver; do not deploy the fixture itself.
