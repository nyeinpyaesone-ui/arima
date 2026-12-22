# Pre-deployment runbook

Repository-side sequence for shipping a merged change to a running environment. It is an
operator checklist, not an authorization: production (`ARIMA Ops / production`, Railway,
root Python `Dockerfile`) still requires explicit owner approval per
`docs/operations/secure-deployment-onboarding.md`, and staging remains gated by
`docs/operations/KUBERNETES-STAGING-PLAN.md`.

## 1. Before merging

- Required checks on the **exact** PR head SHA: `Rust compile and release build` and
  `Rust and PostgreSQL qualification`. A green run on an older head proves nothing.
  Confirm the DB-backed tests actually ran instead of skipping
  (`scripts/qualification/verify-pytest-results.py` and `ARIMA_REQUIRE_OUTBOX_TEST` enforce
  this in CI).
- `bash scripts/qualification/check-openapi-coverage.sh` and
  `python3 scripts/qualification/validate-openapi.py` pass.
- Merge order matters when two branches touch the same files. Land dependency/CI PRs first,
  then feature PRs, rebasing each one onto the new `main`.
- Record the Alembic head the merge introduces (`migrations/versions/`, currently
  `0038_outbox_dead_letter_replay`).

## 2. Schema rollout (hosted database)

The root `Dockerfile` starts `uvicorn` only; **it never runs migrations**. Apply them as the
migration identity before the new application behaviour is exercised.

```bash
export MIGRATION_DATABASE_URL=...        # arima_migrator (schema owner), never a runtime URL
export ARIMA_DB_RUNTIME_USER=arima_runtime   # required: migrations 0027 and 0029 grant/revoke against it
alembic current
alembic upgrade head
alembic current                          # must print the expected head
```

`ARIMA_DB_RUNTIME_USER` must be the **actual** non-owner runtime role of that database.
Migration `0027_idempotency_retention` fails closed without it, and using the wrong name
would revoke `DELETE` on `idempotency_keys` from the wrong role. Migration
`0029_stock_reconciliation_repair` also grants `EXECUTE` on its repair function to this
role and fails closed without it.

Then re-apply grants and verify, as the bootstrap/migration administrator:

```bash
psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/db/grant-runtime-privileges.sql
psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f scripts/qualification/rls-audit.sql
```

`grant-runtime-privileges.sql` is required after **every** schema change: it re-grants
baseline DML and re-applies the append-only carve-outs (audit events, stock movements and
balances, `alembic_version`, `idempotency_keys` DELETE, `integration_outbox`
UPDATE/DELETE, `dunning_levels` DELETE, `dunning_actions` UPDATE/DELETE,
`customer_promises` DELETE, read-only `permissions`). `scripts/db/verify-runtime-security.sql` asserts
the full CI role topology, including the `arima_outbox_worker` role; run it only where that
role exists, otherwise its worker assertions fail on an absent role rather than on a real
privilege regression.

### What this lineage adds

