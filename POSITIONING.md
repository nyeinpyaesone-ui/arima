# arima — Positioning (phase 0)

One page. Fill it before any research/build. This is the phase-0 artifact and gate.

- **Problem** — the one problem this solves, in one sentence:
  > ERP operations platform unifying finance, procurement, inventory, and treasury with audit-grade tenant isolation and AI-tool boundaries.
- **ICP (who it's for)** — specific buyer/user, not "everyone":
  > Mid-market companies (50-500 employees) running complex multi-entity operations who need PostgreSQL-grade data integrity without SAP/Oracle cost.
- **Category** — what shelf it sits on (how people already search for it):
  > Open-source ERP / Operations platform / Financial management system
- **Differentiators** — why this vs the obvious alternatives (2–4 bullets):
  - Transaction-local tenant context via `SET LOCAL` — zero cross-tenant leakage with pooled connections
  - Outbox pattern with bounded dead-letter replay — at-least-once delivery, operator-controlled
  - AI tool boundary enforced at database layer (least-privilege role, column-limited grants, forced RLS)
  - NUMERIC end-to-end for money/quantities — no float in ledger or stock
- **Anti-goals** — what this deliberately will NOT do (scope fence):
  - No HR/payroll module (partner with specialized providers)
  - No built-in e-commerce storefront (integrate via API)
  - No multi-region active-active (single-region PostgreSQL with read replicas)
  - No low-code UI builder (vanilla HTML/CSS/JS embedded in Rust binary)
- **Honest limits** — where it's weak / what it doesn't claim:
  > Not a drop-in replacement for SAP S/4HANA or Oracle NetSuite. Requires Rust/Python ops capability. AI tools read-only (supplier search only). Staging-only k8s path; no production k8s in repo.
- **Success metric** — the single number that says "this worked":
  > Zero cross-tenant data incidents in 12 months of staged production use.

## ⛔ Owner sign-off (gate 0)
- [ ] Owner confirms problem, ICP, and category.
- [ ] Owner confirms differentiators and anti-goals.

Record the sign-off (with date) in `.ship/state.yml` before moving to phase 1.