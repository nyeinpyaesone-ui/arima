"""DB integration tests for the budget/cycle-count ACL mediators (0034).

Proves the runtime-role contract at the database level: state transitions run
through narrowly granted SECURITY DEFINER mediators, the runtime role still
cannot UPDATE the mediated tables directly, mediators are tenant-scoped, and
PUBLIC holds no EXECUTE on them. Skipped without DATABASE_URL /
RUST_DATABASE_URL per tests/conftest.py.
"""

from uuid import uuid4

import pytest
from sqlalchemy import text
from sqlalchemy.exc import DBAPIError

MEDIATOR_NAMES = (
    "arima_budget_approve",
    "arima_budget_lock",
    "arima_budget_line_encumber",
    "arima_cycle_count_start",
    "arima_cycle_count_approve",
    "arima_cycle_count_reject",
)

# (table, column known to exist) — permission denial fires before row matching,
# but column resolution happens first, so only use columns that exist.
DENIED_UPDATES = (
    ("budgets", "updated_at"),
    ("budget_lines", "encumbered_amount"),
    ("inventory_cycle_counts", "updated_at"),
    ("inventory_cycle_count_lines", "counted_quantity"),
)


def _seed(sync_engine, tenant_id, user_id):
    """Seed the minimum fixture rows as the admin role."""
    ids = {
        "budget_id": uuid4(),
        "line_id": uuid4(),
        "count_id": uuid4(),
        "reject_id": uuid4(),
    }
    account_id = uuid4()
    warehouse_id = uuid4()
    with sync_engine.begin() as admin:
        admin.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, :name, :slug)"),
            {
                "id": tenant_id,
                "name": "Mediator tenant",
                "slug": f"mediator-{tenant_id.hex}",
            },
        )
        admin.execute(
            text(
                "INSERT INTO users (id, tenant_id, email, password_hash, display_name) "
                "VALUES (:id, :tenant_id, :email, :hash, :name)"
            ),
            {
                "id": user_id,
                "tenant_id": tenant_id,
                "email": f"{tenant_id.hex}@example.invalid",
                "hash": "test-hash",
                "name": "Mediator user",
            },
        )
        admin.execute(
            text(
                "INSERT INTO budgets (id, tenant_id, budget_number, fiscal_year, created_by) "
                "VALUES (:id, :tenant_id, :number, :year, :created_by)"
            ),
            {
                "id": ids["budget_id"],
                "tenant_id": tenant_id,
                "number": f"B-{tenant_id.hex[:12]}",
                "year": 2026,
                "created_by": user_id,
            },
        )
        admin.execute(
            text(
                "INSERT INTO accounts (id, tenant_id, code, name, account_type, normal_balance) "
                "VALUES (:id, :tenant_id, :code, :name, :type, :balance)"
            ),
            {
                "id": account_id,
                "tenant_id": tenant_id,
                "code": f"6-{tenant_id.hex[:12]}",
                "name": "Test expense",
                "type": "EXPENSE",
                "balance": "DEBIT",
            },
        )
        admin.execute(
            text(
                "INSERT INTO budget_lines (id, tenant_id, budget_id, line_number, "
                "account_id, amount) "
                "VALUES (:id, :tenant_id, :budget_id, :line, :account_id, :amount)"
            ),
            {
                "id": ids["line_id"],
                "tenant_id": tenant_id,
                "budget_id": ids["budget_id"],
                "line": 1,
                "account_id": account_id,
                "amount": "1000.0000",
            },
        )
        admin.execute(
            text(
                "INSERT INTO warehouses (id, tenant_id, code, name) "
                "VALUES (:id, :tenant_id, :code, :name)"
            ),
            {
                "id": warehouse_id,
                "tenant_id": tenant_id,
                "code": f"W-{tenant_id.hex[:12]}",
                "name": "Test warehouse",
            },
        )
        # warehouse+count_date is unique per tenant; the reject row needs its own date.
        for key, count_date in (("count_id", "2026-12-21"), ("reject_id", "2026-12-22")):
            admin.execute(
                text(
                    "INSERT INTO inventory_cycle_counts "
                    "(id, tenant_id, warehouse_id, count_date, created_by) "
                    "VALUES (:id, :tenant_id, :warehouse_id, :date, :created_by)"
                ),
                {
                    "id": ids[key],
                    "tenant_id": tenant_id,
                    "warehouse_id": warehouse_id,
                    "date": count_date,
                    "created_by": user_id,
                },
            )
    return ids


def test_runtime_cannot_update_mediated_tables_directly(runtime_engine) -> None:
    tenant_id = uuid4()
    for table, column in DENIED_UPDATES:
        with pytest.raises(DBAPIError), runtime_engine.begin() as runtime:
            runtime.execute(
                text(f"UPDATE {table} SET {column} = {column} WHERE tenant_id = :tenant_id"),
                {"tenant_id": str(tenant_id)},
            )


