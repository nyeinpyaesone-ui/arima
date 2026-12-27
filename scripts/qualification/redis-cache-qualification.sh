#!/usr/bin/env bash
set -Eeuo pipefail

# Qualify Redis only in its allowed ARIMA role: a bounded, disposable cache
# with TTLs, tenant-namespaced keys and ephemeral bounded Streams.
#
# Target selection:
#   REDIS_CONTAINER_ID=<id>  run redis-cli inside an existing container
#   otherwise                use local redis-cli with REDIS_HOST/REDIS_PORT
#
# Container runtime selection uses REDIS_CONTAINER_RUNTIME when set, otherwise
# docker when available, otherwise podman.
#
# By default the server must already be configured in cache mode. Set
# REDIS_CONFIGURE=1 only for service containers started with image defaults.

if [[ -n "${REDIS_CONTAINER_ID:-}" ]]; then
  if [[ -n "${REDIS_CONTAINER_RUNTIME:-}" ]]; then
    container_runtime="$REDIS_CONTAINER_RUNTIME"
  elif command -v docker >/dev/null 2>&1; then
    container_runtime=docker
  elif command -v podman >/dev/null 2>&1; then
    container_runtime=podman
  else
    echo "docker or podman is required to run redis-cli in REDIS_CONTAINER_ID." >&2
    exit 1
  fi
  command -v "$container_runtime" >/dev/null 2>&1 || {
    echo "Container runtime '$container_runtime' is not installed." >&2
    exit 1
  }
  redis=("$container_runtime" exec "$REDIS_CONTAINER_ID" redis-cli --raw)
else
  command -v redis-cli >/dev/null 2>&1 || {
    echo "redis-cli is required, or set REDIS_CONTAINER_ID to a running Redis container." >&2
    exit 1
  }
  redis=(redis-cli --raw -h "${REDIS_HOST:-127.0.0.1}" -p "${REDIS_PORT:-6379}")
fi

cache_a='arima:ci:v1:tenant:tenant-a:dashboard:summary'
cache_b='arima:ci:v1:tenant:tenant-b:dashboard:summary'
cache_c='arima:ci:v1:tenant:tenant-c:dashboard:summary'
negative_a='arima:ci:v1:tenant:tenant-a:supplier-search:not-found'
stream='arima:ci:v1:tenant:tenant-a:events'
bounded_stream='arima:ci:v1:tenant:tenant-a:events:bounded'
test_keys=("$cache_a" "$cache_b" "$cache_c" "$negative_a" "$stream" "$bounded_stream")

cleanup() {
  local status=$?
  trap - EXIT
  "${redis[@]}" UNLINK "${test_keys[@]}" >/dev/null 2>&1 || true
  exit "$status"
}
trap cleanup EXIT

# Start from a clean qualification namespace so repeated runs are idempotent
# even when a previous run was interrupted.
"${redis[@]}" UNLINK "${test_keys[@]}" >/dev/null

"${redis[@]}" PING | grep -Fx PONG
"${redis[@]}" INFO server | grep -E '^redis_version:7[.]4[.]'

if [[ "${REDIS_CONFIGURE:-0}" == "1" ]]; then
  test "$("${redis[@]}" CONFIG SET maxmemory 64mb)" = "OK"
  test "$("${redis[@]}" CONFIG SET maxmemory-policy allkeys-lru)" = "OK"
  test "$("${redis[@]}" CONFIG SET save "")" = "OK"
  test "$("${redis[@]}" CONFIG SET appendonly no)" = "OK"
fi

test "$("${redis[@]}" CONFIG GET maxmemory-policy | sed -n '2p')" = "allkeys-lru"
test "$("${redis[@]}" CONFIG GET maxmemory | sed -n '2p')" = "67108864"
test "$("${redis[@]}" CONFIG GET appendonly | sed -n '2p')" = "no"
test -z "$("${redis[@]}" CONFIG GET save | sed -n '2p')"
if [[ "${REDIS_EXPECT_SINGLE_DB:-0}" == "1" ]]; then
  test "$("${redis[@]}" CONFIG GET databases | sed -n '2p')" = "1"
fi
if [[ "${REDIS_EXPECT_LAZY_EVICTION:-0}" == "1" ]]; then
  for key in lazyfree-lazy-eviction lazyfree-lazy-expire lazyfree-lazy-server-del; do
    test "$("${redis[@]}" CONFIG GET "$key" | sed -n '2p')" = "yes"
  done
