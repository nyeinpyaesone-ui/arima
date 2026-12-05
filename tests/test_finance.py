from datetime import date
from uuid import uuid4

import pytest
from sqlalchemy import text
from sqlalchemy.exc import DBAPIError


def _seed_journal(connection, *, balanced: bool = True, period_status: str = "OPEN", inactive_account: bool = False):
    tenant_id, user_id, period_id = uuid4(), uuid4(), uuid4()
    debit_account_id, credit_account_id, journal_id = uuid4(), uuid4(), uuid4()
    connection.execute(
        text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Finance tenant', :slug)"),
        {"id": tenant_id, "slug": f"finance-{tenant_id}"},
    )
    connection.execute(
        text(
            """
            INSERT INTO users (id, tenant_id, email, password_hash, display_name)
            VALUES (:id, :tenant_id, :email, 'test-only-hash', 'Finance User')
            """
        ),
        {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
    )
    connection.execute(
        text(
            """
            INSERT INTO accounting_periods
                (id, tenant_id, name, starts_on, ends_on, status)
            VALUES (:id, :tenant_id, 'FY2026', :starts_on, :ends_on, :status)
            """
        ),
        {
            "id": period_id,
            "tenant_id": tenant_id,
            "starts_on": date(2026, 1, 1),
            "ends_on": date(2026, 12, 31),
            "status": period_status,
        },
    )
    connection.execute(
        text(
            """
            INSERT INTO accounts
                (id, tenant_id, code, name, account_type, normal_balance, is_active)
            VALUES
                (:debit_id, :tenant_id, '1000', 'Cash', 'ASSET', 'DEBIT', :debit_active),
                (:credit_id, :tenant_id, '3000', 'Capital', 'EQUITY', 'CREDIT', true)
            """
        ),
        {
            "debit_id": debit_account_id,
            "credit_id": credit_account_id,
            "tenant_id": tenant_id,
            "debit_active": not inactive_account,
        },
    )
    connection.execute(
        text(
            """
            INSERT INTO journal_entries
                (id, tenant_id, period_id, created_by, journal_number,
                 effective_date, description, currency, status)
            VALUES
                (:id, :tenant_id, :period_id, :created_by, :journal_number,
                 :effective_date, 'Opening capital', 'MMK', 'DRAFT')
            """
        ),
        {
            "id": journal_id,
            "tenant_id": tenant_id,
            "period_id": period_id,
            "created_by": user_id,
            "journal_number": f"JV-{journal_id}",
            "effective_date": date(2026, 11, 30),
        },
    )
    connection.execute(
        text(
            """
            INSERT INTO journal_lines
                (id, tenant_id, journal_id, account_id, line_number, debit, credit)
            VALUES
                (:debit_line, :tenant_id, :journal_id, :debit_account, 1, 100, 0),
                (:credit_line, :tenant_id, :journal_id, :credit_account, 2, 0, :credit)
            """
        ),
        {
            "debit_line": uuid4(),
            "credit_line": uuid4(),
            "tenant_id": tenant_id,
            "journal_id": journal_id,
            "debit_account": debit_account_id,
            "credit_account": credit_account_id,
            "credit": 100 if balanced else 99,
        },
    )
    return tenant_id, journal_id, debit_account_id


def test_balanced_journal_posts(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection)
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )


def test_unbalanced_journal_cannot_post(sync_engine) -> None:
    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection, balanced=False)
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )


def test_closed_period_cannot_post(sync_engine) -> None:
    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection, period_status="CLOSED")
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )


def test_inactive_account_cannot_be_used_for_posting(sync_engine) -> None:
    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection, inactive_account=True)
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )


def test_posted_journal_lines_are_immutable(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection)
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(
            text(
                """
                UPDATE journal_lines SET debit = 101
                WHERE tenant_id = :tenant_id AND journal_id = :journal_id AND line_number = 1
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )


def test_cannot_add_lines_to_posted_journal(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, journal_id, debit_account_id = _seed_journal(connection)
        connection.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(
            text(
                """
                INSERT INTO journal_lines
                    (id, tenant_id, journal_id, account_id, line_number, debit, credit)
                VALUES (:id, :tenant_id, :journal_id, :account_id, 3, 1, 0)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "journal_id": journal_id,
                "account_id": debit_account_id,
            },
        )


def test_financial_trigger_functions_are_invoker_scoped(sync_engine) -> None:
    with sync_engine.connect() as connection:
        rows = connection.execute(
            text(
                """
                SELECT p.proname, p.prosecdef,
                       coalesce(array_to_string(p.proconfig, ','), '') AS function_config
                FROM pg_proc p
                JOIN pg_namespace n ON n.oid = p.pronamespace
                WHERE n.nspname = 'public'
                  AND p.proname IN (
                      'arima_prevent_accounting_period_overlap',
                      'arima_guard_posted_financial_document'
                  )
                ORDER BY p.proname
                """
            )
        ).all()

    assert {row.proname for row in rows} == {
        "arima_prevent_accounting_period_overlap",
        "arima_guard_posted_financial_document",
    }
    for row in rows:
        assert row.prosecdef is False
        assert "search_path=pg_catalog" in row.function_config

def test_accounting_period_trigger_runs_under_tenant_scoped_runtime_role(
    sync_engine, runtime_engine
) -> None:
    tenant_id = uuid4()
    with sync_engine.begin() as admin:
        admin.execute(
            text("INSERT INTO tenants (id, name, slug) VALUES (:id, :name, :slug)"),
            {
                "id": tenant_id,
                "name": "Runtime tenant",
                "slug": f"runtime-{tenant_id.hex}",
            },
        )

    with runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                INSERT INTO accounting_periods
                    (id, tenant_id, name, starts_on, ends_on, status)
                VALUES
                    (:id, :tenant_id, 'FY-2026', '2026-01-01', '2026-12-31', 'OPEN')
                """
            ),
            {"id": uuid4(), "tenant_id": tenant_id},
        )
