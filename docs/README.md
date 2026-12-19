# Documentation index

Use this index by audience and task. Each document has one primary responsibility; implementation status and release acceptance remain centralized in the roadmap.

## Start here

- [Repository overview and quickstart](../README.md) — product orientation, architecture summary and local startup.
- [End-user preview guide](user/USER-GUIDE.md) — safe access, currently supported preview workflows, known limitations and support guidance.
- [Browser preview behavior](../web/README.md) — exact screen-level implementation details for developers and reviewers.

## End users and evaluators

- [ARIMA user guide](user/USER-GUIDE.md) — how to access and safely evaluate the current preview; what is and is not supported.
- [Browser preview guide](../web/README.md) — technical boundary reference when a user-visible behavior needs clarification.

The current preview is not a general production rollout. Follow the user guide's test-environment and data-handling restrictions.

## Developers and contributors

- [AGENTS.md](../AGENTS.md) — mandatory repository constraints, commands, architecture boundaries and Git/CI discipline.
- [Developer guide](development/DEVELOPER-GUIDE.md) — local environment and development workflow.
- [Local Rust runtime](development/local-runtime.md) — dual API instances, Nginx routing, PostgreSQL topology and local runtime safety.
- [Coding standards](development/CODING-STANDARDS.md) — code conventions and implementation standards.
- [Engineering playbook](development/ENGINEERING-PLAYBOOK.md) — review, testing, security, reliability and release practices.

## Architecture and decisions

- [Target architecture and cutover gates](architecture/ARIMA-TARGET-ARCHITECTURE.md)
- [Repository structure and file ownership](architecture/repository-structure.md)
- [ADR-008 — Rust backend migration](architecture/adr/ADR-008-rust-backend-migration.md)
- [ADR-009 — ERP domain modules](architecture/adr/ADR-009-erp-domain-modules.md)
- [ADR-010 — API contracts and integrations](architecture/adr/ADR-010-api-contracts-and-integrations.md)
- [ADR-011 — Kubernetes staging platform](architecture/adr/ADR-011-kubernetes-staging-platform.md)

## API and integration contracts

- [API contract](integration/API-CONTRACT.md)
- [ERP domain requirements](integration/ERP-DOMAIN-REQUIREMENTS.md)
- [Supabase tenant claim hook](integration/supabase-tenant-claim-hook.md)

## Operations and support

- [Engineering maintenance loops](operations/MAINTENANCE-LOOPS.md) — recurring repository, environment, CI, database, security, domain, delivery, documentation and release-maintenance checks.
- [Environment variables and secrets](operations/environment-variables.md)
- [Business modules](operations/business-modules.md)
- [Kubernetes staging deployment plan](operations/KUBERNETES-STAGING-PLAN.md)
- [Finance implementation handoff](operations/finance-implementation-handoff.md)
- [Supabase auth hook operations](operations/supabase-auth-hook.md)

## Product direction and delivery status

- [ERP implementation roadmap](operations/ERP-IMPLEMENTATION-ROADMAP.md) — the single source for current implementation state, priorities, blockers, dependencies, phase status and MVP release gates.

Do not copy volatile implementation status into this index, README or user guide. Update the roadmap when delivery evidence changes.

## Documentation ownership rules

- User guidance describes observable behavior and safe usage; it must not promise unimplemented or unqualified capabilities.
- Developer guidance owns setup, commands, code conventions and contribution workflow.
- Architecture decisions own accepted system boundaries and durable technical choices.
- Operations documents own environment, deployment, recovery and support procedures.
- The roadmap owns implementation status, sequencing, blockers and release acceptance.
- The root README is an orientation page, not a second copy of any detailed guide.

When documents conflict, follow accepted ADRs and repository instructions for architecture and engineering constraints, and the roadmap for delivery status. Correct the conflicting document rather than maintaining parallel versions.
