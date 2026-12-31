# Documentation index

Use this index to find the authoritative Markdown document for each audience and task. The repository contains several kinds of documentation; the owner of implementation status is always the ERP roadmap.

## Documentation layers

- `docs/agents/` — the agent execution process: `AGENTS.md` (repo root) plus the developer guide, coding standards, engineering playbook and local runtime.
- `docs/software/` — the repository software implementation: architecture and ADRs, integration contracts, operations runbooks, user guide and reference examples.

## Start here

- [Repository overview and quickstart](../README.md) — product scope, architecture summary and local startup.
- [Documentation ownership and structure](software/architecture/repository-structure.md) — file ownership, placement and relocation rules.
- [Current implementation roadmap](software/operations/ERP-IMPLEMENTATION-ROADMAP.md) — live status, blockers, sequencing and release gates.

## End users and evaluators

- [ARIMA user guide](software/user/USER-GUIDE.md) — safe access, supported preview workflows, limitations and support.
- [Browser preview guide](../web/README.md) — browser preview behavior and developer-facing implementation notes.

## Development and contribution

- [AGENTS.md](../AGENTS.md) — index of architecture boundaries and pointers to the structured instruction docs.
- [Developer guide](agents/DEVELOPER-GUIDE.md) — local setup, validation and contribution workflow.
- [Local Rust runtime](agents/local-runtime.md) — Compose topology, dual API instances, Nginx routing and local runtime safety.
- [Coding standards](agents/CODING-STANDARDS.md) — code conventions and implementation requirements.
- [Engineering playbook](agents/ENGINEERING-PLAYBOOK.md) — engineering lifecycle, review, testing, security, QA, release and operations practices.

## Architecture and technical decisions

- [Target architecture](software/architecture/ARIMA-TARGET-ARCHITECTURE.md) — target design, constraints and cutover gates.
- [Business logic architecture](software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md) — layered architecture, fourteen business modules and four-container arrangement mapped onto current source.
- [Module and ownership map](software/architecture/module-ownership.md) — per-module files, tables, permissions, events, tests and gaps.
- [Rust runtime](software/architecture/ARIMA-RUST-RUNTIME.md) — current Rust runtime responsibilities and operating model.
- [Repository structure](software/architecture/repository-structure.md) — ownership map and safe relocation policy.
- [Module-pattern audit](software/architecture/module-pattern-audit.md) — module consistency and documented exceptions.
- [Transaction boundaries](software/architecture/transaction-boundaries.md) — transactional invariants and external side-effect boundaries.
- [RLS audit](software/architecture/rls-audit.md) — tenant isolation and database-role audit evidence.
- [Tech stack mapping](software/architecture/stack-mapping.md) — how each requested tech-stack element maps onto the current repository.

### Architecture decision records

- [ADR-008 — Rust backend migration](software/architecture/adr/ADR-008-rust-backend-migration.md)
- [ADR-009 — ERP domain modules](software/architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010 — API contracts and integrations](software/architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [ADR-011 — Kubernetes staging platform](software/architecture/adr/ADR-011-kubernetes-staging-platform.md)
- [ADR-012 — Rust module layout](software/architecture/adr/ADR-012-rust-module-layout.md)
- [ADR-013 — Schema per domain](software/architecture/adr/ADR-013-schema-per-domain.md)
- [ADR-014 — Release, container and staging policy](software/architecture/adr/ADR-014-release-container-staging-policy.md)
- [ADR-015 — Inbound webhook receiver scope](software/architecture/adr/ADR-015-inbound-webhook-receiver-scope.md)
- [ADR-016 — Feature flag / kill switch deferral](software/architecture/adr/ADR-016-feature-flag-kill-switch-deferral.md)
- [ADR-017 — Separate frontend container](software/architecture/adr/ADR-017-separate-frontend-container.md)
- [ADR-018 — Fourteen-module layered architecture and four-container topology](software/architecture/adr/ADR-018-fourteen-module-layered-architecture.md)

## API, domain and integration contracts

- [API contract](software/integration/API-CONTRACT.md) — HTTP contract and compatibility expectations.
- [ERP domain requirements](software/integration/ERP-DOMAIN-REQUIREMENTS.md) — business-domain requirements.
- [Webhook receiver contract](software/integration/webhook-receiver-contract.md) — inbound delivery, verification and replay contract.
- [PHP client integration](../integrations/php-client/README.md) — PHP client package usage and integration notes.

## Operations and support

- [Engineering maintenance loops](software/operations/MAINTENANCE-LOOPS.md) — recurring repository, environment, CI, database, security, domain, delivery, documentation and release-maintenance checks.
- [Environment variables and secrets](software/operations/environment-variables.md) — configuration inventory and secret-handling rules.
- [Redis cache and streams policy](software/operations/redis-best-practices.md) — optional non-authoritative Redis key, TTL, eviction, ACL, resilience and qualification rules.
- [Business modules](software/operations/business-modules.md) — operational module overview.
- [Kubernetes staging plan](software/operations/KUBERNETES-STAGING-PLAN.md) — staging topology and prerequisites.
- [Pre-deployment runbook](software/operations/pre-deployment-runbook.md) — preflight and deployment checks.
- [Secure deployment onboarding](software/operations/secure-deployment-onboarding.md) — secure environment onboarding.
- [GitHub Actions](software/operations/github-actions.md) — workflow operation and CI policy.
- [GitHub runners](software/operations/github-runners.md) — runner model and constraints.
- [Outbox worker operations](software/operations/outbox-worker.md) — delivery, retries and dead-letter operations.
- [Idempotency retention](software/operations/idempotency-retention.md) — retention and pruning policy.
- [Finance implementation handoff](software/operations/finance-implementation-handoff.md) — finance implementation handoff context.
- [API agent integration](software/operations/api-agent-integration.md) — scoped API/agent integration guidance.

## Runbooks and security policy

- [GitHub security exceptions](../.github/security-exceptions.md) — documented security-scan exceptions and review policy.

## Historical planning snapshots

These files are retained for traceability only. They are not current execution plans or evidence; use the roadmap above.

- [Retired master implementation plan](software/operations/history/MASTER-IMPLEMENTATION-PLAN.md)
- [Retired remaining implementation plan](software/operations/history/REMAINING-IMPLEMENTATION-PLAN.md)

## Documentation ownership rules

- User guidance describes observable behavior and safe usage; it must not promise unimplemented or unqualified capabilities.
- Developer guidance owns setup, commands, code conventions and contribution workflow.
- Architecture documents and accepted ADRs own durable technical boundaries and decisions.
- Integration documents own API, domain and provider contracts.
- Operations and runbooks own environment, deployment, recovery and support procedures.
- The ERP implementation roadmap owns current implementation status, sequencing, blockers and release acceptance.
- Historical snapshots are preserved for context only and must never be used as current status evidence.
- The root README is an orientation page, not a duplicate of detailed guides.

When documents conflict, follow accepted ADRs and repository instructions for architecture and engineering constraints, and the roadmap for delivery status. Update the document that owns the subject; do not create parallel sources of truth.