| Revision | Effect | Runtime compatibility |
|---|---|---|
| `0027_idempotency_retention` | Adds `arima_prune_idempotency_keys(uuid, interval, integer)`, a `SECURITY DEFINER` operator-only function (≥30 days, batch 1–1000, excludes AI-linked rows); revokes `DELETE` on `idempotency_keys` from the runtime role | Python parity runtime and Rust API only insert/update replay evidence, never delete it |
| `0028_ai_provenance` | Adds `ai_agent_runs.provenance` (`NOT NULL DEFAULT 'ai_generated'`) plus a check constraint | Additive with a server default; inserts that omit the column keep working |
| `0029_stock_reconciliation_repair` | Adds tenant-context-checked `SECURITY DEFINER` function `arima_repair_stock_balances(uuid)` with pinned `search_path` and runtime `EXECUTE`; seeds `inventory.stock.reconcile` | Runtime keeps no direct DML on `stock_balances`; the audited repair endpoint calls the function inside its idempotent transaction |
| `0030_audit_chain` | Adds `audit_events.request_id` plus per-tenant `chain_seq`, `prev_hash` and `event_hash`; trigger chains every insert (legacy rows labeled `legacy` and backfilled in time/id order) | Runtime inserts audit events as before; database computes the immutable per-tenant chain, including operator-script rows |
| `0031_ar_collections` | Adds `dunning_levels`, append-only `dunning_actions` and `customer_promises` with forced RLS, eligibility triggers, one-open-promise partial unique index and `finance.collections.*` permissions | Runtime configures levels, records dunning actions and resolves promises; deletes and dunning-action updates remain forbidden |
| `0032_budget_encumbrance` | Adds tenant-scoped `budgets`, `budget_lines`, `encumbrances`, `encumbrance_lines` with forced RLS and `finance.budget.*` / `finance.encumbrance.*` permissions | Runtime has SELECT+INSERT only; UPDATE/DELETE stay revoked and approve/lock go through the `0034` mediators |
| `0033_inventory_cycle_counts` | Adds `inventory_cycle_counts` and `inventory_cycle_count_lines` with forced RLS and `inventory.cycle_counts.*` permissions | Runtime has SELECT+INSERT only; start/approve/reject (posting runs through the approve mediator) go through `0034` functions |
| `0034_budget_cycle_mediators` | Adds least-privilege `SECURITY DEFINER` functions (`arima_budget_approve`, `arima_budget_lock`, `arima_budget_line_encumber`, `arima_cycle_count_start/approve/reject`) with pinned `search_path` and runtime `EXECUTE`; no table privilege changes | Runtime state transitions succeed only through the mediators; direct UPDATE/DELETE remains impossible |
| `0035_ap_payment_controls` | Adds `ap_payment_approval_rules`, `ap_payment_approvals`, `ap_vendor_bank_detail_changes` with forced RLS, supplier-payment approval/hold columns and `finance.supplier_payments.*` / `finance.ap.*` permissions | Runtime reads/inserts approvals and bank-detail changes, updates rules and bank-detail rows, never deletes; supplier-payment approval columns are updated through the approved payment path |
| `0036_ai_least_privilege` | Defense-in-depth for the optional `arima_ai` role (conditional on the role existing): revokes all schema/table/sequence/function privileges, then grants only `USAGE` on `public` and column-limited `SELECT (id, code, name, is_active)` on `public.suppliers` | No runtime-role change; the single allowlisted AI read (`procurement.search_suppliers`) stays app-layer and audited, with no direct table access for other data |
| `0037_idempotency_retention_audit` | Adds dry-run function `arima_prune_idempotency_keys_dry_run(uuid, interval, integer)` and audit table `idempotency_prune_audit` with forced RLS; operator invocations (dry-run + actual) recorded; runtime/outbox-worker/AI roles revoked | Runtime only inserts/updates idempotency evidence; prune is operator-only via SECURITY DEFINER function |
| `0038_outbox_dead_letter_replay` | Adds bounded dead-letter replay: dry-run `arima_outbox_dead_letter_dry_run`, single `arima_outbox_dead_letter_replay`, batch `arima_outbox_dead_letter_batch_replay` with `replay_token` idempotency; audit table `outbox_replay_audit` with forced RLS; runtime/outbox-worker/AI roles revoked | Operator-only replay; runtime never directly accesses outbox; worker API only via claim/ack/fail |
| `0039_ai_read_role_least_privilege` | Creates `arima_ai_read` role with column-limited SELECT (id, code, name, is_active) on `public.suppliers`; forced RLS; no other table/function/sequence grants; negative PG tests verify boundary | AI tool calls use separate read-only pool; runtime unaffected; app-layer authorization still required |

All thirteen revisions are reversible (`alembic downgrade 0026_supplier_advances_force_rls`
restores the prior grants). Prefer rolling forward; a downgrade drops the collections,
budget, cycle-count and AP-payment tables/functions/permissions, repair and pruning
functions, revocations and the audit chain columns/trigger. Downgrades must drop a table's
policies with the table (or before it): `DROP POLICY ... ON <table>` after `DROP TABLE`
fails with `UndefinedTable` because `IF EXISTS` covers the policy, not the table — the
`0035` downgrade records this trap.

## 3. Application rollout

- Production deploys the repository-root Python `Dockerfile` on a push to `main`; the Rust
  images are not wired into the production service.
- After the deploy, verify `GET /health/live`, `GET /health/ready` and authenticated traffic
  against a real tenant before announcing completion.
- Rollback is a redeploy of the previous known-good image, not a code revert on `main`.
  If the schema must also roll back, downgrade the database first and expect the previous
  application version to restore the old privileges.

## 4. Versioned release images

```bash
git tag -s vX.Y.Z <sha> && git push origin vX.Y.Z
# or: Actions -> ARIMA Release -> Run workflow -> tag: vX.Y.Z
```

`release.yml` validates `scripts/ci/verify-release-metadata.sh` against the tag, publishes
version tags only (no `:latest`, `make_latest: false`), records both image digests plus the
Alembic head and validation evidence in `release-manifest.json`, and requests Buildx SBOM
and `provenance: mode=max`. GitHub `latest` must not be repointed by hand.

## 5. Staging (Kubernetes)

Blocked until every item below exists; do not deploy a mutable tag or the checked-in
placeholder manifests.

| Requirement | Current state |
|---|---|
| `staging` environment secret `KUBE_CONFIG_STAGING` (base64 kubeconfig) | absent — deploy job fails closed |
| `staging` environment variable `STAGING_KUBE_CONTEXT` (non-production) | absent |
| Published release API and worker images with digests | produced by tag-driven `release.yml` via `reusable-container-publish.yml`; dispatch staging with `image-tag=<published tag>` |
| Approved default-deny NetworkPolicy plus narrow API/worker, DNS, database and webhook exceptions | missing; `scripts/operations/staging-deploy-preflight.py` rejects it |
| Staging PostgreSQL with separate runtime/worker/migration roles, staging OIDC issuer, approved webhook receiver and secret delivery | operator-supplied |
| `python3 scripts/operations/staging-deploy-preflight.py <rendered.yaml>` passes on the operator-rendered manifest | passes only after digests and NetworkPolicy are supplied |

The deploy workflow pins registry-reported digests into a temporary copy, refuses a
production-looking kube context, requires the `arima-staging` confirmation input, and waits
for rollout. A successful rollout is not ERP acceptance.
