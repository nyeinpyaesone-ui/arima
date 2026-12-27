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


def _seed_sales_invoice(
    connection,
    tenant_id,
    created_by,
    *,
    status: str = "DRAFT",
    posted_journal_id=None,
    currency: str = "MMK",
):
    customer_id = uuid4()
    invoice_id = uuid4()
    connection.execute(
        text(
            """
            INSERT INTO customers (id, tenant_id, code, name)
            VALUES (:id, :tenant_id, :code, 'Finance customer')
            """
        ),
        {"id": customer_id, "tenant_id": tenant_id, "code": f"C-{customer_id.hex}"},
    )
    connection.execute(
        text(
            """
            INSERT INTO sales_invoices
                (id, tenant_id, customer_id, invoice_number, currency,
                 subtotal, tax_amount, total_amount, status, created_by,
                 posted_journal_id)
            VALUES
                (:id, :tenant_id, :customer_id, :invoice_number, :currency,
                 100, 0, 100, :status, :created_by, :posted_journal_id)
            """
        ),
        {
            "id": invoice_id,
            "tenant_id": tenant_id,
            "customer_id": customer_id,
            "invoice_number": f"SI-{invoice_id.hex}",
            "currency": currency,
            "status": status,
            "created_by": created_by,
            "posted_journal_id": posted_journal_id,
        },
    )
    return invoice_id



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


def test_posted_journal_lines_are_immutable_for_tenant_runtime_role(
    sync_engine, runtime_engine
) -> None:
    with sync_engine.begin() as admin:
        tenant_id, journal_id, _ = _seed_journal(admin)
        admin.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )

    with (
        pytest.raises(DBAPIError, match="posted journal lines are immutable"),
        runtime_engine.begin() as runtime,
    ):
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                UPDATE journal_lines SET debit = 101
                WHERE tenant_id = :tenant_id AND journal_id = :journal_id AND line_number = 1
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )

    with (
        pytest.raises(DBAPIError, match="posted journal lines are immutable"),
        runtime_engine.begin() as runtime,
    ):
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                DELETE FROM journal_lines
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


def test_posted_financial_document_requires_posted_journal(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, _, _ = _seed_journal(connection)
        created_by = connection.execute(
            text("SELECT id FROM users WHERE tenant_id = :tenant_id"),
            {"tenant_id": tenant_id},
        ).scalar_one()
        with (
            pytest.raises(
                DBAPIError,
                match="posted financial documents must reference a posted journal",
            ),
            connection.begin_nested(),
        ):
            _seed_sales_invoice(
                connection, tenant_id, created_by, status="POSTED"
            )


def test_financial_document_requires_journal_currency_match(sync_engine) -> None:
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
        created_by = connection.execute(
            text("SELECT id FROM users WHERE tenant_id = :tenant_id"),
            {"tenant_id": tenant_id},
        ).scalar_one()
        mismatched_invoice_id = _seed_sales_invoice(
            connection, tenant_id, created_by, currency="USD"
        )
        with (
            pytest.raises(
                DBAPIError,
                match="posted financial documents must reference a posted journal in the same currency",
            ),
            connection.begin_nested(),
        ):
            connection.execute(
                text(
                    """
                    UPDATE sales_invoices
                    SET status = 'POSTED', posted_journal_id = :journal_id
                    WHERE tenant_id = :tenant_id AND id = :invoice_id
                    """
                ),
                {
                    "tenant_id": tenant_id,
                    "invoice_id": mismatched_invoice_id,
                    "journal_id": journal_id,
                },
            )

        matching_invoice_id = _seed_sales_invoice(
            connection, tenant_id, created_by, currency="MMK"
        )
        connection.execute(
            text(
                """
                UPDATE sales_invoices
                SET status = 'POSTED', posted_journal_id = :journal_id
                WHERE tenant_id = :tenant_id AND id = :invoice_id
                """
            ),
            {
                "tenant_id": tenant_id,
                "invoice_id": matching_invoice_id,
                "journal_id": journal_id,
            },
        )


def test_financial_document_cannot_link_to_unposted_journal(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, journal_id, _ = _seed_journal(connection)
        created_by = connection.execute(
            text("SELECT id FROM users WHERE tenant_id = :tenant_id"),
            {"tenant_id": tenant_id},
        ).scalar_one()
        invoice_id = _seed_sales_invoice(connection, tenant_id, created_by)
        with (
            pytest.raises(
                DBAPIError,
                match="posted financial documents must reference a posted journal",
            ),
            connection.begin_nested(),
        ):
            connection.execute(
                text(
                    """
                    UPDATE sales_invoices
                    SET status = 'POSTED', posted_journal_id = :journal_id
                    WHERE tenant_id = :tenant_id AND id = :invoice_id
                    """
                ),
                {
                    "tenant_id": tenant_id,
                    "invoice_id": invoice_id,
                    "journal_id": journal_id,
                },
            )


def test_posted_invoice_lines_are_immutable_for_tenant_runtime_role(
    sync_engine, runtime_engine
) -> None:
    with sync_engine.begin() as admin:
        tenant_id, journal_id, _ = _seed_journal(admin)
        created_by = admin.execute(
            text("SELECT id FROM users WHERE tenant_id = :tenant_id"),
            {"tenant_id": tenant_id},
        ).scalar_one()
        invoice_id = _seed_sales_invoice(admin, tenant_id, created_by)
        item_id = uuid4()
        admin.execute(
            text(
                """
                INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom)
                VALUES (:id, :tenant_id, :sku, 'Finance item', 'EA')
                """
            ),
            {"id": item_id, "tenant_id": tenant_id, "sku": f"SKU-{item_id.hex}"},
        )
        admin.execute(
            text(
                """
                INSERT INTO sales_invoice_lines
                    (id, tenant_id, invoice_id, line_number, item_id,
                     quantity, unit_price, line_total)
                VALUES (:id, :tenant_id, :invoice_id, 1, :item_id, 1, 100, 100)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "invoice_id": invoice_id,
                "item_id": item_id,
            },
        )
        admin.execute(
            text(
                """
                UPDATE journal_entries
                SET status = 'POSTED', posted_at = now()
                WHERE tenant_id = :tenant_id AND id = :journal_id
                """
            ),
            {"tenant_id": tenant_id, "journal_id": journal_id},
        )
        admin.execute(
            text(
                """
                UPDATE sales_invoices
                SET status = 'POSTED', posted_journal_id = :journal_id
                WHERE tenant_id = :tenant_id AND id = :invoice_id
                """
            ),
            {
                "tenant_id": tenant_id,
                "invoice_id": invoice_id,
                "journal_id": journal_id,
            },
        )

    with pytest.raises(DBAPIError), runtime_engine.begin() as runtime:
        runtime.execute(
            text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
            {"tenant_id": str(tenant_id)},
        )
        runtime.execute(
            text(
                """
                UPDATE sales_invoice_lines
                SET quantity = 2, line_total = 200
                WHERE tenant_id = :tenant_id AND invoice_id = :invoice_id
                """
            ),
            {"tenant_id": tenant_id, "invoice_id": invoice_id},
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
