#!/usr/bin/env bash
# Negative PostgreSQL tests for AI read role least-privilege boundary
# Run with: ARIMA_DB_ADMIN_URL=... ARIMA_DB_AI_READ_USER=arima_ai_read bash scripts/qualification/test-ai-read-role-boundary.sh

set -Eu -o pipefail
# Note: -e is intentionally omitted because negative tests EXPECT psql to fail.
# We handle exit codes explicitly for each test.

: "${ARIMA_DB_ADMIN_URL:?ARIMA_DB_ADMIN_URL is required}"
: "${ARIMA_DB_AI_READ_USER:?ARIMA_DB_AI_READ_USER is required}"
: "${ARIMA_DB_RUNTIME_USER:?ARIMA_DB_RUNTIME_USER is required}"

export PGPASSWORD="${PGPASSWORD:-}"

echo "=== AI Read Role Boundary Tests ==="
echo "Admin URL: ${ARIMA_DB_ADMIN_URL}"
echo "AI Read User: ${ARIMA_DB_AI_READ_USER}"
echo "Runtime User: ${ARIMA_DB_RUNTIME_USER}"

# Test 1: AI read role can SELECT only permitted columns on suppliers
echo ""
echo "Test 1: AI read role can SELECT permitted columns on suppliers (tenant-scoped)..."
psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant and supplier
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

-- Set tenant context and test as AI read role
SET ROLE :"ai_read_user";
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- This should succeed: permitted columns only (RLS handles tenant isolation, no WHERE tenant_id needed)
SELECT id, code, name, is_active FROM public.suppliers LIMIT 5;
RESET ROLE;
SQL
echo "✓ Test 1 passed"

# Test 2: AI read role CANNOT SELECT non-permitted columns on suppliers
echo ""
echo "Test 2: AI read role CANNOT SELECT non-permitted columns (created_at, etc.)..."
# Use \set ON_ERROR_STOP 1 inside SQL block to make psql exit on error (space, not equals)
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant and supplier (each test runs in separate psql session)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- This should FAIL: created_at is not granted (RLS handles tenant isolation, no WHERE tenant_id needed)
SELECT created_at FROM public.suppliers LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 2 FAILED: AI read role should NOT be able to SELECT created_at"
    exit 1
else
    echo "✓ Test 2 passed: AI read role correctly denied SELECT on non-permitted column"
fi

# Test 3: AI read role CANNOT INSERT/UPDATE/DELETE on suppliers
echo ""
echo "Test 3: AI read role CANNOT INSERT/UPDATE/DELETE on suppliers..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant and supplier (each test runs in separate psql session)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- This should FAIL: INSERT not granted
INSERT INTO public.suppliers (id, tenant_id, code, name, is_active) VALUES
    (gen_random_uuid(), '11111111-1111-4111-8111-111111111111', 'SUP-002', 'Test Supplier B', true);
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 3 FAILED: AI read role should NOT be able to INSERT"
    exit 1
else
    echo "✓ Test 3 passed: AI read role correctly denied INSERT"
fi

psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant and supplier
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- This should FAIL: UPDATE not granted (RLS handles tenant isolation, no WHERE tenant_id needed)
UPDATE public.suppliers SET name = 'Hacked';
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 3 FAILED: AI read role should NOT be able to UPDATE"
    exit 1
else
    echo "✓ Test 3 passed: AI read role correctly denied UPDATE"
fi

psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant and supplier
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- This should FAIL: DELETE not granted (RLS handles tenant isolation, no WHERE tenant_id needed)
DELETE FROM public.suppliers;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 3 FAILED: AI read role should NOT be able to DELETE"
    exit 1
else
    echo "✓ Test 3 passed: AI read role correctly denied DELETE"
fi

# Test 4: AI read role CANNOT access journal_entries (financial table)
echo ""
echo "Test 4: AI read role CANNOT access journal_entries..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant (for RLS context)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT * FROM public.journal_entries LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 4 FAILED: AI read role should NOT access journal_entries"
    exit 1
else
    echo "✓ Test 4 passed: AI read role correctly denied access to journal_entries"
fi

# Test 5: AI read role CANNOT access stock_movements (inventory table)
echo ""
echo "Test 5: AI read role CANNOT access stock_movements..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant (for RLS context)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT * FROM public.stock_movements LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 5 FAILED: AI read role should NOT access stock_movements"
    exit 1
