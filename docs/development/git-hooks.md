# Local Git hooks

ARIMA provides optional, version-controlled local hooks. They are developer safeguards, not substitutes for GitHub Actions or review.

## Install

Run from the repository root:

```bash
bash scripts/install-git-hooks.sh
```

The installer places small executable wrappers in Git's actual hooks directory (including worktree-aware paths). The wrappers invoke the tracked scripts in `.githooks/`.

## Checks

- `pre-commit`: runs `git diff --cached --check` for every commit; runs `bash -n` for staged shell scripts; runs the pinned repository Rust formatter when Rust source files are staged.
- `commit-msg`: checks the first line against the repository's Conventional Commit subject format (type, optional scope, and a concise subject). Merge and Git-generated revert subjects are preserved.

The hooks intentionally do not run PostgreSQL, Alembic, Docker Compose, PHPUnit, the full Cargo test suite or network operations. Those checks are slower, environment-dependent and remain CI/qualification responsibilities.

## Remove

```bash
bash scripts/install-git-hooks.sh uninstall
```

Uninstall removes only wrappers carrying the ARIMA managed-hook marker. Existing custom hooks are never overwritten or removed. Hooks are local to each clone and are not automatically activated by checkout.

## Bypass policy

Do not use `--no-verify` to bypass a failing hook as a routine workflow. If an exceptional bypass is necessary, record the reason and run the equivalent validation before review. GitHub Actions remains authoritative and must qualify the exact commit.
