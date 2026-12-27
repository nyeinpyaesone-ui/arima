# ADR-015: Inbound webhook receiver scope for v0.1.0

- Status: Accepted (dated deferral of a production receiver)
- Date: 2026-12-15
- Related: ADR-010, ADR-011, `docs/software/integration/webhook-receiver-contract.md`

## Context

The transactional outbox worker delivers signed events to an HTTP destination. There is no
inbound webhook receiver service in the repository, and adding one would be a new deployable
with its own Secure SDLC, secret-rotation, dedupe storage, replay window, retry/2xx semantics
and staging destination. The engineering plan asks for a receiver contract and deterministic
fixture now, without authorizing a production service before the target integration is approved.

## Decision

1. Do not add a production inbound receiver deployable in v0.1.0. The outbox receiver endpoint
   is an external/staging destination that must satisfy the contract in
   `docs/software/integration/webhook-receiver-contract.md`.
2. Ship a deterministic reference fixture and tests
   (`scripts/qualification/webhook_receiver_fixture.py`, `tests/test_webhook_receiver_contract.py`)
   that verify the HS256 delivery token claims, payload hash canonicalization, replay window,
   event-id/Idempotency-Key deduplication, bounded payload and retry/2xx classification.
3. Any future repository-hosted receiver must be proposed in a new ADR with an owner, staging
   receiver URL, durable dedupe store, secret management/rotation plan, bounded body/rate limits
   and qualification plan. It must not bypass API authorization or business rules.

## Consequences

- Staging qualification must provide an external HTTPS receiver that implements this contract;
  the fixture is a test double, not a production service.
- No new service, deployment unit or credential is introduced by this deferral.
