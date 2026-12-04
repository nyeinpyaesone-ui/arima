#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

: "${RUST_DATABASE_URL:?RUST_DATABASE_URL must point to the isolated PostgreSQL test database}"

command -v cargo >/dev/null 2>&1 || {
  echo "Rust toolchain (cargo) is required." >&2
  exit 1
}
command -v psql >/dev/null 2>&1 || {
  echo "PostgreSQL client (psql) is required." >&2
  exit 1
}
command -v pg_isready >/dev/null 2>&1 || {
  echo "PostgreSQL readiness utility (pg_isready) is required." >&2
  exit 1
}

echo "Waiting for the isolated PostgreSQL service..."
for attempt in $(seq 1 30); do
  if pg_isready --dbname "$RUST_DATABASE_URL" >/dev/null 2>&1; then
    break
  fi
  if [[ "$attempt" -eq 30 ]]; then
    echo "PostgreSQL did not become ready." >&2
    exit 1
  fi
  sleep 2
done

psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 --command 'SELECT 1' >/dev/null

echo "Verifying the application database role is non-superuser and cannot bypass RLS..."
runtime_role="$(psql "$RUST_DATABASE_URL" --set ON_ERROR_STOP=1 --no-psqlrc --tuples-only --no-align --field-separator='|' --command "SELECT current_user, rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")"
if [[ "$runtime_role" != "arima_runtime|f|f" ]]; then
  echo "Unsafe PostgreSQL runtime role: $runtime_role" >&2
  exit 1
fi

test -s rust-api/Cargo.lock || {
  echo "Committed rust-api/Cargo.lock is required for reproducible qualification." >&2
  exit 1
}
echo "Validating the committed dependency lock..."
cargo metadata --manifest-path rust-api/Cargo.toml --locked --no-deps --format-version 1 >/dev/null

echo "Checking Rust formatting..."
cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check

echo "Running Clippy with warnings denied..."
cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings

echo "Running Rust unit and PostgreSQL connectivity tests..."
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features

echo "Rust core qualification completed."
