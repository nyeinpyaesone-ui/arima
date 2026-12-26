import os
import subprocess
from pathlib import Path
from uuid import UUID, uuid4

import pytest
from sqlalchemy import select, text
from sqlalchemy.exc import DBAPIError
from sqlalchemy.orm import Session

from app.models import Account, InventoryItem, StockBalance, Tenant, User, UserIdentity, Warehouse
from app.tenant_context import set_tenant_context


def _libpq_database_url(value: str) -> str:
    scheme, separator, remainder = value.partition("://")
    if not separator:
        return value
    return f"{scheme.split('+', 1)[0]}://{remainder}"


def test_libpq_database_url_removes_sqlalchemy_driver_suffix() -> None:
    assert _libpq_database_url("postgresql+asyncpg://u:p@h/db") == "postgresql://u:p@h/db"
    assert _libpq_database_url("postgresql+psycopg://u:p@h/db") == "postgresql://u:p@h/db"
    assert _libpq_database_url("postgresql://u:p@h/db") == "postgresql://u:p@h/db"
    assert _libpq_database_url("postgres://u:p@h/db") == "postgres://u:p@h/db"


def _run_runtime_security_verifier() -> subprocess.CompletedProcess[str]:
    admin_url = os.environ.get("ARIMA_DB_ADMIN_URL") or os.environ.get("DATABASE_URL")
    if not admin_url:
        pytest.skip("ARIMA_DB_ADMIN_URL or DATABASE_URL is required to run the runtime verifier")
    runtime_user = os.environ.get("ARIMA_DB_RUNTIME_USER", "arima_runtime")
    migrator_user = os.environ.get("ARIMA_DB_MIGRATOR_USER", "arima_migrator")
    assert runtime_user == "arima_runtime", (
        "the tenant RLS fixture provisions arima_runtime; verifier identity must match it"
    )

    verifier = (
        Path(__file__).resolve().parents[1]
        / "scripts"
        / "db"
        / "verify-runtime-security.sql"
    )
    assert verifier.is_file(), f"runtime security verifier not found: {verifier}"

    verifier_env = os.environ.copy()
    verifier_env["ARIMA_DB_RUNTIME_USER"] = runtime_user
    verifier_env["ARIMA_DB_MIGRATOR_USER"] = migrator_user
    ai_user = os.environ.get("ARIMA_DB_AI_USER", "arima_ai")
    return subprocess.run(
        [
            "psql",
            _libpq_database_url(admin_url),
            "--set",
            "ON_ERROR_STOP=1",
            "-v",
            f"runtime_user={runtime_user}",
            "-v",
            f"ai_user={ai_user}",
            "-v",
            f"migrator_user={migrator_user}",
            "--file",
            str(verifier),
        ],
        check=False,
        capture_output=True,
        text=True,
        env=verifier_env,
    )


def _prepare_runtime_role(sync_engine) -> None:
    with sync_engine.begin() as connection:
        connection.execute(
            text(
                """
                DO $role$
                BEGIN
                    CREATE ROLE arima_runtime NOLOGIN NOSUPERUSER NOBYPASSRLS;
                EXCEPTION
                    WHEN duplicate_object THEN NULL;
                END
                $role$
                """
            )
        )
        connection.execute(
            text("ALTER ROLE arima_runtime NOCREATEDB NOCREATEROLE NOINHERIT NOSUPERUSER NOBYPASSRLS")
        )
        connection.execute(text("GRANT USAGE ON SCHEMA public TO arima_runtime"))
        # Grant the fixture role access to tenant-scoped tables without ever
        # granting it the private cross-tenant outbox registry.
        connection.execute(
            text("REVOKE ALL ON integration_outbox_tenants FROM arima_runtime")
        )
        connection.execute(
            text(
                """
                DO $grant$
                DECLARE
                    table_record record;
                BEGIN
                    FOR table_record IN
                        SELECT schemaname, tablename
                        FROM pg_tables
                        WHERE schemaname = 'public'
                          AND tablename NOT IN ('integration_outbox_tenants', 'integration_outbox', 'idempotency_keys', 'permissions')
                    LOOP
                        EXECUTE format(
                            'GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE %I.%I TO arima_runtime',
                            table_record.schemaname,
                            table_record.tablename
                        );
                    END LOOP;
                    -- Match the production runtime ACL: outbox rows are append-only;
                    -- lease transitions are available only through SECURITY DEFINER worker functions.
                    GRANT SELECT, INSERT ON TABLE public.integration_outbox TO arima_runtime;
                    -- Remove grants inherited from migrations or earlier fixture setup;
                    -- this fixture must be safe when the role already exists.
                    REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLE public.integration_outbox FROM arima_runtime;
                    -- Idempotency rows may be read/created/updated by the API, but
                    -- retention deletion is restricted to the SECURITY DEFINER function.
                    GRANT SELECT, INSERT, UPDATE ON TABLE public.idempotency_keys TO arima_runtime;
                    REVOKE DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLE public.idempotency_keys FROM arima_runtime;
                    -- The global permission catalog is readable by the API, never mutable.
                    GRANT SELECT ON TABLE public.permissions TO arima_runtime;
                    REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLE public.permissions FROM arima_runtime;
                END
                $grant$
                """
            )
        )
        connection.execute(text("REVOKE ALL ON TABLE alembic_version FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON audit_events FROM arima_runtime"))
        connection.execute(text("REVOKE INSERT, UPDATE, DELETE ON stock_balances FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON stock_movements FROM arima_runtime"))
        connection.execute(text("REVOKE DELETE ON idempotency_keys FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON integration_outbox FROM arima_runtime"))
        connection.execute(text("REVOKE DELETE ON dunning_levels FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON dunning_actions FROM arima_runtime"))
        connection.execute(text("REVOKE DELETE ON customer_promises FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON budgets FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON budget_lines FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON encumbrances FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON encumbrance_lines FROM arima_runtime"))
        connection.execute(text("REVOKE DELETE ON ai_agent_runs FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON inventory_cycle_counts FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON inventory_cycle_count_lines FROM arima_runtime"))
        # AP payment controls: rules never deleted, approvals append-only,
        # bank-detail changes never deleted.
        connection.execute(text("REVOKE DELETE ON ap_payment_approval_rules FROM arima_runtime"))
        connection.execute(text("REVOKE UPDATE, DELETE ON ap_payment_approvals FROM arima_runtime"))
        connection.execute(text("REVOKE DELETE ON ap_vendor_bank_detail_changes FROM arima_runtime"))
        connection.execute(
            text(
                "REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON permissions FROM arima_runtime"
            )
        )


