# ADR-018: Fourteen-module layered architecture and four-container topology

- Status: Accepted for the target architecture (staged delivery); supersedes ADR-012's flat-layout direction for the target and amends ADR-014's container contract
- Date: 2026-12-31
- Related: ADR-009, ADR-012, ADR-013, ADR-014, ADR-017, `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md`, `docs/software/architecture/module-ownership.md`, `docs/superpowers/specs/2026-12-30-business-logic-architecture-design.md`

## Context

The owner-approved target (Approach B, 2026-12-30) is a layered modular monolith with explicit
ownership boundaries, fourteen business modules and a four-container deployment topology:
Rust Core (modules + API + application + domain + database access), PostgreSQL, outbox worker
and a separate frontend container.

The current repository already separates the Rust API image, the outbox worker image, the
PostgreSQL service and the static frontend image (ADR-017), but the Rust source remains a flat
single crate (ADR-012), modules still read and write other modules' tables directly inside one
transaction, and outbox events are unversioned strings emitted through duplicated helpers.
ADR-012 deferred a workspace split for v0.1.0 (re-review no later than 2027-06-30); it did not
reject module ownership.

## Decision

1. **Fourteen business modules are the authoritative ownership boundaries:**

   | Module | Primary responsibility |
   |---|---|
   | Identity | Authentication, authorization, roles, tenant identity |
   | Organization | Tenants, companies, branches |
   | Finance | General ledger, AR, AP, payments, treasury, budgets |
   | Sales | Quotations, orders, invoicing, fulfillment, returns |
   | Procurement | Suppliers, purchase orders, receiving, returns |
   | Inventory | Stock movements, costing, valuation, cycle counts |
   | Warehouse | Locations, transfers, picking |
   | POS | Checkout, receipts, cash reconciliation |
   | Manufacturing | BOM, production, material consumption |
   | HR | Employees, departments, attendance, payroll |
   | CRM | Customers, contacts, leads, opportunities, campaigns |
   | Reporting | Financial and operational reports |
   | Integrations | External providers, AI boundary, outbox contracts |
   | Audit | Immutable audit records and traceability |

   Each module owns its domain entities and rules, application use cases, API endpoints and
   validation, database access and table ownership, authorization policies, events and
   integration contracts, and automated tests. The verified mapping, current files, table
   ownership and gaps are in `docs/software/architecture/module-ownership.md`.

2. **Rust Core has four logical layers with inward dependencies:** API (routing, validation,
   request handling), Application (use cases, workflows, transactions, authorization), Domain
   (business rules, entities, policies, invariants) and Infrastructure (SQLx, PostgreSQL, OIDC,
   outbox). PostgreSQL is the persistence container. The layering is a responsibility boundary,
   not a mandate for a trait-per-repository abstraction; ADR-012's warning against ceremony and
   the no-transaction-across-network-call rule remain in force.

3. **Modules communicate through explicit interfaces and domain events.** A module must not
   write another module's tables directly. Cross-module operations call an owner-module
   application interface inside the caller's transaction when atomic consistency is required,
   or emit/consume versioned domain events through the transactional outbox when asynchronous
   propagation is acceptable. Cross-module database writes require explicit architecture review.
   Once the versioned `.v1` registry slice lands, new outbox emissions use it with alias-only
   compatibility for existing unversioned event strings (no dual emit); on the current baseline
   the legacy event strings remain and are tracked as a gap in `module-ownership.md`.

4. **Deployment stays four containers, never one container per module:**
   - **rust-core** — one Rust binary (`arima-api`) containing all modules, API, application,
     domain and database access;
   - **PostgreSQL** — authoritative persistent data, constraints and forced RLS;
   - **outbox-worker** — separate `outbox-worker` binary for leased delivery and retries;
   - **frontend** — separate static nginx container (ADR-017) serving `web/` and proxying
     same-origin API paths to the Rust Core origin.

   Adding another deployable or a microservice per module still requires a new accepted ADR.
   The architecture is a modular monolith with domain-driven boundaries, not microservices.

5. **Single migration lineage and schema ownership.** Alembic remains the single schema history
   in `migrations/versions/`; `module-ownership.md` maps every table to one owning module or the
   shared kernel. Each new migration states its owning module and updates that index. ADR-013's
   single `public` schema remains in force.

6. **Staged delivery (Approach B).** The workspace split and module extraction are staged plans,
   not a big-bang rewrite:
   1. versioned `.v1` domain event registry with alias-only compatibility (first slice);
   2. module-owned application-service interfaces where cross-module writes exist today;
   3. Cargo workspace split by bounded context once module interfaces and tests justify it;
   4. container topology and release/scan evidence for the frontend image alongside the Rust
      API and worker.

   Until the workspace split lands, the flat `rust-api/src/` layout remains the current
   implementation under ADR-012; new files must be registered to one of the fourteen modules in
   `module-ownership.md`.

7. **ADR-014 container contract extension.** The frontend image follows the same release rules:
   digest-pinned base image, immutable version tags (no `:latest`), runtime security smoke and
   HIGH/CRITICAL vulnerability scanning alongside the API and worker images. The frontend
   remains a static preview container, not a production SPA.

## Consequences

- Business logic boundaries are documented per module and table; reviews can reject a change
  that writes across module ownership or emits an unversioned event.
- Existing handlers that call shared `domain.rs` helpers or touch other modules' tables are
  known gaps tracked in `module-ownership.md`, not endorsed patterns for new work.
- The frontend container is part of the four-container topology without changing the rule that
  business rules live in the Rust Core.
- The Cargo workspace split remains a planned refactor requiring remote-qualified fmt, clippy,
  tests and unchanged route/contract coverage; it is not implicitly approved by this ADR.
- Missing ERP capabilities (payroll, costing, picking, CRM analytics, fixed assets, tax) remain
  product roadmap work, not permission to add new modules outside the fourteen.

## Alternatives considered

- **Microservice per module:** rejected — distributed transactions, deployment and operational
  overhead without demonstrated scale need (ADR-009).
- **Documentation-only mapping:** rejected — does not change ownership or event contracts.
- **Big-bang workspace rewrite before event contracts:** rejected — high risk while v0.1.0
  qualification, recovery and cutover gates remain open; staged Approach B was chosen instead.