fi
if [[ "${REDIS_EXPECT_PERFORMANCE:-0}" == "1" ]]; then
  test "$("${redis[@]}" CONFIG GET disable-thp | sed -n '2p')" = "yes"
  for key in lazyfree-lazy-user-del lazyfree-lazy-user-flush; do
    test "$("${redis[@]}" CONFIG GET "$key" | sed -n '2p')" = "yes"
  done
  test "$("${redis[@]}" CONFIG GET maxmemory-clients | sed -n '2p')" = "10%"
fi
if [[ "${REDIS_EXPECT_HARDENED_COMMANDS:-0}" == "1" ]]; then
  test "$("${redis[@]}" CONFIG GET enable-debug-command | sed -n '2p')" = "no"
  test "$("${redis[@]}" CONFIG GET enable-module-command | sed -n '2p')" = "no"
fi
if [[ -n "${REDIS_EXPECT_DIR:-}" ]]; then
  test "$("${redis[@]}" CONFIG GET dir | sed -n '2p')" = "$REDIS_EXPECT_DIR"
fi
if [[ -n "${REDIS_EXPECT_MAXCLIENTS:-}" ]]; then
  test "$("${redis[@]}" CONFIG GET maxclients | sed -n '2p')" = "$REDIS_EXPECT_MAXCLIENTS"
fi

value_a='{"source":"postgresql","tenant":"tenant-a"}'
value_b='{"source":"postgresql","tenant":"tenant-b"}'
# One command writes value + TTL; NX avoids overwriting a live entry.
test "$("${redis[@]}" SET "$cache_a" "$value_a" EX 60 NX)" = "OK"
test "$("${redis[@]}" SET "$cache_b" "$value_b" EX 60 NX)" = "OK"
test "$("${redis[@]}" SET "$cache_a" 'must-not-overwrite' EX 60 NX)" = ""
ttl_a="$("${redis[@]}" TTL "$cache_a")"
test "$ttl_a" -gt 0
test "$ttl_a" -le 60
test "$("${redis[@]}" GET "$cache_a")" = "$value_a"
test "$("${redis[@]}" GET "$cache_b")" = "$value_b"
test "$("${redis[@]}" EXISTS "$cache_c")" = "0"

# Short-lived negative cache entry and one batched multi-key read.
test "$("${redis[@]}" SET "$negative_a" 'sentinel' EX 15 NX)" = "OK"
negative_ttl="$("${redis[@]}" TTL "$negative_a")"
test "$negative_ttl" -gt 0
test "$negative_ttl" -le 15
test "$("${redis[@]}" MGET "$cache_a" "$cache_b" | sed -n '1p')" = "$value_a"
test "$("${redis[@]}" MGET "$cache_a" "$cache_b" | sed -n '2p')" = "$value_b"

# Simulate a worker that receives a message but exits before ACK.
# A replacement consumer must reclaim the pending message before ACK.
# Streams are bounded at write time and remain ephemeral coordination only.
"${redis[@]}" XGROUP CREATE "$stream" arima-ci-workers 0 MKSTREAM >/dev/null
message_id="$("${redis[@]}" XADD "$stream" MAXLEN '~' 1000 '*' event_type 'qualification.test' aggregate_id 'ci-1')"
test "$("${redis[@]}" XLEN "$stream")" -eq 1
delivered_id="$("${redis[@]}" XREADGROUP GROUP arima-ci-workers crashed-worker COUNT 1 STREAMS "$stream" '>' | sed -n '2p')"
test "$delivered_id" = "$message_id"
test "$("${redis[@]}" XPENDING "$stream" arima-ci-workers | sed -n '1p')" = "1"
recovered_id="$("${redis[@]}" XAUTOCLAIM "$stream" arima-ci-workers recovery-worker 0 0-0 COUNT 1 | sed -n '2p')"
test "$recovered_id" = "$message_id"
test "$("${redis[@]}" XACK "$stream" arima-ci-workers "$recovered_id")" = "1"
test "$("${redis[@]}" XPENDING "$stream" arima-ci-workers | sed -n '1p')" = "0"

for sequence in 1 2 3; do
  "${redis[@]}" XADD "$bounded_stream" MAXLEN '=' 2 '*' sequence "$sequence" >/dev/null
done
test "$("${redis[@]}" XLEN "$bounded_stream")" = "2"

"${redis[@]}" UNLINK "$stream" "$bounded_stream" "$cache_a" "$cache_b" "$negative_a" >/dev/null
test "$("${redis[@]}" EXISTS "$stream" "$bounded_stream" "$cache_a" "$cache_b" "$negative_a")" = "0"

echo "Redis cache and Streams qualification passed."