def _seed_two_tenants(session: Session) -> tuple[UUID, UUID]:
    tenant_a, tenant_b = uuid4(), uuid4()
    user_a, user_b = uuid4(), uuid4()
    session.execute(
        text(
            """
            INSERT INTO tenants (id, name, slug)
            VALUES (:id, :name, :slug)
            """
        ),
        [
            {"id": tenant_a, "name": "Tenant A", "slug": f"tenant-{tenant_a}"},
            {"id": tenant_b, "name": "Tenant B", "slug": f"tenant-{tenant_b}"},
        ],
    )
    session.execute(
        text(
            """
            INSERT INTO users
                (id, tenant_id, email, password_hash, display_name)
            VALUES
                (:id, :tenant_id, :email, :password_hash, :display_name)
            """
        ),
        [
            {
                "id": user_a,
                "tenant_id": tenant_a,
                "email": f"{user_a}@example.test",
                "password_hash": "not-a-real-password-hash",
                "display_name": "Tenant A User",
            },
            {
                "id": user_b,
                "tenant_id": tenant_b,
                "email": f"{user_b}@example.test",
                "password_hash": "not-a-real-password-hash",
                "display_name": "Tenant B User",
            },
        ],
    )
    session.execute(
        text(
            """
            INSERT INTO user_identities
                (id, tenant_id, user_id, issuer, subject)
            VALUES
                (:id, :tenant_id, :user_id, :issuer, :subject)
            """
        ),
        [
            {
                "id": uuid4(),
                "tenant_id": tenant_a,
                "user_id": user_a,
                "issuer": "https://issuer.example.test",
                "subject": f"subject-{user_a}",
            },
            {
                "id": uuid4(),
                "tenant_id": tenant_b,
                "user_id": user_b,
                "issuer": "https://issuer.example.test",
                "subject": f"subject-{user_b}",
            },
        ],
    )
    session.execute(
        text(
            """
            INSERT INTO accounts
                (id, tenant_id, code, name, account_type, normal_balance)
            VALUES
                (:account_a, :tenant_a, '1000', 'Tenant A Cash', 'ASSET', 'DEBIT'),
                (:account_b, :tenant_b, '1000', 'Tenant B Cash', 'ASSET', 'DEBIT')
            """
        ),
        {
            "account_a": uuid4(),
            "tenant_a": tenant_a,
            "account_b": uuid4(),
            "tenant_b": tenant_b,
        },
    )
    warehouse_a, warehouse_b = uuid4(), uuid4()
    item_a, item_b = uuid4(), uuid4()
    session.execute(
        text(
            """
            INSERT INTO warehouses (id, tenant_id, code, name)
            VALUES
                (:warehouse_a, :tenant_a, 'MAIN', 'Tenant A Main'),
                (:warehouse_b, :tenant_b, 'MAIN', 'Tenant B Main')
            """
        ),
        {
            "warehouse_a": warehouse_a,
            "tenant_a": tenant_a,
            "warehouse_b": warehouse_b,
            "tenant_b": tenant_b,
        },
    )
    session.execute(
        text(
            """
            INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom)
            VALUES
                (:item_a, :tenant_a, 'SKU-001', 'Tenant A Item', 'EA'),
                (:item_b, :tenant_b, 'SKU-001', 'Tenant B Item', 'EA')
            """
        ),
        {
            "item_a": item_a,
            "tenant_a": tenant_a,
            "item_b": item_b,
            "tenant_b": tenant_b,
        },
    )
    set_tenant_context(session, tenant_a)
    session.execute(
        text(
            """
            INSERT INTO stock_movements
                (id, tenant_id, warehouse_id, item_id, movement_type, direction,
                 quantity, created_by)
            VALUES (:id, :tenant_id, :warehouse_id, :item_id, 'RECEIPT', 'IN', 10, :created_by)
            """
        ),
        {
            "id": uuid4(),
            "tenant_id": tenant_a,
            "warehouse_id": warehouse_a,
            "item_id": item_a,
            "created_by": user_a,
        },
    )
    set_tenant_context(session, tenant_b)
    session.execute(
        text(
            """
            INSERT INTO stock_movements
                (id, tenant_id, warehouse_id, item_id, movement_type, direction,
                 quantity, created_by)
            VALUES (:id, :tenant_id, :warehouse_id, :item_id, 'RECEIPT', 'IN', 10, :created_by)
            """
        ),
        {
            "id": uuid4(),
            "tenant_id": tenant_b,
            "warehouse_id": warehouse_b,
            "item_id": item_b,
            "created_by": user_b,
        },
    )
    return tenant_a, tenant_b


