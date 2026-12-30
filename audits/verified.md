# Verified findings — arima
## Summary: 0 critical (verified) · 1 major · 0 minor · (dropped: 0 fabricated, 0 unverified)

### [MAJOR] Python OIDC JWKS cache missing refresh cooldown → DoS amplification   (raised by: ship-security-reviewer)
- file:line: `app/auth.py:73-116,141-162`
- repro: Sending a JWT with an unknown `kid` value to the API causes `verify_access_token` → `load_jwks(issuer, force_refresh=True)` to be called, bypassing the cache expiry check and making two outbound HTTPS requests (OIDC discovery `/.well-known/openid-configuration` + JWKS URI fetch), each with a 5-second timeout. With concurrent requests, this can exhaust the async worker pool, causing SERVICE_UNAVAILABLE for all DB-backed endpoints.
- fix: Add a per-issuer refresh cooldown in `load_jwks`: track `last_refresh` timestamp per issuer and only refresh if the elapsed time exceeds a minimum (e.g., 30s), even when `force_refresh=True`. Alternatively, remove the `force_refresh=True` call and rely solely on the existing TTL cache expiry (`JWKS_CACHE_TTL_SECONDS = 10800`, 3h). Document the cooldown value and rationale in `app/auth.py` and `docs/operations/environment-variables.md`.

---

Dropped / deduped ledger:
- Dropped (already-fixed): 3. (1) AP auto-overrides explicit rejections — `rust-api/src/ap_payment_controls.rs:496-528` already checks `rejected_count > 0` before auto-approval; fix committed in e15b5b4. (2) supplier_payments.approved_by never populated — both auto and manual approval paths set `approved_by=$2, approved_at=now()`; fix committed in e15b5b4. (3) Aging/trial-balance READ COMMITTED inconsistency — `begin_report` at `rust-api/src/finance_reports.rs:20-38` already issues `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` after `pool.begin()`; fix committed in a3e8fb2. None were inferences from naming; each was a previously-resolved finding re-reported at current HEAD.
- Dropped (unverified — cannot state a concrete failure): 0. The one verified finding (JWKS cache cooldown) has a concrete reproduction condition stated from source inspection.
- Deduped (merged into another finding): 0. Each finding is a distinct root cause; no two findings share the same root cause.
- `[verifier-discovered]` additions: 0. No new issue surfaced during verification beyond the panel's findings.

## Verification limitation (stated explicitly)
No `cargo test`/`clippy`/build, live DB/PostgreSQL, pytest, docker/compose, or kubectl/cluster commands were executed in this sandbox (none available). Confirmation is by static file re-reading only, against the cited `file:line` locations, with concrete reproduction conditions stated. Findings are marked "verified" in the sense of "confirmed present in source at HEAD 7dbf1e8 with a reproducible condition," not "executed via test run."