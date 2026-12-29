# Contributing to Arima

Thanks for your interest in improving Arima! This project is an operations
platform (modular monolith: Rust/Axum API, Python/FastAPI parity runtime,
vanilla JS web client, PostgreSQL as the authoritative store).

## Ground rules

The authoritative engineering policy lives in the repository — read these
before your first contribution:

- [`AGENTS.md`](AGENTS.md) — repository rules and source-of-truth order
- [`docs/agents/CODING-STANDARDS.md`](docs/agents/CODING-STANDARDS.md) — coding,
  database, API, security and test standards
- [`docs/agents/ENGINEERING-PLAYBOOK.md`](docs/agents/ENGINEERING-PLAYBOOK.md) —
  engineering execution and review policy

## Getting started

1. Use the Dev Container (or an equivalent environment with PostgreSQL 17).
2. From the repository root:

   ```bash
   bash scripts/arima-rust.sh up     # build + start the local stack
   bash scripts/arima-rust.sh check  # fmt, clippy -D warnings, cargo test (DB-backed)
   ```

3. Python checks (from the repository root):

   ```bash
   .venv/bin/ruff check app migrations tests
   .venv/bin/pytest
   ```

DB-backed Rust tests fail closed when the required database env is missing;
skipped tests are not integration coverage.

## Branches and pull requests

- Branch from `main`; keep changes focused and small.
- Open a pull request against `main`. Every PR must describe: changed behavior,
  migration impact, test commands/results, security/privacy impact, rollback
  path, and unimplemented scope.
- Use conventional commit subjects (`feat:`, `fix:`, `refactor:`, `test:`,
  `docs:`, `chore:`, `ci:`).
- Never force-push shared branches, never bypass the pre-commit secret scan,
  and never commit secrets, tokens, or local environment files.

## Database changes

- Alembic (`migrations/`) is the single schema lineage — do not add SQLx
  migrations.
- Every migration needs a single parent revision and a tested downgrade (or a
  documented irreversible rationale). Never edit a migration that has already
  been applied in a shared environment.

## Reporting issues

Use the issue templates. For security vulnerabilities, do **not** open a
public issue — see [SECURITY.md](SECURITY.md).

## Code of conduct

This project adopts the [Contributor Covenant](CODE_OF_CONDUCT.md); by
participating you agree to uphold it.