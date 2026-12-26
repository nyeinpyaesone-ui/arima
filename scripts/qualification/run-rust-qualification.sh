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

if [[ "${ARIMA_REQUIRE_OUTBOX_TEST:-0}" == "1" ]]; then
  : "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required when ARIMA_REQUIRE_OUTBOX_TEST=1}"
  : "${ARIMA_OUTBOX_DATABASE_URL:?ARIMA_OUTBOX_DATABASE_URL is required when ARIMA_REQUIRE_OUTBOX_TEST=1}"
fi

if [[ "${ARIMA_REQUIRE_REDIS_TEST:-0}" == "1" ]]; then
  : "${ARIMA_REDIS_TEST_URL:?ARIMA_REDIS_TEST_URL is required when ARIMA_REQUIRE_REDIS_TEST=1}"
fi

echo "Running Rust unit and PostgreSQL connectivity tests..."
test_log="$(mktemp)"
trap 'rm -f "$test_log"' EXIT
cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features 2>&1 \
  | tee "$test_log"

if [[ "${ARIMA_REQUIRE_OUTBOX_TEST:-0}" == "1" ]]; then
  if grep -F "skipping PostgreSQL outbox integration test" "$test_log" >/dev/null; then
    echo "Required PostgreSQL outbox integration test skipped." >&2
    exit 1
  fi
  if ! grep -F "test outbox_worker_enforces_claim_fencing_retry_and_dead_letter ... ok" \
    "$test_log" >/dev/null; then
    echo "Required PostgreSQL outbox integration test did not run and pass." >&2
    exit 1
  fi
fi

if [[ "${ARIMA_REQUIRE_REDIS_TEST:-0}" == "1" ]]; then
  if grep -F "skipping Redis rate-limit integration test" "$test_log" >/dev/null; then
    echo "Required Redis rate-limit integration test skipped." >&2
    exit 1
  fi
  if ! grep -F "test rate_limit::tests::redis_rate_limit_backend_qualification ... ok" \
    "$test_log" >/dev/null; then
    echo "Required Redis rate-limit integration test did not run and pass." >&2
    exit 1
  fi
fi

echo "Rust core qualification completed."
