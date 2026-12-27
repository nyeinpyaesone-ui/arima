# ADR-010: Versioned API contracts, webhooks and MCP integration

- Status: Accepted for v0.1.0 on 2026-12-07
- Note: OpenAPI 3.1 is normative. Route-level operation coverage is present; full request/response schemas, examples and a generated client remain open deliverables.
- Date: 2026-12-02
- Related: ADR-008, ADR-009

## Decision

### REST and OpenAPI

- Public application API is versioned under `/api/v1`; resource names are plural nouns and HTTP methods express operations.
- OpenAPI 3.1 is the machine-readable source of truth for externally supported HTTP request/response contracts. Every implemented route must have an operation ID, auth requirements, request/response schemas, error responses, and examples where useful.
- Axum is the canonical Rust HTTP framework. The historical FastAPI implementation is a parity reference, not a second production API.
- Breaking contract changes require a new version or a documented migration window. Additive optional fields and new endpoints are preferred.
- Money and high-precision quantities are decimal strings in JSON. Timestamps are ISO 8601 UTC. IDs are UUID strings.
- Standard errors use a stable machine-readable code, human-readable message, request/correlation ID, and optional field violations. Do not leak SQL, stack traces, tokens, or secrets.

### ACID and mutation semantics

- A request that changes business state runs in a PostgreSQL transaction.
- Transaction-scoped tenant context, active-principal/permission checks, business writes, audit event, idempotency record, and outbox records must commit or roll back together.
- POST/PATCH/DELETE mutations that may be retried require a tenant-scoped `Idempotency-Key` and request fingerprint. Reusing a key with a different payload returns a conflict.
- Use optimistic version checks or explicit row locks for contested state transitions. Database constraints remain the final integrity boundary.
- Posted journals, finalized payroll, stock movements, and audit events are append-only; corrections are explicit compensating transactions.

### Webhooks

- Domain events are written to a transactional outbox in the same transaction as the business change.
- Delivery is at-least-once. Consumers must deduplicate by event ID; delivery attempts use bounded exponential backoff and dead-letter visibility.
- Sign webhook payloads with HMAC-SHA-256 and include event ID, event type, creation time, signature version, and timestamp. Enforce replay windows and rotate signing secrets without exposing them to clients.
- Webhooks carry notification data, not authority to bypass the API's authorization or business rules. Do not publish secrets or unnecessary personal data.

### MCP

- MCP is an adapter for approved assistant/tool integrations, not a replacement for REST or a direct database interface.
- Initial tools are read-only and call the same authorized application services as REST.
- Any future mutating MCP tool must use the caller's tenant/principal context, granular permission checks, approval rules where required, idempotency, audit, and the same domain transaction boundary.
- Tool schemas must be versioned and documented; tenant IDs supplied by an untrusted caller are never accepted as proof of tenant membership.

## Consequences

No MCP server, webhook dispatcher, or full OpenAPI document is claimed to exist merely because this ADR is added. Each capability is complete only when code, contracts, integration tests, security tests, and operational handling are merged and qualified.
