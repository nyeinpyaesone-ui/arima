# Research 04 — Case studies and implementation playbooks for SMB ERP rollouts

- Date: 2026-12-31
- Worktree: `/home/devuser/workspace/arima-arch-alignment` (HEAD `076a0ff0`)
- Scope: concrete, reusable deployment/implementation patterns ARIMA can learn from — phased rollout
  (inventory + procurement + POS + finance), master data cleanup, opening balances, multi-branch /
  multi-warehouse setup, least-privilege roles, backups/restore, training/adoption, outage/rollback.
- Evidence rules used here: no invented case studies, customer counts, logos, quotes, URLs or metrics
  (CONSTITUTION.md: "No invented testimonials, metrics, logos, or customer counts"). No public ARIMA
  customer outcomes exist, so every item below is either a **reference implementation pattern** from
  widely published vendor/partner methodologies or a **repo-grounded adoption recommendation**.

## Confidence and source basis

| Tag | Meaning |
|---|---|
| `[repo]` | Directly evidenced in this repository (file/doc cited). |
| `[pattern]` | Well-established public implementation practice from Odoo / ERPNext / NetSuite partner and community methodology, described at general level (no specific claim, figure or citation invented). |
| `[inference]` | Our own reasoning about how a pattern maps to ARIMA; not yet validated with a real rollout. |
| Confidence | High = multiple independent bases agree; Medium = pattern is mainstream but ARIMA fit is inferred; Low = plausible but unverified in MMK/SMB context. |

## 1. Why "playbooks" instead of case studies

- Public SMB ERP "success stories" are mostly vendor marketing; using their numbers would violate the
  no-invented-metrics rule and could not be independently checked. `[pattern]`
- What is genuinely transferable is the **sequence and control points** that implementation partners
  repeat across products: scope a thin first release, clean data before configuring, freeze and
  reconcile opening balances, pilot one site, train role-by-role, rehearse restore/rollback, then
  widen. `[pattern]`
