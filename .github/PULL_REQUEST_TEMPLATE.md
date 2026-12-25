<!--
Thank you for contributing to ARIMA. Before opening this PR:

1. Read docs/agents/ENGINEERING-PLAYBOOK.md and docs/agents/CODING-STANDARDS.md
2. Ensure the change is on a clean branch off origin/main
3. Run the applicable qualification chain (see `docs/agents/DEVELOPER-GUIDE.md` — Commands)
4. Never commit secrets, tokens, or production DB URLs

Replace each [bracketed] placeholder. Remove empty sections if not applicable.
-->

## Summary

**What:** One-sentence description of the behavior change.

**Why:** Problem this solves, with a link to the issue or ADR if one exists.

**Scope:** Files or modules touched, and any out-of-scope items deliberately deferred.

---

## Changed behavior

Describe the before/after behavior from a caller's perspective. Include example request/response pairs if the API surface changes.

---

## Migration impact (if `migrations/` changed)

| Question | Answer |
|----------|--------|
| New Alembic revision? | yes / no |
| Revision ID | `<revision>` |
| Single parent? | yes / no |
| Downgrade tested? | yes / no / N/A (documented irreversible) |
| `ARIMA_DB_RUNTIME_USER` required? | yes / no |
| Tenant-owned tables added? | yes / no — forced RLS + grants added |

If yes to any: run the downgrade locally and attach the output. Never edit an already-applied migration.

---

## Grants / roles / SECURITY DEFINER changes (if applicable)

- `scripts/db/grant-runtime-privileges.sql` updated: yes / no / N/A
- `scripts/db/verify-runtime-security.sql` green: yes / no / N/A (run via `tests/test_tenant_rls.py`)

---

## OpenAPI coverage

- `api/openapi.yaml` updated: yes / no / N/A
- `bash scripts/qualification/check-openapi-coverage.sh` passed: yes / no / N/A
- New `.route(...)` method+path matched in OpenAPI: yes / no / N/A

---

## Tests

| Command | Result |
|---------|--------|
| `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check` | pass / fail / not run |
| `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings` | pass / fail / not run |
| `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features` | pass / fail / not run |
| `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin arima-api` | pass / fail / not run |
| `cargo build --manifest-path rust-api/Cargo.toml --locked --release --bin outbox-worker` | pass / fail / not run |
| `.venv/bin/ruff check app migrations tests` | pass / fail / not run |
| `.venv/bin/pytest` | pass / fail / not run |
| `bash scripts/qualification/check-openapi-coverage.sh` | pass / fail / not run |
| `bash scripts/qualification/run-rust-qualification.sh` | pass / fail / skipped (needs `RUST_DATABASE_URL`) |
| `bash scripts/qualification/test-outbox-worker.sh` | pass / fail / skipped (needs `ARIMA_DB_ADMIN_URL` + `ARIMA_OUTBOX_DATABASE_URL`) |

Include negative permission, cross-tenant, duplicate/idempotency, concurrency, and failure-recovery cases for sensitive operations.

---

## Security / privacy impact

- AuthZ checked explicitly (never trust request-supplied tenant ID): yes / no / N/A
- Tenant context transaction-local (`set_config(..., true)`): yes / no / N/A
- No DB transaction held across network call: yes / no / N/A
- Exact `NUMERIC` used for money/qty (no float): yes / no / N/A
- Audit payload avoids unnecessary sensitive fields: yes / no / N/A
- Error codes stable; no SQL/internal text exposed: yes / no / N/A

---

## Rollback path

Describe how to revert this change if it causes a production incident, including any data migration reversal steps.

---

## Unimplemented scope

List anything this PR deliberately leaves out, with a reference (issue/ADR) if tracked elsewhere.

---

## Checklist

- [ ] Branch is off `origin/main`, clean tree
- [ ] Relevant change-type follow-ups completed (see `docs/agents/DEVELOPER-GUIDE.md` — Change-type follow-ups)
- [ ] `cargo fmt` / `cargo clippy -D warnings` clean
- [ ] `cargo test --all-targets --all-features` green (or skips documented)
- [ ] OpenAPI + coverage script updated
- [ ] Migration downgrade tested (if schema changed)
- [ ] Runtime security grant/verify scripts updated + green (if grants changed)
- [ ] Contract tests added for externally visible behavior
- [ ] Security/privacy questions answered above
- [ ] No secrets or credentials committed

---

**Reviewer note:** This PR touches [business route / service route / outbox worker / migration / k8s manifest / CI workflow]. Apply the corresponding change-type follow-ups (see `docs/agents/DEVELOPER-GUIDE.md` — Change-type follow-ups).
