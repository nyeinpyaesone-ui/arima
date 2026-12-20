# Documentation index

Use this index to find the authoritative Markdown document for each audience and task. The repository contains several kinds of documentation; the owner of implementation status is always the ERP roadmap.

## Start here

- [Repository overview and quickstart](../README.md) — product scope, architecture summary and local startup.
- [Documentation ownership and structure](architecture/repository-structure.md) — file ownership, placement and relocation rules.
- [Current implementation roadmap](operations/ERP-IMPLEMENTATION-ROADMAP.md) — live status, blockers, sequencing and release gates.

## End users and evaluators

- [ARIMA user guide](user/USER-GUIDE.md) — safe access, supported preview workflows, limitations and support.
- [Browser preview guide](../web/README.md) — browser preview behavior and developer-facing implementation notes.

## Development and contribution

- [AGENTS.md](../AGENTS.md) — mandatory repository constraints, commands, architecture boundaries and Git/CI discipline.
- [Developer guide](development/DEVELOPER-GUIDE.md) — local setup, validation and contribution workflow.
- [Local Rust runtime](development/local-runtime.md) — Compose topology, dual API instances, Nginx routing and local runtime safety.
- [Coding standards](development/CODING-STANDARDS.md) — code conventions and implementation requirements.
- [Engineering playbook](development/ENGINEERING-PLAYBOOK.md) — engineering lifecycle, review, testing, security, QA, release and operations practices.

## Architecture and technical decisions

- [Target architecture](architecture/ARIMA-TARGET-ARCHITECTURE.md) — target design, constraints and cutover gates.
- [Rust runtime](architecture/ARIMA-RUST-RUNTIME.md) — current Rust runtime responsibilities and operating model.
- [Repository structure](architecture/repository-structure.md) — ownership map and safe relocation policy.
- [Module-pattern audit](architecture/module-pattern-audit.md) — module consistency and documented exceptions.
- [Transaction boundaries](architecture/transaction-boundaries.md) — transactional invariants and external side-effect boundaries.
- [RLS audit](architecture/rls-audit.md) — tenant isolation and database-role audit evidence.

### Architecture decision records

- [ADR-008 — Rust backend migration](architecture/adr/ADR-008-rust-backend-migration.md)
- [ADR-009 — ERP domain modules](architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010 — API contracts and integrations](architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [ADR-011 — Kubernetes staging platform](architecture/adr/ADR-011-kubernetes-staging-platform.md)
- [ADR-012 — Rust module layout](architecture/adr/ADR-012-rust-module-layout.md)
- [ADR-013 — Schema per domain](architecture/adr/ADR-013-schema-per-domain.md)
- [ADR-014 — Release, container and staging policy](architecture/adr/ADR-014-release-container-staging-policy.md)
- [ADR-015 — Inbound webhook receiver scope](architecture/adr/ADR-015-inbound-webhook-receiver-scope.md)

## API, domain and integration contracts

- [API contract](integration/API-CONTRACT.md) — HTTP contract and compatibility expectations.
- [ERP domain requirements](integration/ERP-DOMAIN-REQUIREMENTS.md) — business-domain requirements.
- [Supabase tenant claim hook](integration/supabase-tenant-claim-hook.md) — tenant claim issuance contract.
- [Webhook receiver contract](integration/webhook-receiver-contract.md) — inbound delivery, verification and replay contract.
- [PHP client integration](../integrations/php-client/README.md) — PHP client package usage and integration notes.

## Operations and support

- [Engineering maintenance loops](operations/MAINTENANCE-LOOPS.md) — recurring repository, environment, CI, database, security, domain, delivery, documentation and release-maintenance checks.
- [Environment variables and secrets](operations/environment-variables.md) — configuration inventory and secret-handling rules.
- [Business modules](operations/business-modules.md) — operational module overview.
- [Kubernetes staging plan](operations/KUBERNETES-STAGING-PLAN.md) — staging topology and prerequisites.
- [Pre-deployment runbook](operations/pre-deployment-runbook.md) — preflight and deployment checks.
- [Secure deployment onboarding](operations/secure-deployment-onboarding.md) — secure environment onboarding.
- [GitHub Actions](operations/github-actions.md) — workflow operation and CI policy.
- [GitHub runners](operations/github-runners.md) — runner model and constraints.
- [Outbox worker operations](operations/outbox-worker.md) — delivery, retries and dead-letter operations.
- [Idempotency retention](operations/idempotency-retention.md) — retention and pruning policy.
- [Supabase auth hook operations](operations/supabase-auth-hook.md) — auth-hook setup and operation.
- [Finance implementation handoff](operations/finance-implementation-handoff.md) — finance implementation handoff context.
- [API agent integration](operations/api-agent-integration.md) — scoped API/agent integration guidance.

## Runbooks and security policy

- [Supabase RLS auto-enable runbook](runbooks/supabase-rls-auto-enable.md) — RLS automation operations.
- [GitHub security exceptions](../.github/security-exceptions.md) — documented security-scan exceptions and review policy.

## Historical planning snapshots

These files are retained for traceability only. They are not current execution plans or evidence; use the roadmap above.

- [Retired master implementation plan](operations/history/MASTER-IMPLEMENTATION-PLAN.md)
- [Retired remaining implementation plan](operations/history/REMAINING-IMPLEMENTATION-PLAN.md)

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
