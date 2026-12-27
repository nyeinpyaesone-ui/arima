#!/usr/bin/env bash
# Phase 8 deploy smoke test — run against staging and prod.
# Exits 0 on full pass, non-zero on any failure.
set -Eeuo pipefail

BASE_URL="${1:?USAGE: $0 <base-url>}"
FAIL=0

echo "=== Phase 8 smoke test: $BASE_URL ==="

# 1. Health endpoint
echo -n "GET /health ... "
CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE_URL/health/ready" --max-time 10)
if [[ "$CODE" == "200" ]]; then echo "OK ($CODE)"; else echo "FAIL ($CODE)"; FAIL=1; fi

# 2. robots.txt
echo -n "GET /robots.txt ... "
CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE_URL/robots.txt" --max-time 10)
if [[ "$CODE" == "200" ]]; then echo "OK ($CODE)"; else echo "FAIL ($CODE)"; FAIL=1; fi

# 3. sitemap.xml
echo -n "GET /sitemap.xml ... "
CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE_URL/sitemap.xml" --max-time 10)
if [[ "$CODE" == "200" ]]; then echo "OK ($CODE)"; else echo "FAIL ($CODE)"; FAIL=1; fi

# 4. Canonicalization: http -> https (if http provided)
if [[ "$BASE_URL" == http://* ]]; then
  echo -n "HTTP->HTTPS redirect ... "
  CODE=$(curl -s -o /dev/null -w "%{http_code}" -L "$BASE_URL" --max-time 10)
  if [[ "$CODE" == "200" ]]; then echo "OK ($CODE)"; else echo "FAIL ($CODE)"; FAIL=1; fi
fi

# 5. Security headers on /app/
echo -n "Security headers on /app/ ... "
HEADERS=$(curl -s -D - -o /dev/null "$BASE_URL/app/" --max-time 10)
HAS_XFO=$(echo "$HEADERS" | grep -ic "X-Frame-Options" || true)
HAS_XCTO=$(echo "$HEADERS" | grep -ic "X-Content-Type-Options" || true)
HAS_RP=$(echo "$HEADERS" | grep -ic "Referrer-Policy" || true)
if [[ "$HAS_XFO" -ge 1 && "$HAS_XCTO" -ge 1 && "$HAS_RP" -ge 1 ]]; then
  echo "OK (XFO=$HAS_XFO XCTO=$HAS_XCTO RP=$HAS_RP)"
else
  echo "FAIL (XFO=$HAS_XFO XCTO=$HAS_XCTO RP=$HAS_RP)"; FAIL=1
fi

# 6. E2E action: /app/config.json returns OIDC client config
echo -n "GET /app/config.json ... "
CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE_URL/app/config.json" --max-time 10)
if [[ "$CODE" == "200" ]]; then echo "OK ($CODE)"; else echo "FAIL ($CODE)"; FAIL=1; fi

if [[ "$FAIL" -eq 0 ]]; then
  echo "=== ALL SMOKE TESTS PASSED ==="
  exit 0
else
  echo "=== SMOKE TESTS FAILED ==="
  exit 1
fi