def test_runtime_role_cannot_update_or_delete_outbox(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with sync_engine.connect() as connection:
        for privilege in ("UPDATE", "DELETE", "TRUNCATE", "REFERENCES", "TRIGGER"):
            assert not connection.scalar(
                text(
                    "SELECT has_table_privilege("
                    "'arima_runtime', 'public.integration_outbox', :privilege)"
                ),
                {"privilege": privilege},
            )
        assert not connection.scalar(
            text("SELECT has_any_column_privilege('arima_runtime', 'public.integration_outbox', 'UPDATE')")
        )


def test_runtime_role_cannot_escalate_outbox_acl_through_set_role(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    # Run the production verifier as the bootstrap administrator, not a copied
    # SQL assertion. CI supplies ARIMA_DB_ADMIN_URL; DATABASE_URL is the local
    # disposable-admin fallback used by the Python PostgreSQL qualification.
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the escalation probe:\n"
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    probe_role = f"arima_acl_probe_{uuid4().hex}"
    quoted_probe_role = f'"{probe_role}"'
    probe_created = False
    escalated: subprocess.CompletedProcess[str] | None = None

    try:
        with sync_engine.begin() as connection:
            connection.execute(text(f"CREATE ROLE {quoted_probe_role} NOLOGIN"))
            connection.execute(
                text(f"GRANT UPDATE ON TABLE public.integration_outbox TO {quoted_probe_role}")
            )
            connection.execute(
                text(f"GRANT {quoted_probe_role} TO arima_runtime WITH INHERIT FALSE, SET TRUE")
            )
        probe_created = True

        # The verifier runs in a separate psql session, so the role and grant
        # must be committed before invoking it.
        escalated = _run_runtime_security_verifier()
    finally:
        if probe_created:
            with sync_engine.begin() as connection:
                connection.execute(text(f"REVOKE {quoted_probe_role} FROM arima_runtime"))
                connection.execute(
                    text(
                        f"REVOKE UPDATE ON TABLE public.integration_outbox "
                        f"FROM {quoted_probe_role}"
                    )
                )
                connection.execute(text(f"DROP ROLE {quoted_probe_role}"))

    assert escalated is not None
    escalation_output = f"{escalated.stdout}\n{escalated.stderr}"
    assert escalated.returncode != 0, (
        "runtime security verifier unexpectedly accepted SET ROLE escalation; "
        f"stdout:\n{escalated.stdout}\nstderr:\n{escalated.stderr}"
    )
    assert "effective membership in privileged role" in escalation_output, (
        "verifier failed for a reason other than the expected role-escalation finding: "
        f"{escalation_output}"
    )

    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after probe membership and ACL cleanup:\n"
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


@pytest.mark.parametrize("table_name", ["integration_outbox", "idempotency_keys"])
def test_runtime_role_rejects_direct_column_references_grant(
    sync_engine, table_name: str
) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the column grant probe:\n"
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    granted = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(
                text(
                    f"GRANT REFERENCES (id) ON TABLE public.{table_name} "
                    "TO arima_runtime"
                )
            )
        granted = True
        rejected = _run_runtime_security_verifier()
    finally:
        if granted:
            with sync_engine.begin() as connection:
                connection.execute(
                    text(
                        f"REVOKE REFERENCES (id) ON TABLE public.{table_name} "
                        "FROM arima_runtime"
                    )
                )

    assert rejected is not None
    output = f"{rejected.stdout}\n{rejected.stderr}"
    assert rejected.returncode != 0, (
        f"runtime security verifier unexpectedly accepted column-level REFERENCES on {table_name}; "
        f"stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    assert f"must not have REFERENCES on {table_name}" in output, (
        "verifier failed for a reason other than the expected column REFERENCES finding: "
        f"{output}"
    )
    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after column grant cleanup:\n"
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


@pytest.mark.parametrize("table_name", ["integration_outbox", "idempotency_keys"])
def test_runtime_verifier_rejects_member_role_column_references_grant(
    sync_engine, table_name: str
) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the member column grant probe:\n"
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    probe_role = f"arima_reference_probe_{uuid4().hex}"
    quoted_probe_role = f'"{probe_role}"'
    probe_created = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(f"CREATE ROLE {quoted_probe_role} NOLOGIN"))
            connection.execute(
                text(
                    f"GRANT REFERENCES (id) ON TABLE public.{table_name} "
                    f"TO {quoted_probe_role}"
                )
            )
            connection.execute(
                text(f"GRANT {quoted_probe_role} TO arima_runtime WITH INHERIT FALSE, SET TRUE")
            )
        probe_created = True
        rejected = _run_runtime_security_verifier()
    finally:
        if probe_created:
            with sync_engine.begin() as connection:
                connection.execute(text(f"REVOKE {quoted_probe_role} FROM arima_runtime"))
                connection.execute(
                    text(
                        f"REVOKE REFERENCES (id) ON TABLE public.{table_name} "
                        f"FROM {quoted_probe_role}"
                    )
                )
                connection.execute(text(f"DROP ROLE {quoted_probe_role}"))

    assert rejected is not None
    output = f"{rejected.stdout}\n{rejected.stderr}"
    assert rejected.returncode != 0, (
        "runtime security verifier unexpectedly accepted member-role column REFERENCES "
        f"on {table_name}; stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    assert "effective membership in privileged role" in output, (
        "verifier failed for a reason other than the expected role-escalation finding: "
        f"{output}"
    )
    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after member column grant cleanup:\n"
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


def test_runtime_verifier_allows_permitted_column_grants(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)
    probe_role = f"arima_allowed_probe_{uuid4().hex}"
    quoted_probe_role = f'"{probe_role}"'
    probe_created = False
    allowed: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(f"CREATE ROLE {quoted_probe_role} NOLOGIN"))
            connection.execute(
                text(
                    "GRANT SELECT (id), INSERT (id) ON TABLE public.integration_outbox "
                    f"TO {quoted_probe_role}"
                )
            )
            connection.execute(
                text(
                    "GRANT SELECT (id), INSERT (id), UPDATE (id) "
                    "ON TABLE public.idempotency_keys "
                    f"TO {quoted_probe_role}"
                )
            )
            connection.execute(
                text(f"GRANT {quoted_probe_role} TO arima_runtime WITH INHERIT FALSE, SET TRUE")
            )
        probe_created = True
        allowed = _run_runtime_security_verifier()
    finally:
        if probe_created:
            with sync_engine.begin() as connection:
                connection.execute(text(f"REVOKE {quoted_probe_role} FROM arima_runtime"))
                connection.execute(
                    text(
                        "REVOKE SELECT (id), INSERT (id) "
                        "ON TABLE public.integration_outbox "
                        f"FROM {quoted_probe_role}"
                    )
                )
                connection.execute(
                    text(
                        "REVOKE SELECT (id), INSERT (id), UPDATE (id) "
                        "ON TABLE public.idempotency_keys "
                        f"FROM {quoted_probe_role}"
                    )
                )
                connection.execute(text(f"DROP ROLE {quoted_probe_role}"))

    assert allowed is not None
    assert allowed.returncode == 0, (
        "runtime security verifier must allow permitted column grants; "
        f"stdout:\n{allowed.stdout}\nstderr:\n{allowed.stderr}"
    )