def test_mediators_have_no_public_execute(sync_engine) -> None:
    names = list(MEDIATOR_NAMES)
    with sync_engine.connect() as connection:
        found = {
            row.proname
            for row in connection.execute(
                text("SELECT proname FROM pg_proc WHERE proname = ANY(CAST(:names AS text[]))"),
                {"names": names},
            ).all()
        }
        public_acl = connection.execute(
            text(
                """
                SELECT p.proname
                FROM pg_proc p
                CROSS JOIN LATERAL aclexplode(
                    COALESCE(p.proacl, acldefault('f', p.proowner))
                ) AS acl
                WHERE p.proname = ANY(CAST(:names AS text[]))
                  AND acl.grantee = 0
                  AND acl.privilege_type = 'EXECUTE'
                """
            ),
            {"names": names},
        ).all()
    assert found == set(MEDIATOR_NAMES)
    assert public_acl == []


def test_mediators_are_tenant_scoped_and_guard_inputs(runtime_engine) -> None:
    unknown_tenant = uuid4()
    unknown_id = uuid4()
    actor = uuid4()
    with runtime_engine.begin() as runtime:
        for call in (
            "SELECT public.arima_budget_approve(:tenant, :id, :actor)",
            "SELECT public.arima_budget_lock(:tenant, :id, :actor)",
            "SELECT public.arima_budget_line_encumber(:tenant, :id, :amount)",
            "SELECT public.arima_cycle_count_start(:tenant, :id)",
            "SELECT public.arima_cycle_count_approve(:tenant, :id, :actor)",
            "SELECT public.arima_cycle_count_reject(:tenant, :id)",
        ):
            params = {"tenant": str(unknown_tenant), "id": str(unknown_id), "actor": str(actor)}
            if ":amount" in call:
                params["amount"] = "0"
            assert runtime.execute(text(call), params).scalar_one() == 0

    with pytest.raises(DBAPIError), runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT public.arima_budget_approve(NULL, :id, :actor)"),
            {"id": str(unknown_id), "actor": str(actor)},
        )

    with pytest.raises(DBAPIError), runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT public.arima_budget_line_encumber(:tenant, :id, :amount)"),
            {
                "tenant": str(unknown_tenant),
                "id": str(unknown_id),
                "amount": "-1",
            },
        )


def test_budget_mediator_flow(sync_engine, runtime_engine) -> None:
    tenant_id = uuid4()
    user_id = uuid4()
    ids = _seed(sync_engine, tenant_id, user_id)
    params = {
        "tenant": str(tenant_id),
        "budget": str(ids["budget_id"]),
        "line": str(ids["line_id"]),
        "actor": str(user_id),
    }
    with runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant, true)"), params
        )
        approved = runtime.execute(
            text("SELECT public.arima_budget_approve(:tenant, :budget, :actor)"), params
        ).scalar_one()
        assert approved == 1
        row = runtime.execute(
            text("SELECT status, approved_by FROM budgets WHERE id = :budget"), params
        ).one()
        assert row.status == "APPROVED"
        assert str(row.approved_by) == str(user_id)

        params["amount"] = "250.5000"
        encumbered = runtime.execute(
            text("SELECT public.arima_budget_line_encumber(:tenant, :line, :amount)"),
            params,
        ).scalar_one()
        assert encumbered == 1
        balance = runtime.execute(
            text("SELECT encumbered_amount FROM budget_lines WHERE id = :line"), params
        ).scalar_one()
        assert str(balance) == "250.5000"

        # A foreign tenant's mediator call updates nothing.
        foreign = runtime.execute(
            text("SELECT public.arima_budget_lock(:tenant, :budget, :actor)"),
            {**params, "tenant": str(uuid4())},
        ).scalar_one()
        assert foreign == 0

        locked = runtime.execute(
            text("SELECT public.arima_budget_lock(:tenant, :budget, :actor)"), params
        ).scalar_one()
        assert locked == 1
        row = runtime.execute(
            text("SELECT status FROM budgets WHERE id = :budget"), params
        ).one()
        assert row.status == "LOCKED"


def test_cycle_count_mediator_flow(sync_engine, runtime_engine) -> None:
    tenant_id = uuid4()
    user_id = uuid4()
    ids = _seed(sync_engine, tenant_id, user_id)
    params = {
        "tenant": str(tenant_id),
        "count": str(ids["count_id"]),
        "reject": str(ids["reject_id"]),
        "actor": str(user_id),
    }
    with runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant, true)"), params
        )
        started = runtime.execute(
            text("SELECT public.arima_cycle_count_start(:tenant, :count)"), params
        ).scalar_one()
        assert started == 1
        status = runtime.execute(
            text("SELECT status FROM inventory_cycle_counts WHERE id = :count"), params
        ).scalar_one()
        assert status == "IN_PROGRESS"

        approved = runtime.execute(
            text("SELECT public.arima_cycle_count_approve(:tenant, :count, :actor)"),
            params,
        ).scalar_one()
        assert approved == 1
        row = runtime.execute(
            text("SELECT status, approved_by FROM inventory_cycle_counts WHERE id = :count"),
            params,
        ).one()
        assert row.status == "APPROVED"
        assert str(row.approved_by) == str(user_id)

        rejected = runtime.execute(
            text("SELECT public.arima_cycle_count_reject(:tenant, :reject)"), params
        ).scalar_one()
        assert rejected == 1
        status = runtime.execute(
            text("SELECT status FROM inventory_cycle_counts WHERE id = :reject"), params
        ).scalar_one()
        assert status == "REJECTED"