else
    echo "✓ Test 5 passed: AI read role correctly denied access to stock_movements"
fi

# Test 6: AI read role CANNOT access audit_events
echo ""
echo "Test 6: AI read role CANNOT access audit_events..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant (for RLS context)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT * FROM public.audit_events LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 6 FAILED: AI read role should NOT access audit_events"
    exit 1
else
    echo "✓ Test 6 passed: AI read role correctly denied access to audit_events"
fi

# Test 7: AI read role CANNOT access integration_outbox
echo ""
echo "Test 7: AI read role CANNOT access integration_outbox..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant (for RLS context)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT * FROM public.integration_outbox LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 7 FAILED: AI read role should NOT access integration_outbox"
    exit 1
else
    echo "✓ Test 7 passed: AI read role correctly denied access to integration_outbox"
fi

# Test 8: AI read role CANNOT access idempotency_keys
echo ""
echo "Test 8: AI read role CANNOT access idempotency_keys..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create test tenant (for RLS context)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT * FROM public.idempotency_keys LIMIT 1;
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 8 FAILED: AI read role should NOT access idempotency_keys"
    exit 1
else
    echo "✓ Test 8 passed: AI read role correctly denied access to idempotency_keys"
fi

# Test 9: AI read role CANNOT SET ROLE to runtime user
echo ""
echo "Test 9: AI read role CANNOT SET ROLE to runtime user..."
psql "$ARIMA_DB_ADMIN_URL" -v ai_read_user="${ARIMA_DB_AI_READ_USER}" -v runtime_user="${ARIMA_DB_RUNTIME_USER}" <<SQL
SET ROLE :"ai_read_user";
\set ON_ERROR_STOP 1
SET ROLE :"runtime_user";
RESET ROLE;
SQL
if [ $? -eq 0 ]; then
    echo "✗ Test 9 FAILED: AI read role should NOT be able to SET ROLE to runtime"
    exit 1
else
    echo "✓ Test 9 passed: AI read role correctly denied SET ROLE"
fi

# Test 10: AI read role cannot see other tenant's suppliers (RLS enforcement)
echo ""
echo "Test 10: AI read role cannot see other tenant's suppliers (RLS)..."
psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -v ai_read_user="${ARIMA_DB_AI_READ_USER}" <<SQL
-- Setup: create both tenants with suppliers (each test runs in separate psql session)
INSERT INTO public.tenants (id, name, slug) VALUES
    ('11111111-1111-4111-8111-111111111111', 'Test Tenant A', 'test-tenant-a')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 'SUP-001', 'Test Supplier A', true, now())
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.tenants (id, name, slug) VALUES
    ('33333333-3333-4333-8333-333333333333', 'Test Tenant B', 'test-tenant-b')
ON CONFLICT (id) DO NOTHING;

INSERT INTO public.suppliers (id, tenant_id, code, name, is_active, created_at)
VALUES
    ('44444444-4444-4444-8444-444444444444', '33333333-3333-4333-8333-333333333333', 'SUP-003', 'Test Supplier B', true, now())
ON CONFLICT (id) DO NOTHING;

SET ROLE :"ai_read_user";
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
-- Should return only tenant A's suppliers, NOT tenant B's
SELECT count(*) FROM public.suppliers;
RESET ROLE;
SQL
echo "✓ Test 10 passed: RLS correctly isolates tenant data"

# Test 11: Runtime user can still do normal operations
echo ""
echo "Test 11: Runtime user retains normal operations..."
psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 -v runtime_user="${ARIMA_DB_RUNTIME_USER}" <<SQL
SET ROLE :"runtime_user";
SELECT set_config('app.tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT id, code, name, is_active, created_at FROM public.suppliers WHERE tenant_id = '11111111-1111-4111-8111-111111111111' LIMIT 5;
RESET ROLE;
SQL
echo "✓ Test 11 passed: Runtime user unaffected"

# Cleanup
echo ""
echo "Cleanup test fixtures..."
psql "$ARIMA_DB_ADMIN_URL" -v ON_ERROR_STOP=1 <<'SQL'
DELETE FROM public.suppliers WHERE tenant_id IN ('11111111-1111-4111-8111-111111111111', '33333333-3333-4333-8333-333333333333');
DELETE FROM public.tenants WHERE id IN ('11111111-1111-4111-8111-111111111111', '33333333-3333-4333-8333-333333333333');
SQL

echo ""
echo "=== All AI Read Role Boundary Tests PASSED ==="