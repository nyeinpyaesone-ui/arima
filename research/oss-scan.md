# OSS reuse scan — ARIMA

- **Date:** 2026-12-31
- **Pipeline phase:** 1 (research), worktree `arima-arch-alignment`
- **Purpose:** decide, per ARIMA capability, whether to **adopt a library**, **fork/adapt** an existing
  project, or **build** — and name anything the owner would be reinventing.
- **Scope/method:** (a) repo evidence from `POSITIONING.md`, `PROJECT.md`, `CONSTITUTION.md`,
  `docs/software/architecture/adr/ADR-018-fourteen-module-layered-architecture.md`,
  `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`, `rust-api/Cargo.toml`, `web/`,
  `research/01-market-competitors.md`; (b) live metadata from the GitHub REST API and the crates.io
  API fetched 2026-12-31 for named repos/crates only (stars, license field, last-push date, downloads).
  **Not done:** no dependency-tree audit, no benchmark, no code-reading of OSS ERPs, no CVE/license-scan
  tooling run.
- **Confidence legend:** `High` = verified live in this scan (API number or repo file); `Med` = public
  fact/architecture claim that may have drifted; `Low` = judgement/directional.
- **Scale caveat:** all star counts below are **self-reported GitHub metrics** and a currency snapshot,
  not quality evidence. License shown as `NOASSERTION` means GitHub could not classify the LICENSE file
  — treat as "needs manual license read before reuse".
- **Repo-side gap relevant to licensing:** ARIMA has **no LICENSE file** as of 2026-12-31
  (`research/05-distribution-channels.md`, verified: no `LICENSE*` in worktree root). Any GPL/AGPL
  adoption or fork decision interacts with the still-pending license choice.

## Verdict table

| Capability (repo evidence) | build / adopt / fork | What to use | Why |
|---|---|---|---|
| HTTP API server, routing, JSON, async runtime | **adopt** (already) | `axum` 0.8, `tokio` 1 (in `rust-api/Cargo.toml`) | Already the chosen base; both MIT, largest Rust HTTP ecosystem. |
| Postgres access + transactions (`sqlx` 0.9, no `query!`) | **adopt** (already) | `sqlx` (Apache-2.0) | Keep; do **not** add an ORM (sea-orm/diesel) on top — would duplicate the migration/transaction design owned by Alembic + ADR-012. |
| OIDC/JWT verification + JWKS | **adopt** (already) | `jsonwebtoken` 12 (`rust_crypto`), `reqwest` 0.12 + `rustls`, `sha2` | Generic crypto/JWT is solved; only the JWKS-refresh cooldown policy is ARIMA-specific (build that small part — the Python parity bug in `audits/verified.md` must not be copied). |
| Exact money/quantity arithmetic | **adopt** (whenever Rust does arithmetic); DB `NUMERIC` stays the source of truth | `rust_decimal` 1.43 (MIT, 206.9M downloads) or `bigdecimal` | Today ARIMA passes validated `String` → `::numeric` and does **no** in-Rust money math. That is fine to keep; the moment tax/FX/apportionment math lands, adopt a decimal crate instead of writing string math. |
| RBAC permission codes + tenant context + forced RLS | **build** (keep) | Postgres `set_config(..., true)` + forced RLS + in-transaction `domain::authorize` | No library solves "permission checked inside the same transaction as the mutation, tenant-scoped by RLS". Casbin-style policy engines externalize the check and would weaken the invariant; OSS ERPs (below) do not model RLS at all. |
| Idempotency-Key claim/replay inside the transaction | **build** (keep) | existing `idempotency_keys` + `domain::claim_idempotency_or_replay` | The crates that exist (`idempotent` 4.0.0 ~6.2k dl, `idempotency-kit` 1.0.1 ~5.6k dl — Low maturity) are store-level and would split the claim out of the business transaction. |
| Transactional outbox + leased worker + dead-letter + HS-JWT signing | **build** (keep existing; do not swap) | existing `integration_outbox` + `rust-api/src/bin/outbox-worker.rs` + `SECURITY DEFINER` claim/ack/fail | Working design is already qualified as source (roadmap phase 5). Rust outbox crates are too new (`axa-transactional-outbox` created 2026-11-09, repo 4 stars) or abandoned-looking (`r-harvest`, last release 2021). Adopting one would replace a proven invariant with a maintenance risk. |
| Versioned `.v1` domain-event registry w/ alias-only compatibility | **build** | — (white space, see below) | No crate/product models "versioned event names + legacy alias table + no dual emit" over a Postgres outbox. First-stage slice already designed; nothing to adopt. |
| 14-module boundaries + Cargo workspace split | **build** (conventions only) | plain Cargo workspace by bounded context (ADR-018 step 3) | There is no off-the-shelf "modular monolith boundary enforcement" to fork; the useful part is convention + review + per-crate tests. Do **not** pull in a framework (e.g. Axum service kits) to get this. |
| OpenAPI 3.1 contract + schema coverage | **adopt** (incremental) | `utoipa` 6.0.0 (81.9M dl) or a schema validator for the existing `api/openapi.yaml` | `scripts/qualification/check-openapi-coverage.sh` matches method+path only and validates no schemas (repo-documented gap). Hand-writing 187 operations' schemas is the largest remaining contract reinvention; adopt codegen/validation incrementally for **new/changed** modules, keep the yaml as the published contract. |
| Request/field validation | **adopt** optionally / **keep** domain predicates | `validator` + `axum-valid` (0.25, ~647k dl) for generic bounds; `validation.rs` for decimal/currency predicates | Generic string-length/format checks are commodity; exact-decimal and currency rules are ARIMA-specific and should stay hand-built. |
| ERP domain: GL, AP/AR, treasury, budgets, procurement, inventory, sales/fulfillment, POS, manufacturing, CRM, HR | **build** | — (see "avoid/fork" below) | Every candidate ERP is the wrong language, wrong tenancy model, wrong license, or all three; forking would cost more than the current incremental build and would import architectural conflicts (no forced RLS, float-ish money paths, app-level tenancy). |
| Audit immutability + append-only triggers + structured logs | **build** (keep) | Postgres triggers + `audit_events`; `tracing`/`tracing-subscriber` already adopted | No library needed; the DB constraint is the enforcement point. |
| Frontend (dependency-free static `web/` + nginx container) | **build** (keep) | vanilla HTML/CSS/JS + nginx per ADR-017 | Constitution anti-goal forbids a production SPA framework; nothing to adopt. |
| Reports (aging, trial balance, statements) | **build** | SQL over ledger tables | No reusable Rust OSS ERP report library exists. |