- ARIMA has no production customers and explicitly says so ("internal/self-hosted platform, not a
  metered SaaS"; "staging is not approved for production traffic"). Playbooks here are therefore
  **readiness artifacts and pilot guardrails**, not proof of deployed outcomes. `[repo]` PROJECT.md §8,
  POSITIONING.md honest limits.

## 2. Reference patterns (general level, no invented metrics)

- **Odoo-style app/module activation**: install a small app set first (inventory/purchase/sales/
  accounting), configure company/warehouse data, defer optional apps; partners use a phased
  configuration → data import → user acceptance → go-live sequence. `[pattern]` Medium confidence on
  exact partner steps; High on the "thin first scope" shape.
- **ERPNext-style setup and opening data**: guided setup, chart-of-accounts import, item/customer/
  supplier import via a data-import tool, opening balances loaded as explicit opening journal/stock
  entries dated at the cutover, and a stock reconciliation step. `[pattern]` High confidence.
- **NetSuite-style phased rollout**: pre-configuration of chart of accounts/tax/currencies, data
  migration with validation, user acceptance testing, then a go-live with a short parallel run;
  one-world/multi-subsidiary setup adds consolidation and intercompany complexity. `[pattern]` Medium.
- **Recurring failure modes reported across vendor communities**: dirty item/customer master data,
  underestimated data migration, scope creep before stabilization, skipped UAT, no process owner after
  go-live, and heavy customization before basic flows work. `[pattern]` High confidence (consistent
  across ecosystems).
- Caveat for ARIMA: MMK/FX, Myanmar tax, costing/valuation and payroll are out of current scope, so
  Odoo/ERPNext/NetSuite checklists that assume a tax engine or payroll must be trimmed, not copied.
  `[inference]` `[repo]` POSITIONING.md anti-goals.

## 3. ARIMA-aligned rollout playbook (recommended, pilot-shaped)

0. **Readiness gate** — only test tenant, test data and an approved environment until production
   OIDC login/session, staging approval and explicit cutover approval exist. `[repo]` README.md
   current limitations; ROADMAP.md deferred cutover; USER-GUIDE.md "stop and ask the environment owner".
1. **Scope the first wave** — Inventory + Procurement + Sales/Fulfillment + Finance/GL posting first;
   add POS only for cash-only register use (non-cash tenders require verified provider settlement,
   which does not exist yet). Manufacturing/HR/CRM stay out of wave 1 (partial modules). `[repo]`
   ERP-IMPLEMENTATION-ROADMAP.md Phase 4; POSITIONING.md honest limits; `[pattern]` thin-scope.
2. **Master data cleanup** — one owner per data domain, a canonical template and validation rules:
   items (base UOM + conversions; no bins/lots yet), suppliers, customers, warehouses, branches,
   chart of accounts, accounting periods, permission-bearing roles. De-duplicate and standardize
   *before* import; never bulk-fix posted records (immutability + reversal is the ARIMA rule).
   `[repo]` module-ownership.md tables; `[pattern]` High confidence.
3. **Multi-branch / warehouse setup** — create branches, warehouses and branch↔warehouse assignments
   first, then items/opening stock per warehouse. Caveat: branch-scoped authorization is **not wired**
   today (permission codes are global), and there is no picking/bins/slotting; plan warehouse ops around
   transfers/adjustments/cycle counts. `[repo]` module-ownership.md Organization + Warehouse.
4. **Opening balances (cutover freeze)** — freeze legacy system on a cutover date; load opening GL
   trial balance, open AR/AP documents, bank balances and per-warehouse stock quantities as explicit
   dated opening entries; reconcile stock movements to balances (`GET /inventory/stock/reconciliation`
   reports `RECONCILED` or `DRIFT_DETECTED`; repair function exists but operator workflow is unverified).
   Blockers: inventory valuation/account mapping is an open business decision (Phase 2 item 4) and no
   tax/FX engine exists, so an opening stock *value* cannot be posted to the GL yet. `[repo]`
   ERP-IMPLEMENTATION-ROADMAP.md Phase 2/4; `[pattern]` convincing opening-balance discipline.
5. **Least-privilege roles** — define a role matrix per function (cashier/POS, storekeeper, procurement
   buyer, receiving clerk, AP clerk, approver, accountant, read-only auditor) mapped to existing
   permission prefixes (`procurement.*`, `inventory.*`, `sales.*`, `fulfillment.shipments.*`, `pos.*`,
   `accounting.*`, `finance.*`, `treasury.*`, `crm.*`, `people.*`, `manufacturing.*`,
   `integrations.outbox.*`). Enforce segregation of duties the code already expects (e.g. supplier
   advance approval requires a different user; PO approvals; AP hold rules) and separate DB roles
   (migration-owner vs runtime vs outbox-worker, all non-owner `NOBYPASSRLS`). Gap: no identity-admin
   routes exist beyond `/api/v1/me`, so user/role provisioning is operator SQL/bootstrap today. `[repo]`
   module-ownership.md; PROJECT.md §8–9; migration grants.
6. **Backup / restore / rollback preparation** — rehearse restore on a disposable database
   (`scripts/qualification/postgres-recovery-smoke.sh` exists but needs PostgreSQL and is not yet
   rehearsed in Phase 6); record rollback point before any staging/prod change; promote immutable
   images and never migrate production automatically from CI; forward-only migrations with tested
   downgrade or documented forward-recovery. `[repo]` CONSTITUTION.md delivery rules;
   production_runbook.md; ERP-IMPLEMENTATION-ROADMAP.md Phase 6.
7. **Training and adoption** — role-based SOP cards derived from the user guide; a super-user per
   branch; explicit habits already in USER-GUIDE.md ("confirm environment/tenant", "do not retry a
   consequential action after a timeout — check first", "a draft is not posted; posted is not
   reconciled"); short parallel run on one branch before widening. Current browser preview keeps OIDC
   tokens in memory and requires re-sign-in on reload — a real adoption blocker until a production
   login/session lifecycle ships. `[repo]` USER-GUIDE.md; README.md; `[pattern]` High confidence.
8. **Go-live and first close** — verify `/health/ready`, authenticated `/api/v1/me`, one representative
   business flow and worker poll logs (runbook checklist); then run first-period close: trial balance,
   bank reconciliation, stock reconciliation, outbox backlog/dead-letter check (metrics logged by the
   worker; operator requeue script), audit review. `[repo]` production_runbook.md; outbox-worker.md;
   `[pattern]` period-close discipline.

## 4. Outage, rollback and recovery lessons to internalize

- Keep a rollback point and an immutable artifact path; do not rebuild in production. `[repo]`
  CONSTITUTION.md; production_runbook.md.
- Never hold a DB transaction across network calls; outbox is at-least-once with signed webhooks,
  receiver dedupe required, dead-letter requeue is operator-only and audited. `[repo]` PROJECT.md §4;
  ADR-015. `[pattern]` Recovery is a runbook + script, not improvisation.
- Restore rehearsals fail most often on credentials, role grants and post-restore verification, not on
  the dump itself; ARIMA's separate roles/grants make a post-restore
  `verify-runtime-security.sql` / `rls-audit.sql` check mandatory. `[inference]` from
  production_runbook.md step 3; `[pattern]` Medium-High.
- Have a "stop and escalate" path for ambiguous states (unknown if request completed → check before
  retry; idempotency keys make retries safe only when reused correctly). `[repo]` USER-GUIDE.md.

## 5. What ARIMA can adopt now vs later

| Playbook element | Now (pre-v0.2.0 / pre-cutover) | Later (post-v0.2.0 / post-cutover gates) |
|---|---|---|
| Rollout checklist + role matrix + data templates | Yes — documentation and test-tenant dry runs; no production claims | Partner-deliverable kit with training material |
| Thin first wave (inventory+procurement+sales+finance, cash-only POS) | Yes — aligns with what is implemented/qualified | Add costing, tax, picking, non-cash POS settlement after ADRs |
| Opening balances | Prepare checklist; GL/AR/AP/stock-qty load on test tenant; **blocked** on valuation/account-mapping policy | Full opening stock value + tax/FX after policy decisions |
| Multi-branch/warehouse | Branch + warehouse master and transfers on test data; document global-RBAC caveat | Branch-scoped authorization, bins/picking |
| Least-privilege roles | Seed role matrix; operator-driven role assignment; least-privilege DB roles already enforced | Identity-admin routes, self-service tenant/role management |
| Backup/restore rehearsal | Execute recovery smoke in authorized CI/remote env; record evidence; keep rollback point | Scheduled backup, RPO/RTO evidence, drill cadence, monitoring |
| Training/adoption | SOP cards + USER-GUIDE habits; internal demo walkthrough | Production login/session, per-role onboarding, in-app guidance |
| Support/outage | Runbook checks + dead-letter operator script; no staging traffic | On-call thresholds/alerting, incident runbooks, support SLA |
| Case studies/metrics | None — do not publish any | Only owner-approved, real pilot outcomes with consent |

## 6. Failure modes → ARIMA-specific mitigations

| Failure mode `[pattern]` | ARIMA mitigation `[inference]` + `[repo]` |
|---|---|
| Dirty master data imported | Validate items/UOM/suppliers/customers before load; exact-decimal strings, no float |
| Opening balances double-posted | Freeze date, explicit opening entries, stock reconciliation endpoint check |
| Over-broad permissions | Permission-prefix role matrix; forced RLS + fail-closed authz as backstop |
| Retry after timeout duplicates | Idempotency keys + "check before retry" guidance; never self-attested settlement |
| Vendor lock-in / upgrade fear | OpenAPI contract, Alembic lineage, 4-container topology, self-hosted Compose |
| "Production-ready" overclaim | Keep honest-limits wording; skipped tests/coverage are not evidence |

## 7. Sources and limitations

- Repo facts: README.md, POSITIONING.md, PROJECT.md, CONSTITUTION.md, ROADMAP.md,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, `docs/software/user/USER-GUIDE.md`,
  `docs/software/architecture/module-ownership.md`, production_runbook.md, web/README.md.
- Public patterns: general vendor/partner implementation methodology (Odoo, ERPNext, NetSuite) and
  common community failure modes — synthesized from well-established public knowledge, **no specific
  study, figure, quote or URL cited because none was verified in this session** (web search not
  relied on). Treat exact vendor step names as Medium confidence.
- Not verified: real Myanmar SMB rollout behaviour, local accounting/tax constraints, partner
  economics, or any ARIMA pilot outcome. All adoption recommendations are proposals for owner review.