def test_runtime_role_cannot_delete_idempotency_keys(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with sync_engine.connect() as connection:
        for privilege in ("DELETE", "TRUNCATE", "REFERENCES", "TRIGGER"):
            assert not connection.scalar(
                text(
                    "SELECT has_table_privilege("
                    "'arima_runtime', 'public.idempotency_keys', :privilege)"
                ),
                {"privilege": privilege},
            )


def test_runtime_role_can_only_read_permission_catalog(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with sync_engine.connect() as connection:
        assert connection.scalar(
            text("SELECT has_table_privilege('arima_runtime', 'public.permissions', 'SELECT')")
        )
        for privilege in ("INSERT", "UPDATE", "DELETE", "TRUNCATE", "REFERENCES", "TRIGGER"):
            assert not connection.scalar(
                text(
                    "SELECT has_table_privilege("
                    "'arima_runtime', 'public.permissions', :privilege)"
                ),
                {"privilege": privilege},
            )

        for privilege in ("INSERT", "UPDATE", "REFERENCES"):
            assert not connection.scalar(
                text(
                    "SELECT has_any_column_privilege("
                    "'arima_runtime', 'public.permissions', :privilege)"
                ),
                {"privilege": privilege},
            )



@pytest.mark.parametrize(
    ("grant_statement", "revoke_statement"),
    [
        (
            "GRANT SELECT ON TABLE public.integration_outbox_tenants TO {role}",
            "REVOKE SELECT ON TABLE public.integration_outbox_tenants FROM {role}",
        ),
        (
            "GRANT SELECT (tenant_id) ON TABLE public.integration_outbox_tenants TO {role}",
            "REVOKE SELECT (tenant_id) ON TABLE public.integration_outbox_tenants FROM {role}",
        ),
        (
            "GRANT INSERT (tenant_id) ON TABLE public.integration_outbox_tenants TO {role}",
            "REVOKE INSERT (tenant_id) ON TABLE public.integration_outbox_tenants FROM {role}",
        ),
        (
            "GRANT UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants TO {role}",
            "REVOKE UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants FROM {role}",
        ),
        (
            "GRANT REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants TO {role}",
            "REVOKE REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_claim(uuid,integer,integer,integer) TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_claim(uuid,integer,integer,integer) FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_metrics() TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_metrics() FROM {role}",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_prune_idempotency_keys(uuid,interval,integer) TO {role}",
            "REVOKE EXECUTE ON FUNCTION public.arima_prune_idempotency_keys(uuid,interval,integer) FROM {role}",
        ),
    ],
)
def test_runtime_verifier_rejects_activatable_private_outbox_privileges(
    sync_engine, grant_statement: str, revoke_statement: str
) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the private privilege probe: "
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    probe_role = f"arima_private_acl_probe_{uuid4().hex}"
    quoted_probe_role = f'"{probe_role}"'
    granted = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(f"CREATE ROLE {quoted_probe_role} NOLOGIN"))
            connection.execute(text(grant_statement.format(role=quoted_probe_role)))
            connection.execute(
                text(f"GRANT {quoted_probe_role} TO arima_runtime WITH INHERIT FALSE, SET TRUE")
            )
        granted = True
        rejected = _run_runtime_security_verifier()
    finally:
        if granted:
            with sync_engine.begin() as connection:
                connection.execute(text(f"REVOKE {quoted_probe_role} FROM arima_runtime"))
                connection.execute(text(revoke_statement.format(role=quoted_probe_role)))
                connection.execute(text(f"DROP ROLE {quoted_probe_role}"))

    assert rejected is not None
    output = f"{rejected.stdout}\n{rejected.stderr}"
    assert rejected.returncode != 0, (
        "runtime security verifier unexpectedly accepted an activatable private privilege; "
        f"stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    assert "effective membership in privileged role" in output, (
        "verifier failed for a reason other than the expected private privilege finding: "
        f"{output}"
    )

    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after private privilege cleanup: "
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


def test_worker_verifier_rejects_set_reachable_registry_column_grant(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the worker SET ROLE probe: "
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    probe_role = f"arima_worker_acl_probe_{uuid4().hex}"
    quoted_probe_role = f'"{probe_role}"'
    granted = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(f"CREATE ROLE {quoted_probe_role} NOLOGIN"))
            connection.execute(
                text(
                    f"GRANT SELECT (tenant_id) ON TABLE "
                    f"public.integration_outbox_tenants TO {quoted_probe_role}"
                )
            )
            connection.execute(
                text(
                    f"GRANT {quoted_probe_role} TO arima_outbox_worker "
                    f"WITH INHERIT FALSE, SET TRUE"
                )
            )
        granted = True
        rejected = _run_runtime_security_verifier()
    finally:
        if granted:
            with sync_engine.begin() as connection:
                connection.execute(text(f"REVOKE {quoted_probe_role} FROM arima_outbox_worker"))
                connection.execute(
                    text(
                        f"REVOKE SELECT (tenant_id) ON TABLE "
                        f"public.integration_outbox_tenants FROM {quoted_probe_role}"
                    )
                )
                connection.execute(text(f"DROP ROLE {quoted_probe_role}"))

    assert rejected is not None
    output = f"{rejected.stdout}\n{rejected.stderr}"
    assert rejected.returncode != 0, (
        "runtime security verifier unexpectedly accepted a worker SET-reachable "
        f"registry column grant; stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    assert (
        "outbox worker role arima_outbox_worker has effective membership "
        "in privileged role" in output
    ), (
        "verifier failed for a reason other than the expected worker "
        f"SET ROLE finding: {output}"
    )

    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after worker probe cleanup: "
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )



