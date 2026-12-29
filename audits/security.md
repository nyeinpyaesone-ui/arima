# Security audit — arima

> Historical audit snapshot — retained for traceability only. Per AGENTS.md, it does not override current source documents and does not qualify any commit newer than the HEAD cited inside.

## Summary: 0 critical · 2 major · 1 minor

Static review at HEAD `02ce193e0a901942e1cb6ef62ddaf19d5a3215e9` (main == origin/main). Scope: the changed files in the QA context pack — `rust-api/src/auth.rs`, `ai_agent.rs`, `ai_tools.rs`, `ap_payment_controls.rs`, `migrations/versions/0036_ai_least_privilege.py`, `scripts/db/verify-runtime-security.sql`, `scripts/db/grant-runtime-privileges.sql`, `.devcontainer/compose.yaml`, `k8s/staging/api.yaml`, plus authN/authZ paths under `rust-api/src/`. Reviewed read-only only; no tests, builds, Compose, database, or cluster were run; no source file was modified; no secret value was read back or printed.

Coverage with no findings:
- Injection: all business-route SQL in the scoped files uses parameterized `sqlx::query`; dynamic DDL in migration `0036` uses quoted identifiers and escaped string literals (no user input interpolated). `AssertSqlSafe` usages in other modules use branch-selected identifiers, not request data.
- RLS/least-privilege: migration `0036` grants `arima_ai` only `USAGE` on `public` and `SELECT(id, code, name, is_active)` on `suppliers`; `verify-runtime-security.sql` asserts forced RLS on every tenant table, runtime/worker/AI role least privilege, no privileged-role membership, and no runtime schema/table ownership. `grant-runtime-privileges.sql` matches that contract.
- Secrets: Compose forwards DB/outbox secrets via required env (`.env` gitignored, mode 0600); the outbox worker enforces `ARIMA_OUTBOX_WEBHOOK_SECRET` >= 32 chars, HTTPS-except-loopback webhook URL with no embedded credentials/query/fragment, and signs deliveries with a short-lived HS256 JWT (`X-Arima-Delivery-Token`, payload SHA-256, exp = iat + 300s). The receiver contract fixture verifies with `hmac.compare_digest`, required claims, iat/exp bounds, clock skew, payload hash, event-id match, and idempotency dedupe with conflict detection.
- AuthN: OIDC issuer/audience/JWKS validation requires HTTPS in production, origin-match + no credentials/query/fragment on JWKS URLs, no redirects, 5s timeouts, RS256/ES256 only (HS256 rejected — no alg confusion), `exp`/`iat` required, future-iat rejected, `user_metadata` excluded as a tenant claim, tenant context bound to the identity row. JWKS cache has refresh cooldown (no request storm).
- Tenant context: `set_config('app.tenant_id', $1, true)` (transaction-local) in `auth.rs`, `domain.rs`, `ap_payment_controls.rs`, `finance.rs`, `ai_tools.rs`; never session-persistent. Owner-scoped checks (`payment_tenant != p.tenant_id` → NOT_FOUND, etc.) present on payment/AI-run reads/writes.

---

### [MAJOR] Database transaction held across the JWKS network fetch (connection-pool exhaustion DoS)

- Where: `rust-api/src/auth.rs:455-464` (`authenticate_in_transaction`) runs `verified_claims(token)` — which may fetch JWKS over HTTP with a 5s timeout — while the caller's transaction is already open. Invoked via `domain::authorize_in_transaction` (domain.rs:56-64) on an open transaction by `rust-api/src/ap_payment_controls.rs:452,707,835,1036` (approve/reject/hold/bank-detail-verify), `rust-api/src/ai_agent.rs:349,695,750`, `rust-api/src/ai_tools.rs:142`, and most other modules.
- Weakness: `authenticate_in_transaction` re-verifies the OIDC token after the caller has begun a transaction, violating the "never hold a DB transaction across a network call" rule. A pooled connection stays open during the JWKS fetch.
- Attack path: An authenticated principal holding any permission checked through `authorize_in_transaction` sends ~10 concurrent requests timed to a JWKS cache miss (cold start, or just after the 300s TTL; an unknown `kid` also forces a refresh that only returns `InvalidToken` after the fetch). Each request holds a DB connection during the up-to-5s fetch. The pool is capped at 10 (`DATABASE_MAX_CONNECTIONS`, `main.rs:53`), so the pool is exhausted and every DB-backed endpoint returns `SERVICE_UNAVAILABLE` (denial of service) until leases/TTL expire.
- Fix: Verify the token before opening the transaction (use `authenticate`/`domain::authorize`, which run `verified_claims` pre-`begin`), and pass the already-validated `Principal` into `authorize_in_transaction` so it performs no network fetch while holding a transaction.

### [MAJOR] AP hold/release-hold share one permission with no segregation or placer binding (financial control bypass)

- Where: `rust-api/src/ap_payment_controls.rs:672-805` (`hold_payment`, permission `finance.supplier_payments.hold`) and `:807-929` (`release_hold`, same permission). `hold_payment` stores only `hold_reason` — no `hold_by`.
- Weakness: Placing and releasing a supplier-payment hold require the identical permission, and there is no record of who placed the hold. Any principal with the hold permission can reverse any hold, defeating the hold-as-review-gate control.
- Attack path: A supervisor places a hold (`HELD`) on a suspicious draft payment to block posting pending review. A peer with the same `hold` permission releases it (`HELD` → `PENDING`), removing the review gate. If that peer also holds `finance.supplier_payments.approve` and is not the payment's creator, the approval SoD (approver ≠ creator) is satisfied, the payment is approved, and `settlement::post_supplier_payment` can post it — unauthorized payment execution enabled by a reversible hold control.
- Fix: Split the right (separate `release_hold` permission or require release by a different role), record `hold_by` on `supplier_payments`, and enforce that the releaser differs from the placer.

### [MINOR] OIDC `nbf` not declared as required; not-before enforcement relies on library default

- Where: `rust-api/src/auth.rs:405-412` (`verified_claims`: `validation.required_spec_claims = ["exp","iat","iss","sub"]`; no explicit `validation.validate_nbf`).
- Weakness: `nbf` is not in `required_spec_claims` and `validate_nbf` is not explicitly enabled, so not-before enforcement depends on the jsonwebtoken library default. Tokens issued by the OIDC provider without an `nbf` are accepted with no activation-delay check.
- Attack path: If the identity provider omits `nbf` (permitted by OIDC) or uses `nbf` to delay token validity (e.g., during key rollover), the API applies no explicit not-before gate; enforcement is implicit and could be silently dropped by a future library default change.
- Fix: Add `nbf` to `required_spec_claims` and set `validation.validate_nbf = true` explicitly so not-before validation is declarative and independent of library defaults.