**Bottom line:** **adopt the generic Rust primitives (most of which ARIMA already uses), build the
domain and the tenancy/decimal/outbox/event-boundary invariants, fork nothing.** No OSS ERP is a
credible fork target for ARIMA.

## Candidates (pros/cons + URL + maturity/license)

### Open-source ERP platforms (reference / fork candidates)

| Project | What it solves | Stack / license (as seen) | Pros for ARIMA | Cons / mismatch | Verdict |
|---|---|---|---|---|---|
| **Odoo** — https://github.com/odoo/odoo | Full modular ERP suite (Sales, Purchase, Inventory, POS, Accounting, Manufacturing, HR, CRM) | Python + PostgreSQL; repo license field `NOASSERTION`, **56,794** stars, pushed 2026-12-31, `High`; Community LGPL-3/Enterprise proprietary (`Med`) | Same DB (PostgreSQL) and a proven module map close to ARIMA's 14 modules; strongest "why not Odoo?" objection | Python ORM + XML/OWL UI; single-tenant per database, no forced RLS/per-tenant row isolation (`Med`); Enterprise features gated; forking would inherit its ORM/upgrade model, not ARIMA's | **learn from (module boundaries/UI patterns); do not fork** |
| **ERPNext / Frappe** — https://github.com/frappe/erpnext (framework: https://github.com/frappe/frappe) | Full ERP on the Frappe framework (doctype metadata, workflows, reports) | Python; ERPNext **42,694** stars, **GPL-3.0**, pushed 2026-12-31; Frappe **11,333** stars, **MIT**; CI badge `server-tests-mariadb` (i.e. MariaDB primary, `High`) | Richest open ERP domain model to read (accounting, stock, POS, manufacturing); Frappe framework itself is MIT | **GPL-3.0** blocks proprietary reuse and would force ARIMA's undecided license; MariaDB-first, not Postgres; app-level multi-tenancy, no RLS; Python runtime ARIMA is trying to leave | **learn from (domain model); avoid forking** |
| **Dolibarr** — https://github.com/Dolibarr/dolibarr | SMB ERP/CRM (invoicing, stock, POS, HR) | PHP; **8,026** stars, **GPL-3.0**, pushed 2026-12-31, `High` | Simple, comprehension-friendly module set | PHP + MySQL-centred, GPL-3.0, no tenancy/RLS model, no API-first contract; nothing transferable to a Rust core | **avoid (read-only reference)** |
| **Tryton** — canonical: `tryton/trytond`; GitHub mirror https://github.com/tryton/trytond | Modular accounting/ERP with strong double-entry finance kernel | Python + PostgreSQL; GitHub mirror **164** stars, **GPL-3.0**, **archived, last push 2022-12-09** (`High`; canonical development lives off-GitHub — `Med`) | PostgreSQL-native, clean accounting module design worth reading | GPL-3.0; GitHub mirror looks abandoned (do **not** judge by it alone); Python | **learn from (accounting model); do not fork** |
| **Apache OFBiz** — https://github.com/apache/ofbiz-framework | Java enterprise framework + ERP apps (entity engine, order/shipment/accounting) | Java; **1,194** stars, **Apache-2.0**, pushed 2026-12-31, `High` | Only permissive (Apache-2.0) full ERP here — license would allow reuse | Java + its own entity/widget framework; huge surface; porting semantics to Rust/Axum/Postgres would be a rewrite, not a fork | **learn from; not a practical fork** |
| **OpenBoxes** — https://github.com/openboxes/openboxes | Warehouse/inventory & supply-chain management (lots, expiry, stock movements, requisitions) | Java/Groovy (Grails); **954** stars, **EPL-1.0**, pushed 2026-12-23, `High` | Strong reference for stock/lot/expiry/picking workflows ARIMA lacks (roadmap: no lot/serial/expiry, no picking) | Java stack, EPL-1.0 weak copyleft (needs legal read), not an ERP finance core, no multi-tenant RLS | **learn from (inventory/WMS domain)** |
| **Open Source Point of Sale** — https://github.com/opensourcepos/opensourcepos | Retail POS (sales, tenders, receipts, reporting) | PHP; **4,581** stars, license field `NOASSERTION`, pushed 2026-12-31, `High` | Reference for POS session/tender/cash-flow UX and data model | PHP; license must be read before any reuse; single-company model, no RLS/audit/outbox | **learn from POS flows only** |
| **Akaunting** — https://github.com/akaunting/akaunting | SMB accounting/invoicing | PHP/Laravel; **10,421** stars, license `NOASSERTION`, pushed 2026-12-31, `High` | Reference for AP/AR UX and chart-of-accounts defaults | PHP; license unclear (`NOASSERTION`); no multi-tenant RLS, no inventory depth | **avoid for reuse; reference only** |

