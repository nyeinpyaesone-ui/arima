# Workflow examples (inert reference)

These YAML files are **not active GitHub Actions workflows**. GitHub only reads
files placed directly in `.github/workflows/`; these live under `docs/` so they
cannot run.

They are generic Rust CI/release templates for a root `workspace_app` crate.
`arima` instead builds from `rust-api/Cargo.toml` and already maintains its
qualified workflows in `.github/workflows/` (see `arima-core-qualification.yml`
and the repository's `AGENTS.md`). The examples also use floating action tags,
broad permissions, and interpolations inside `run:` blocks, which do not meet
this repository's workflow-hygiene rules.

Use them as reference only. Before promoting any of them into
`.github/workflows/`, adapt crate paths, pin third-party actions to full commit
SHAs, apply least-privilege permissions, hoist `${{ }}` expressions out of
`run:` into `env:`, and reconcile them with the existing qualification gates.

Owner: OpenCode/DevOps setup (unassigned). Review for removal if these templates
are still unused at the next CI cleanup; status last checked 2026-12-18.

See `../github-actions.md` for the workflow walkthrough and
`../github-runners.md` for self-hosted runner setup.