@pytest.mark.parametrize(
    ("role_name", "grant_statement", "revoke_statement"),
    [
        (
            "arima_runtime",
            "GRANT SELECT (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_runtime",
            "REVOKE SELECT (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_runtime",
        ),
        (
            "arima_runtime",
            "GRANT INSERT (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_runtime",
            "REVOKE INSERT (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_runtime",
        ),
        (
            "arima_runtime",
            "GRANT UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_runtime",
            "REVOKE UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_runtime",
        ),
        (
            "arima_runtime",
            "GRANT REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_runtime",
            "REVOKE REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_runtime",
        ),
        (
            "arima_outbox_worker",
            "GRANT SELECT (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_outbox_worker",
            "REVOKE SELECT (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_outbox_worker",
        ),
        (
            "arima_outbox_worker",
            "GRANT INSERT (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_outbox_worker",
            "REVOKE INSERT (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_outbox_worker",
        ),
        (
            "arima_outbox_worker",
            "GRANT UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_outbox_worker",
            "REVOKE UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_outbox_worker",
        ),
        (
            "arima_outbox_worker",
            "GRANT REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants TO arima_outbox_worker",
            "REVOKE REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants FROM arima_outbox_worker",
        ),
        (
            "PUBLIC",
            "GRANT SELECT (tenant_id) ON TABLE public.integration_outbox_tenants TO PUBLIC",
            "REVOKE SELECT (tenant_id) ON TABLE public.integration_outbox_tenants FROM PUBLIC",
        ),
        (
            "PUBLIC",
            "GRANT INSERT (tenant_id) ON TABLE public.integration_outbox_tenants TO PUBLIC",
            "REVOKE INSERT (tenant_id) ON TABLE public.integration_outbox_tenants FROM PUBLIC",
        ),
        (
            "PUBLIC",
            "GRANT UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants TO PUBLIC",
            "REVOKE UPDATE (tenant_id) ON TABLE public.integration_outbox_tenants FROM PUBLIC",
        ),
        (
            "PUBLIC",
            "GRANT REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants TO PUBLIC",
            "REVOKE REFERENCES (tenant_id) ON TABLE public.integration_outbox_tenants FROM PUBLIC",
        ),
    ],
)
def test_runtime_verifier_rejects_direct_private_registry_column_grants(
    sync_engine, role_name: str, grant_statement: str, revoke_statement: str
) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the direct registry grant probe: "
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    granted = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(grant_statement))
        granted = True
        rejected = _run_runtime_security_verifier()
    finally:
        if granted:
            with sync_engine.begin() as connection:
                connection.execute(text(revoke_statement))

    assert rejected is not None
    assert rejected.returncode != 0, (
        f"runtime security verifier unexpectedly accepted a direct/PUBLIC column grant "
        f"for {role_name}; stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after direct registry grant cleanup: "
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


@pytest.mark.parametrize(
    ("grant_statement", "revoke_statement"),
    [
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_claim(uuid,integer,integer,integer) TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_claim(uuid,integer,integer,integer) FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_metrics() TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_metrics() FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_prune_idempotency_keys(uuid,interval,integer) TO arima_runtime",
            "REVOKE EXECUTE ON FUNCTION public.arima_prune_idempotency_keys(uuid,interval,integer) FROM arima_runtime",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() TO PUBLIC",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_tenant_ids() FROM PUBLIC",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) TO PUBLIC",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_ack(uuid,uuid,uuid) FROM PUBLIC",
        ),
        (
            "GRANT EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) TO PUBLIC",
            "REVOKE EXECUTE ON FUNCTION public.arima_outbox_fail(uuid,uuid,uuid,text,integer,integer,integer) FROM PUBLIC",
        ),
    ],
)
def test_runtime_verifier_rejects_direct_or_public_worker_function_execute(
    sync_engine, grant_statement: str, revoke_statement: str
) -> None:
    _prepare_runtime_role(sync_engine)
    baseline = _run_runtime_security_verifier()
    assert baseline.returncode == 0, (
        "runtime security verifier must pass before the worker-function grant probe: "
        f"stdout:\n{baseline.stdout}\nstderr:\n{baseline.stderr}"
    )

    granted = False
    rejected: subprocess.CompletedProcess[str] | None = None
    try:
        with sync_engine.begin() as connection:
            connection.execute(text(grant_statement))
        granted = True
        rejected = _run_runtime_security_verifier()
    finally:
        if granted:
            with sync_engine.begin() as connection:
                connection.execute(text(revoke_statement))

    assert rejected is not None
    assert rejected.returncode != 0, (
        "runtime security verifier unexpectedly accepted a direct/PUBLIC worker-function "
        f"EXECUTE grant; stdout:\n{rejected.stdout}\nstderr:\n{rejected.stderr}"
    )
    recovered = _run_runtime_security_verifier()
    assert recovered.returncode == 0, (
        "runtime security verifier must pass after worker-function grant cleanup: "
        f"stdout:\n{recovered.stdout}\nstderr:\n{recovered.stderr}"
    )