**Rust ERP landscape (white-space check, `Low`–`Med`):** a GitHub search for `erp language:Rust`
returned **371** repos whose top hits are dominated by low-signal/look-alike repos (e.g. a "cloudbranch12/oracle-netsuite"
listing with hundreds of stars and same-day pushes — do **not** trust it as prior art) and a handful of
tiny real attempts (`orbiteus/orbiteus` ~59, `Ahmadnoorkhan1/forgeerp` ~55, `IndoERP/ERPForALL` ~48 stars).
**No mature (multi-thousand-star, maintained) open-source ERP in Rust was found.** Confidence `Med`
(search API noise, no code review).

### Rust crates / patterns (adopt candidates)

| Crate | What it solves | Maturity / license (live snapshot) | Pros for ARIMA | Cons | Verdict |
|---|---|---|---|---|---|
| `axum` 0.8 | HTTP routing/state | https://github.com/tokio-rs/axum — **28,396** stars, MIT, pushed 2026-12-30 | Already core; largest ecosystem; tower/tower-http middleware available | — | **adopt (already)** |
| `sqlx` 0.9 | Async Postgres client, transactions, pooling | https://github.com/launchbadge/sqlx — **17,915** stars, Apache-2.0, pushed 2026-12-29 | Already core; runtime queries (no `query!`), fits bin-only crate | Keep no-ORM decision; don't layer sea-orm/diesel | **adopt (already)** |
| `jsonwebtoken` 12 (`rust_crypto`) | JWT decode/verify | https://github.com/Keats/jsonwebtoken — **2,116** stars, MIT, pushed 2026-12-05 | Already core; single crypto backend per coding standard | JWKS refresh/cooldown policy remains custom | **adopt (already)** |
| `utoipa` 6.0.0 | OpenAPI generation from Rust types | crates.io: **81.9M** downloads, updated 2026-09-22 | Directly closes the repo-documented gap "coverage script matches method+path only, not schemas" | Retrofitting 187 operations is large; adopt per-module, not big-bang | **adopt incrementally (new modules first)** |
| `rust_decimal` 1.43.0 / `bigdecimal` 0.4.11 | Exact decimal arithmetic in Rust | crates.io: **206.9M** / **173.0M** downloads; MIT / MIT-Apache; 2026-09/2026-09 | Ready when tax/FX/apportionment math arrives; avoids hand-rolled string math | Postgres `NUMERIC(20,4)` stays authoritative; needs a conversion policy at the boundary | **adopt only when in-Rust arithmetic is added** |
| `validator` / `axum-valid` 0.25 | Generic field validation | crates.io `axum-valid`: ~647k downloads, 2026-06-30 | Cheap for length/range checks | Duplicates `validation.rs`; keep decimal/currency rules hand-written | **optional; low priority** |
| `axa-transactional-outbox` 0.6.1 (+ `axa` kit https://github.com/publicprojects-io/axa) | Transactional outbox + relay on Postgres for Axum services | crates.io: 6,281 downloads, **created 2026-11-09**; repo **4** stars, license field `NOASSERTION` (crate declares a multi-permissive option list) | Closest existing crate to ARIMA's outbox shape | Very new, tiny adoption, would not match leased-claim/`SECURITY DEFINER`/HS-JWT/dead-letter design already shipped | **learn from; do not adopt** |
| `hexeract-outbox` 0.7.0, `r-harvest` 0.2.4, `outbox-publisher` 0.2.0, `outbox-postgres` 0.3.0 | Other Rust outbox crates | 1.8k / 7.9k (last release **2021-12-02**, abandoned-looking) / 11 / 278 downloads | — | Immature or stale; none models tenant-scoped RLS + leased claim | **avoid** |
| `idempotent` 4.0.0 / `idempotency-kit` 1.0.1 | Idempotency-key helpers | ~6.2k / ~5.7k downloads | — | Store-level, not transaction-coupled with the business mutation | **avoid (keep existing DB claim)** |

## White space (build here — nothing good exists)

1. **A Rust, Axum, PostgreSQL-authoritative multi-tenant ERP core with forced RLS, exact `NUMERIC`,
   and same-transaction audit/idempotency/outbox.** No OSS ERP (all Python/PHP/Java) and no mature Rust
   ERP exists (white-space check above). This is the defensible build.
2. **Versioned domain-event registry with alias-only legacy compatibility over a Postgres outbox**
   (ADR-018 step 1). Nothing off the shelf models this; the current repo has 13 unversioned event
   strings from 4 producer modules and duplicated `enqueue_outbox` helpers.
3. **Cross-module write prohibition for a single-crate modular monolith** (who owns which table/file).
   No tool enforces "module A must not write module B's tables" without a workspace split; ARIMA's
   `module-ownership.md` mapping is itself prior art — build the enforcement (review + tests + eventual
   per-module crates).
4. **In-transaction authorization + tenant context primitives** (permission code checked inside the
   transaction under RLS). Policy engines (Casbin-style) and OSS ERPs do not do this — build.
5. **Myanmar/MMK-localized tax, e-invoicing and payroll** — flagged as absent in the roadmap and in the
   market scan; no candidate found in this scan (`Low`), and none was searched exhaustively.
6. **Inventory valuation/costing policy + picking/bin locations** (roadmap gaps): OpenBoxes and Odoo
   are references, but neither provides a drop-in Rust component — build.
7. **API-first ERP contract coverage**: a check that verifies request/response **schemas**, not just
   method+path strings. Partly fillable by adopting `utoipa`; the test harness itself is build.

## Reinvention risks (do NOT build; adopt instead)

| If someone proposes to build… | Stop — adopt this instead | Why |
|---|---|---|
| JWT/JWKS verification, OIDC token parsing | `jsonwebtoken` 12 + `reqwest` (already adopted) | Commodity crypto; only the JWKS refresh-cooldown policy is ARIMA-specific. |
| HTTP server, routing, JSON, async runtime, TLS | `axum` + `tokio` + `rustls` (already adopted) | Reinventing would be strictly worse. |
| Postgres client/pool/transactions | `sqlx` (already adopted) | Keep the no-ORM decision; don't rebuild query/transaction plumbing. |
| Decimal arithmetic / rounding in Rust | `rust_decimal` (or `bigdecimal`) | Writing string-based money math is the classic ERP bug source; the standard forbids float — use a decimal library, not ad-hoc string arithmetic. |
| OpenAPI schema generation/validation for new endpoints | `utoipa` (incremental) or a 3.1 schema validator | The repo already documents that coverage checks method+path only; hand-rolling schema validation duplicates `utoipa` at higher cost. |
| A generic job queue / message broker / `pgmq`-style queue for correctness | Keep the existing transactional outbox + `outbox-worker` binary | Constitution: no mandatory broker; Redis/queues are not truth. Existing leased-claim design already covers retries/dead-letter. |
| Idempotency-key framework | Keep `idempotency_keys` + `domain::claim_idempotency_or_replay` | Third-party crates split idempotency from the business transaction — an invariant regression. |
| Permission engine (Casbin/OPA-style) | Keep DB permission codes + in-transaction `domain::authorize` | An external policy engine would move the check outside the transaction and weaken fail-closed RLS tenancy. |
| A frontend framework/admin SPA | Keep dependency-free `web/` + nginx per ADR-017 | Explicit anti-goal; nothing to gain. |
| Forking Odoo/ERPNext/Tryton/Dolibarr/OFBiz to get ERP features | Build the ARIMA module instead; read those repos for domain modelling only | Wrong language, wrong tenancy model (no forced RLS), and GPL-3.0/EPL licensing that conflicts with ARIMA's undecided license. |

## Sources / evidence

- Repo files (read 2026-12-31, worktree `arima-arch-alignment`): `POSITIONING.md`, `PROJECT.md`,
  `CONSTITUTION.md`, `rust-api/Cargo.toml`, `web/` (listing), `research/01-market-competitors.md`,
  `research/05-distribution-channels.md` (no LICENSE file), `docs/software/architecture/adr/ADR-018-*.md`,
  `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`,
  `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`.
- Live API snapshots (GitHub REST `api.github.com/repos/*`, crates.io `/api/v1/crates*`, 2026-12-31):
  odoo/odoo, frappe/erpnext, frappe/frappe, Dolibarr/dolibarr, tryton/tryton, tryton/trytond,
  apache/ofbiz-framework, openboxes/openboxes, opensourcepos/opensourcepos, akaunting/akaunting,
  tokio-rs/axum, launchbadge/sqlx, Keats/jsonwebtoken, publicprojects-io/axa; crates utoipa,
  rust_decimal, bigdecimal, axa-transactional-outbox, hexeract-outbox, r-harvest, outbox-publisher,
  `idempotent`, `idempotency-kit`, `axum-valid`.
- Well-known public facts, not re-verified here (`Med`): Odoo Community LGPL-3 / Enterprise proprietary;
  Dolibarr and ERPNext stack descriptions; Tryton canonical development off-GitHub; OFBiz Java entity
  engine; OpenBoxes Grails/Java; Open Source POS PHP.
- Not verified / deliberately omitted: pgmq or other Postgres queues, Casbin/casbin-rs, `cargo-modules`,
  CRB/CVE status, and any pricing.

## Open questions

1. **License direction for ARIMA.** No LICENSE exists yet. If the eventual license is permissive
   (MIT/Apache-2.0), GPL-3.0 projects (ERPNext, Dolibarr, Tryton) are read-only references; if ARIMA
   itself goes copyleft, ERPNext becomes a *potential* fork reference — worth an owner decision before
   any deeper fork study.
2. **`utoipa` retrofit appetite.** Is contract-schema generation worth a per-module rollout, or should
   ARIMA stay with hand-authored `api/openapi.yaml` + an external schema validator? (Affects the largest
   remaining reinvention risk.)
3. **Decimal boundary policy.** Should new modules do in-Rust math via `rust_decimal` with explicit
   rounding, or continue the string-→`::numeric`-in-DB approach everywhere (no in-Rust arithmetic)?
4. **Whether to re-check the Rust ERP landscape with a code-level audit** — this scan only measured
   stars/recency; a deeper look at `orbiteus`/`forgeerp`-class repos was out of scope and low value.

