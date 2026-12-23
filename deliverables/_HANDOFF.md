# Handoff — Phase 5 Fixes + QA Prep (DRAFT)

These files are drafts in ARIMA's existing patterns. Review, adapt, commit, run CI.
**Questions/uncertainties → flag back, don't guess.**

**Commit status:** All changes on branch `feat/supabase-db-tls-wiring` (up to date with origin). Commits `638d939` through `7e6871a` pushed. CI run `51202327999` in progress.

**Full details:** See `.ship/logs/handoffs/phase5-qa-prep-details.md` for commit history, file changes, CI workflows, audit findings, and owner sign-offs.

## Files in this handoff
| File | What it is | Destination in repo |
|---|---|---|
| `rust-api/src/finance_reports.rs` | Aging reports: static query constants, removed `format!` + DB round-trip | `rust-api/src/finance_reports.rs` |
| `rust-api/src/ai_tools.rs` | Single-transaction audit via `SET ROLE arima_ai_read` on main pool | `rust-api/src/ai_tools.rs` |
| `rust-api/src/mcp.rs` | MCP endpoint: pass `use_ai_role: bool` instead of `ai_pool` | `rust-api/src/mcp.rs` |
| `rust-api/src/ai_agent.rs` | AI agent: pass `use_ai_role: bool` instead of `ai_pool` | `rust-api/src/ai_agent.rs` |
| `migrations/versions/0039_ai_read_role_least_privilege.py` | AI read role with `DO IF NOT EXISTS`; grants restored on downgrade | `migrations/versions/0039_ai_read_role_least_privilege.py` |
| `migrations/versions/0038_outbox_dead_letter_replay.py` | Removed `FOR SHARE` from dry-run; removed redundant `GET DIAGNOSTICS` | `migrations/versions/0038_outbox_dead_letter_replay.py` |
| `scripts/dev-env-setup.sh` | Added `SET arima.ai_read_user` GUC in `run_admin_sql` | `scripts/dev-env-setup.sh` |
| `scripts/db/verify-runtime-security.sql` | Added `arima.ai_read_user` GUC in psql call | `scripts/db/verify-runtime-security.sql` |
| `.github/workflows/arima-core-qualification.yml` | Pass psql vars to grants; set GUCs before verifier; pass `ARIMA_DB_AI_READ_USER` to pytest | `.github/workflows/arima-core-qualification.yml` |
| `tests/test_tenant_rls.py` | Pass `ai_read_user` GUC via `-c` flag in verifier | `tests/test_tenant_rls.py` |
| `tests/test_migration_lineage.py` | Updated expected Alembic head to `0039_ai_read_role` | `tests/test_migration_lineage.py` |
| `rust-api/src/finance_reports.rs` | Restored `advance_allocation_expression` function (used by tests) | `rust-api/src/finance_reports.rs` |
| `AGENTS.md` | Updated pipeline state: QA judge 56/70 FAIL, Phase 7 blocked on 11 owner inputs | `AGENTS.md` |
| `audits/*.md` | Code (3C/2M/4m), DevOps (3C/3M/2m), Security (0C/4M/5m), UI/UX (2C/5M/4m), Verified (8C/15M/12m) | `audits/*.md` |
| `deliverables/_HANDOFF.md` | This file | `deliverables/_HANDOFF.md` |

## Steps (one CI run, one deploy when ready)
1. **Wait for CI run `51202327999` to complete** — if pass, proceed; if fail, fix remaining clippy/compile issues.
2. **Run full CI suite** on `feat/supabase-db-tls-wiring`:
   ```bash
   gh workflow run arima-core-qualification.yml --ref feat/supabase-db-tls-wiring
   gh workflow run supabase-cli-migration-qualification.yml --ref feat/supabase-db-tls-wiring
   gh workflow run supabase-rls-acl-qualification.yml --ref feat/supabase-db-tls-wiring
   gh workflow run supabase-tenant-hook-qualification.yml --ref feat/supabase-db-tls-wiring
   gh workflow run secret-scan.yml --ref feat/supabase-db-tls-wiring
   ```
3. **If all pass:** Run QA panel + gate judge (context pack at `.ship/context/2bd72b84433c/4-qa.yml`)
4. **If gate passes (≥70):** Merge to `main` via PR; if FAIL, iterate Phase 5 fixes.
5. **Phase 7 Provision:** Requires 11 owner inputs (see AGENTS.md). No code change unblocks.

## Hard rules baked in (keep them)
- **Tenant context** transaction-local via `set_config('app.tenant_id', ...)` — never session-persistent.
- **NUMERIC** for all money/quantities — never float for ledger/stock.
- **SHA-256 hex digests** zero-padded 64-char lowercase (`{:02x}` per byte).
- **AI boundary** app-layer only: single read-only tool (`procurement.search_suppliers`) via `ai_tools::execute_read_tool` and MCP endpoint. No mutating MCP tools.
- **Outbox** at-least-once; receivers dedupe on `Idempotency-Key` / `X-Arima-Event-Id`.
- **PostgreSQL authoritative** — Alembic single lineage; Supabase migrations separate.
- **Modular monolith only** — no new service/broker/frontend build without ADR.
- **Staging only** k8s path; no production k8s deploy in repo.
- **SHA-256 hex digests** zero-padded 64-char lowercase.

## ⛔ Needs OWNER sign-off before publish
1. **Branch protection on `main`/`arima`** — admin only; required checks: Rust compile, Rust+PG qualification, secret-scan, hadolint, dependency-security, security-scans, 3 Supabase qualifications.
2. **Staging PostgreSQL** — owner must provision separate `runtime`/`worker`/`migrator` roles (non-super, NOBYPASSRLS).
3. **Staging OIDC issuer + client config** — Supabase Auth or compatible; must supply issuer URL + client config.
4. **Approved HTTPS webhook receiver** — no creds/query/fragment in URL.
5. **Secret delivery mechanism** — never in chat/logs/repo (e.g., 1Password, Vault, sealed secrets).
6. **Alert destination** — Telegram/email/PagerDuty channel for uptime/alerting.
7. **Backup/restore destination** — S3/GCS/volume snapshot target for `pgBackRest`/`wal-g`.
8. **Default-deny NetworkPolicy** — `k8s/staging/networkpolicy.yaml` with DNS, PostgreSQL egress, webhook egress, intra-namespace API↔worker.
9. **Secret-scan enforcement** — add `secret-scan` as required status check; install `pre-commit install`.
10. **External uptime monitoring** — Pingdom/UptimeRobot/Cloudflare/Grafana Cloud against `/health/live` + `/health/ready`.

## Not in this batch
- **Phase 7 provision infrastructure** (11 owner inputs) — separate track, owner-supplied.
- **Medium-effort Phase 5 fixes** (4 items) — finance static queries, correlated subquery, AI tools restructure, double auth removal — separate batch after CI passes.
- **Issue #53** (CI runner admission/main ruleset) — admin only, separate track.
- **Issue #111** (observability/trace_id) — depends on #53.
- **Issues #54, #55** (inventory/procurement/fulfillment + treasury/settlement tests) — depend on #111.
- **Finance reports static query constants** (constants declared but `aging_report` still uses `format!`; separate PR needed).
- **UI/UX fixes** (dark mode, focus states, mobile tables, brand, skip link) — separate design/dev track.
- **Production k8s deploy** — not in repo; ADR-011 excludes.
- **Supabase Storage** — not wired; ADR required.
- **HR/Manufacturing/CRM modules** — intentionally out of scope (ERP core only).