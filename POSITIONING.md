# ARIMA — Positioning (phase 0)

One page. Fill it before any research/build. This is the phase-0 artifact and gate.

- **Problem** — the one problem this solves, in one sentence:
  > Operators of multi-branch, multi-warehouse businesses run procurement, stock, sales, POS and finance in disconnected spreadsheets and tools, so stock and ledger truth drift and audits are manual; ARIMA connects those workflows on one tenant-isolated, exact-decimal ERP core.
- **ICP (who it's for)** — specific buyer/user, not "everyone":
  > Small-to-mid-market distributors, retailers and light manufacturers operating multiple branches or warehouses (initial currency context MMK), plus the implementation and engineering teams who evaluate and operate the platform.
- **Category** — what shelf it sits on (how people already search for it):
  > Modular ERP / business operations platform (procurement, inventory, sales, POS, finance) for multi-tenant deployments.
- **Differentiators** — why this vs the obvious alternatives (2–4 bullets):
  - One Rust/Axum modular monolith with fourteen owned business modules and a four-container topology (Rust Core, PostgreSQL, outbox worker, frontend) — business boundaries without microservice overhead.
  - PostgreSQL authoritative with exact `NUMERIC` money/quantities, transaction-local tenant context, forced row-level security and same-transaction audit/idempotency.
  - OpenAPI-described `/api/v1` contract with qualification CI, bounded outbox delivery and explicit module ownership/table mapping.
  - A staged, independently testable module path (versioned domain events, owner-module interfaces) rather than a monolith with undocumented cross-module table writes.
- **Anti-goals** — what this deliberately will NOT do (scope fence):
  - No one microservice or container per ERP module, no second authoritative database and no mandatory message broker for correctness.
  - No React/Vite production SPA or frontend framework; the shipped browser client is a dependency-free static preview served by a separate nginx container.
  - No floating-point money math, no silent cross-tenant queries and no destructive edits of posted financial or stock records.
  - No unapproved payroll, fixed-asset, Myanmar-tax, costing or warehouse-picking features, and no claims that a mapped capability is production-qualified.
- **Honest limits** — where it's weak / what it doesn't claim:
  > The MVP target is v0.2.0. Several modules are partial (HR has no payroll/leave, CRM has no pipeline analytics/service, Manufacturing has no completion/costing, Warehouse has no picking/bins, Finance has no fixed assets or tax engine). Railway production still runs the Python compatibility runtime pending roadmap cutover gates; the browser preview is not a production sign-in/session product; staging is not approved for production traffic.
- **Success metric** — the single number that says "this worked":
  > A clean-head v0.2.0 release candidate passes the full exact-head qualification CI (Rust fmt/clippy/tests/release builds, PostgreSQL migrations/RLS/outbox, Python parity tests, OpenAPI coverage) and an approved staging smoke with the four-container topology, with zero forced-RLS or exact-decimal/audit invariant failures.

## ⛔ Owner sign-off (gate 0)
- [ ] Owner confirms problem, ICP, and category.
- [ ] Owner confirms differentiators and anti-goals.

Record the sign-off (with date) in `.ship/state.yml` before moving to phase 1.