def test_runtime_role_cannot_read_private_outbox_tenant_registry(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(text("SET LOCAL ROLE arima_runtime"))
        connection.execute(text("SELECT tenant_id FROM integration_outbox_tenants LIMIT 1"))


def test_rls_filters_tenant_rows_and_requires_context(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with Session(sync_engine) as session, session.begin():
        tenant_a, _ = _seed_two_tenants(session)
        session.execute(text("SELECT set_config('app.tenant_id', '', true)"))
        session.execute(text("SET LOCAL ROLE arima_runtime"))

        # No tenant context must fail closed.
        assert session.scalars(select(Tenant.id)).all() == []
        assert session.scalars(select(User.id)).all() == []

        set_tenant_context(session, tenant_a)
        assert session.scalars(select(Tenant.id)).all() == [tenant_a]
        users = session.scalars(select(User.tenant_id)).all()
        assert users == [tenant_a]
        identities = session.scalars(select(UserIdentity.tenant_id)).all()
        assert identities == [tenant_a]
        accounts = session.scalars(select(Account.tenant_id)).all()
        assert accounts == [tenant_a]
        warehouses = session.scalars(select(Warehouse.tenant_id)).all()
        assert warehouses == [tenant_a]
        items = session.scalars(select(InventoryItem.tenant_id)).all()
        assert items == [tenant_a]
        balances = session.scalars(select(StockBalance.tenant_id)).all()
        assert balances == [tenant_a]


def test_rls_rejects_cross_tenant_insert(sync_engine) -> None:
    _prepare_runtime_role(sync_engine)

    with pytest.raises(DBAPIError), Session(sync_engine) as session, session.begin():
        tenant_a, _ = _seed_two_tenants(session)
        session.execute(text("SET LOCAL ROLE arima_runtime"))
        set_tenant_context(session, tenant_a)
        foreign_tenant = uuid4()
        session.execute(
            text(
                """
                INSERT INTO tenants (id, name, slug)
                VALUES (:id, 'Foreign tenant', :slug)
                """
            ),
            {"id": foreign_tenant, "slug": f"foreign-{foreign_tenant}"},
        )


def test_ai_agent_runs_guard_enforced_for_tenant_runtime_role(
    sync_engine, runtime_engine
) -> None:
    _prepare_runtime_role(sync_engine)
    tenant_id, user_id, idempotency_id = uuid4(), uuid4(), uuid4()
    request_hash = "a" * 64
    with sync_engine.begin() as admin:
        admin.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'AI guard tenant', :slug)"),
            {"id": tenant_id, "slug": f"ai-guard-{tenant_id.hex}"},
        )
        admin.execute(
            text(
                """
                INSERT INTO users (id, tenant_id, email, password_hash, display_name)
                VALUES (:id, :tenant_id, :email, 'test-only-hash', 'AI Guard User')
                """
            ),
            {
                "id": user_id,
                "tenant_id": tenant_id,
                "email": f"{user_id}@example.test",
            },
        )
        admin.execute(
            text(
                """
                INSERT INTO idempotency_keys (id, tenant_id, key, request_hash)
                VALUES (:id, :tenant_id, :key, :request_hash)
                """
            ),
            {
                "id": idempotency_id,
                "tenant_id": tenant_id,
                "key": f"ai-guard-{tenant_id.hex}",
                "request_hash": request_hash,
            },
        )

    run_id = uuid4()
    with runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                INSERT INTO ai_agent_runs
                    (id, tenant_id, created_by, provider, model, status,
                     request_hash, idempotency_key_id)
                VALUES
                    (:id, :tenant_id, :created_by, 'ollama', 'test-model',
                     'PROCESSING', :request_hash, :idempotency_id)
                """
            ),
            {
                "id": run_id,
                "tenant_id": tenant_id,
                "created_by": user_id,
                "request_hash": request_hash,
                "idempotency_id": idempotency_id,
            },
        )

    with (
        pytest.raises(DBAPIError, match="AI runs must begin in PROCESSING state"),
        runtime_engine.begin() as runtime,
    ):
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                INSERT INTO ai_agent_runs
                    (id, tenant_id, created_by, provider, model, status,
                     request_hash, idempotency_key_id)
                VALUES
                    (:id, :tenant_id, :created_by, 'ollama', 'test-model',
                     'COMPLETED', :request_hash, :idempotency_id)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "created_by": user_id,
                "request_hash": request_hash,
                "idempotency_id": idempotency_id,
            },
        )

    with (
        pytest.raises(DBAPIError, match="AI run identity is immutable"),
        runtime_engine.begin() as runtime,
    ):
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                UPDATE ai_agent_runs SET provider = 'other'
                WHERE tenant_id = :tenant_id AND id = :id
                """
            ),
            {"tenant_id": tenant_id, "id": run_id},
        )

    with pytest.raises(DBAPIError), runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text("DELETE FROM ai_agent_runs WHERE tenant_id = :tenant_id AND id = :id"),
            {"tenant_id": tenant_id, "id": run_id},
        )


def test_audit_events_reject_update_and_truncate(sync_engine) -> None:
    tenant_id, event_id = uuid4(), uuid4()

    with sync_engine.begin() as connection:
        connection.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Audit tenant', :slug)"),
            {"id": tenant_id, "slug": f"audit-{tenant_id}"},
        )
        connection.execute(
            text(
                """
                INSERT INTO audit_events
                    (id, tenant_id, action, entity_type, entity_id, event_data)
                VALUES (:id, :tenant_id, 'created', 'test', 'one', '{}'::json)
                """
            ),
            {"id": event_id, "tenant_id": tenant_id},
        )

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(
            text("UPDATE audit_events SET action = 'changed' WHERE id = :id"),
            {"id": event_id},
        )

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(text("TRUNCATE TABLE audit_events"))


def test_audit_events_record_request_id_and_chain_per_tenant(sync_engine) -> None:
    tenant_a, tenant_b = uuid4(), uuid4()
    first_a, second_a, first_b = uuid4(), uuid4(), uuid4()

    with sync_engine.begin() as connection:
        for tenant_id in (tenant_a, tenant_b):
            connection.execute(
                text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Audit chain tenant', :slug)"),
                {"id": tenant_id, "slug": f"audit-chain-{tenant_id}"},
            )
        connection.execute(
            text(
                """
                INSERT INTO audit_events
                    (id, tenant_id, action, entity_type, entity_id, request_id, event_data)
                VALUES (:id, :tenant_id, 'first', 'test', 'one', 'req-a-1', '{}'::json)
                """
            ),
            {"id": first_a, "tenant_id": tenant_a},
        )
        connection.execute(
            text(
                """
                INSERT INTO audit_events
                    (id, tenant_id, action, entity_type, entity_id, event_data)
                VALUES (:id, :tenant_id, 'second', 'test', 'two', '{}'::json)
                """
            ),
            {"id": second_a, "tenant_id": tenant_a},
        )
        connection.execute(
            text(
                """
                INSERT INTO audit_events
                    (id, tenant_id, action, entity_type, entity_id, request_id, event_data)
                VALUES (:id, :tenant_id, 'first', 'test', 'one', 'req-b-1', '{}'::json)
                """
            ),
            {"id": first_b, "tenant_id": tenant_b},
        )
        rows = connection.execute(
            text(
                """
                SELECT id, tenant_id, request_id, chain_seq, prev_hash, event_hash
                  FROM audit_events
                 WHERE id = ANY(:ids)
                 ORDER BY tenant_id, chain_seq
                """
            ),
            {"ids": [first_a, second_a, first_b]},
        ).mappings().all()

    by_id = {row["id"]: row for row in rows}
    assert by_id[first_a]["request_id"] == "req-a-1"
    assert by_id[first_a]["chain_seq"] == 1
    assert by_id[first_a]["prev_hash"] == "0" * 64
    assert by_id[second_a]["request_id"] == "system"
    assert by_id[second_a]["chain_seq"] == 2
    assert by_id[second_a]["prev_hash"] == by_id[first_a]["event_hash"]
    assert by_id[first_b]["chain_seq"] == 1
    assert by_id[first_b]["prev_hash"] == "0" * 64
    for event_id in (first_a, second_a, first_b):
        assert len(by_id[event_id]["event_hash"]) == 64
        int(by_id[event_id]["event_hash"], 16)


def _role_exists(sync_engine, role_name: str) -> bool:
    with sync_engine.connect() as connection:
        row = connection.execute(
            text("SELECT 1 FROM pg_roles WHERE rolname = :name"),
            {"name": role_name},
        ).first()
    return row is not None


def test_ai_role_reads_only_allowed_columns(sync_engine) -> None:
    """arima_ai may only SELECT the columns granted to the two allowlisted
    AI tools: suppliers(id, tenant_id, code, name, is_active) and
    inventory_items(id, tenant_id, sku, name, base_uom, is_active).
    No column-level writes on either table; no other columns reachable.
    """
    if not _role_exists(sync_engine, "arima_ai"):
        pytest.skip("arima_ai role not present (run migration 0038 first)")
    ai_url = sync_engine.url
    from sqlalchemy import create_engine

    ai_engine = create_engine(ai_url, pool_pre_ping=True)
    try:
        # Allowed reads on both tables (zero rows for unknown tenant).
        with ai_engine.begin() as connection:
            connection.execute(text("SET LOCAL ROLE arima_ai"))
            connection.execute(
                text("SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'")
            )
            result = connection.execute(
                text(
                    "SELECT id, tenant_id, code, name, is_active FROM suppliers LIMIT 5"
                )
            )
            assert result is not None
            result = connection.execute(
                text(
                    "SELECT id, tenant_id, sku, name, base_uom, is_active "
                    "FROM inventory_items LIMIT 5"
                )
            )
            assert result is not None

        # Writes to both tables must fail independently.
        def expect_write_failure(sql: str, params: dict | None = None) -> None:
            with ai_engine.begin() as write_conn:
                write_conn.execute(text("SET LOCAL ROLE arima_ai"))
                with pytest.raises(DBAPIError):
                    write_conn.execute(text(sql), params or {})

        tenant_id = uuid4()
        expect_write_failure(
            "INSERT INTO suppliers (id, tenant_id, code, name, is_active) "
            "VALUES (:id, :tenant_id, 'TEST', 'Test Supplier', true)",
            {"id": uuid4(), "tenant_id": tenant_id},
        )
        expect_write_failure(
            "UPDATE suppliers SET name = 'Hacked' WHERE code = 'TEST'", {}
        )
        expect_write_failure("DELETE FROM suppliers WHERE code = 'TEST'", {})
        expect_write_failure(
            "INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom, is_active) "
            "VALUES (:id, :tenant_id, 'SKU-TEST', 'Test Item', 'EA', true)",
            {"id": uuid4(), "tenant_id": tenant_id},
        )
        expect_write_failure(
            "UPDATE inventory_items SET name = 'Hacked' WHERE sku = 'SKU-TEST'", {}
        )
        expect_write_failure("DELETE FROM inventory_items WHERE sku = 'SKU-TEST'", {})
    finally:
        ai_engine.dispose()


def test_ai_role_cannot_read_extra_columns(sync_engine) -> None:
    """arima_ai must not reach columns outside its two granted column sets."""
    if not _role_exists(sync_engine, "arima_ai"):
        pytest.skip("arima_ai role not present (run migration 0038 first)")
    ai_url = sync_engine.url
    from sqlalchemy import create_engine

    ai_engine = create_engine(ai_url, pool_pre_ping=True)
    try:
        # suppliers.email and suppliers.tax_identifier are not granted.
        with ai_engine.begin() as connection:
            connection.execute(text("SET LOCAL ROLE arima_ai"))
            connection.execute(
                text("SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'")
            )
            with pytest.raises(DBAPIError):
                connection.execute(
                    text("SELECT email FROM suppliers LIMIT 1")
                )
            with pytest.raises(DBAPIError):
                connection.execute(
                    text("SELECT tax_identifier FROM suppliers LIMIT 1")
                )
        # inventory_items.reorder_point is not granted.
        with ai_engine.begin() as connection:
            connection.execute(text("SET LOCAL ROLE arima_ai"))
            connection.execute(
                text("SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'")
            )
            with pytest.raises(DBAPIError):
                connection.execute(
                    text("SELECT reorder_point FROM inventory_items LIMIT 1")
                )
    finally:
        ai_engine.dispose()


def test_ai_role_cannot_access_financial_tables(sync_engine) -> None:
    """arima_ai must not read or write financial/inventory/audit/outbox tables."""
    if not _role_exists(sync_engine, "arima_ai"):
        pytest.skip("arima_ai role not present (run migration 0036 first)")
    ai_url = sync_engine.url
    from sqlalchemy import create_engine

    ai_engine = create_engine(ai_url, pool_pre_ping=True)
    try:
        protected_tables = [
            "journal_entries",
            "stock_movements",
            "stock_balances",
            "audit_events",
            "integration_outbox",
            "ai_agent_runs",
            "purchase_orders",
            "goods_receipts",
            "sales_invoices",
            "supplier_invoices",
            "budgets",
        ]

        for table in protected_tables:
            # Each (table, operation) must fail independently.
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(
                    text(
                        "SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'"
                    )
                )
                with pytest.raises(DBAPIError):
                    connection.execute(text(f"SELECT 1 FROM {table} LIMIT 1"))

        for table in protected_tables:
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(
                    text(
                        "SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'"
                    )
                )
                with pytest.raises(DBAPIError):
                    connection.execute(
                        text(f"INSERT INTO {table} (id) VALUES (:id)"),
                        {"id": uuid4()},
                    )

        for table in protected_tables:
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(
                    text(
                        "SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'"
                    )
                )
                with pytest.raises(DBAPIError):
                    connection.execute(
                        text(f"UPDATE {table} SET id = id WHERE id = :id"),
                        {"id": uuid4()},
                    )

        for table in protected_tables:
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(
                    text(
                        "SET LOCAL app.tenant_id = '00000000-0000-0000-0000-000000000000'"
                    )
                )
                with pytest.raises(DBAPIError):
                    connection.execute(
                        text(f"DELETE FROM {table} WHERE id = :id"),
                        {"id": uuid4()},
                    )
    finally:
        ai_engine.dispose()


def test_ai_role_enforces_tenant_isolation_via_rls(sync_engine) -> None:
    """arima_ai reads of suppliers and inventory_items are tenant-scoped via
    forced RLS; the same SKU/code may exist in two tenants and must not leak.
    """
    if not _role_exists(sync_engine, "arima_ai"):
        pytest.skip("arima_ai role not present (run migration 0038 first)")
    ai_url = sync_engine.url
    from sqlalchemy import create_engine

    ai_engine = create_engine(ai_url, pool_pre_ping=True)
    try:
        tenant_a, tenant_b = uuid4(), uuid4()
        supplier_a, supplier_b = uuid4(), uuid4()
        item_a, item_b = uuid4(), uuid4()

        # Seed tenants + suppliers + inventory items as admin (bypasses RLS).
        with sync_engine.begin() as admin_conn:
            admin_conn.execute(
                text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Tenant A', 'tenant-a')"),
                {"id": tenant_a},
            )
            admin_conn.execute(
                text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Tenant B', 'tenant-b')"),
                {"id": tenant_b},
            )
            admin_conn.execute(
                text(
                    "INSERT INTO suppliers (id, tenant_id, code, name, is_active) "
                    "VALUES (:id, :tenant_id, 'SUP-A', 'Supplier A', true)"
                ),
                {"id": supplier_a, "tenant_id": tenant_a},
            )
            admin_conn.execute(
                text(
                    "INSERT INTO suppliers (id, tenant_id, code, name, is_active) "
                    "VALUES (:id, :tenant_id, 'SUP-B', 'Supplier B', true)"
                ),
                {"id": supplier_b, "tenant_id": tenant_b},
            )
            admin_conn.execute(
                text(
                    "INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom, is_active) "
                    "VALUES (:id, :tenant_id, 'SKU-001', 'Tenant A Item', 'EA', true)"
                ),
                {"id": item_a, "tenant_id": tenant_a},
            )
            admin_conn.execute(
                text(
                    "INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom, is_active) "
                    "VALUES (:id, :tenant_id, 'SKU-001', 'Tenant B Item', 'EA', true)"
                ),
                {"id": item_b, "tenant_id": tenant_b},
            )

        def read_codes(role_tenant: UUID) -> list[str]:
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(text(f"SET LOCAL app.tenant_id = '{role_tenant}'"))
                return connection.execute(
                    text("SELECT code FROM suppliers ORDER BY code")
                ).scalars().all()

        def read_skus(role_tenant: UUID) -> list[str]:
            with ai_engine.begin() as connection:
                connection.execute(text("SET LOCAL ROLE arima_ai"))
                connection.execute(text(f"SET LOCAL app.tenant_id = '{role_tenant}'"))
                return connection.execute(
                    text("SELECT sku FROM inventory_items ORDER BY sku")
                ).scalars().all()

        # As arima_ai with tenant B context: only tenant B's supplier visible.
        assert read_codes(tenant_b) == ["SUP-B"]
        assert read_skus(tenant_b) == ["SKU-001"]

        # As arima_ai with tenant A context: only tenant A's supplier visible.
        assert read_codes(tenant_a) == ["SUP-A"]
        assert read_skus(tenant_a) == ["SKU-001"]

        # No tenant context: forced RLS returns zero rows on both tables.
        with ai_engine.begin() as connection:
            connection.execute(text("SET LOCAL ROLE arima_ai"))
            connection.execute(text("SET LOCAL app.tenant_id = ''"))
            assert connection.execute(text("SELECT count(*) FROM suppliers")).scalar() == 0
            assert (
                connection.execute(text("SELECT count(*) FROM inventory_items")).scalar()
                == 0
            )
    finally:
        ai_engine.dispose()
