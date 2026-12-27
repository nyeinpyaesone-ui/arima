from uuid import uuid4

import pytest
from sqlalchemy import text
from sqlalchemy.exc import DBAPIError


def _seed_stock(connection):
    tenant_id, user_id, warehouse_id, item_id = uuid4(), uuid4(), uuid4(), uuid4()
    connection.execute(
        text("INSERT INTO tenants (id, name, slug) VALUES (:id, 'Stock tenant', :slug)"),
        {"id": tenant_id, "slug": f"stock-{tenant_id}"},
    )
    connection.execute(
        text(
            """
            INSERT INTO users (id, tenant_id, email, password_hash, display_name)
            VALUES (:id, :tenant_id, :email, 'test-only-hash', 'Stock User')
            """
        ),
        {"id": user_id, "tenant_id": tenant_id, "email": f"{user_id}@example.test"},
    )
    connection.execute(
        text(
            """
            INSERT INTO warehouses (id, tenant_id, code, name)
            VALUES (:id, :tenant_id, 'MAIN', 'Main Warehouse')
            """
        ),
        {"id": warehouse_id, "tenant_id": tenant_id},
    )
    connection.execute(
        text(
            """
            INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom)
            VALUES (:id, :tenant_id, 'SKU-100', 'Widget', 'EA')
            """
        ),
        {"id": item_id, "tenant_id": tenant_id},
    )
    connection.execute(
        text("SELECT set_config('app.tenant_id', :tenant_id, true)"),
        {"tenant_id": str(tenant_id)},
    )
    movement_id = uuid4()
    connection.execute(
        text(
            """
            INSERT INTO stock_movements
                (id, tenant_id, warehouse_id, item_id, movement_type, direction,
                 quantity, unit_cost, created_by)
            VALUES
                (:id, :tenant_id, :warehouse_id, :item_id, 'RECEIPT', 'IN', 100, 2.50, :created_by)
            """
        ),
        {
            "id": movement_id,
            "tenant_id": tenant_id,
            "warehouse_id": warehouse_id,
            "item_id": item_id,
            "created_by": user_id,
        },
    )
    return tenant_id, user_id, warehouse_id, item_id, movement_id


def test_receipt_movement_updates_stock_balance(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, _, warehouse_id, item_id, _ = _seed_stock(connection)
        balance = connection.execute(
            text(
                """
                SELECT quantity_on_hand, quantity_reserved
                FROM stock_balances
                WHERE tenant_id = :tenant_id AND warehouse_id = :warehouse_id AND item_id = :item_id
                """
            ),
            {"tenant_id": tenant_id, "warehouse_id": warehouse_id, "item_id": item_id},
        ).one()
        assert balance.quantity_on_hand == 100
        assert balance.quantity_reserved == 0


def test_reservation_consumption_reduces_reserved_and_on_hand(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, user_id, warehouse_id, item_id, _ = _seed_stock(connection)
        reservation_id = uuid4()
        connection.execute(
            text(
                """
                INSERT INTO stock_reservations
                    (id, tenant_id, warehouse_id, item_id, reference_type,
                     reference_id, quantity, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id, 'SALES_ORDER',
                        'SO-1001-L1', 40, :created_by)
                """
            ),
            {
                "id": reservation_id,
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        connection.execute(
            text("UPDATE stock_reservations SET status = 'CONSUMED' WHERE id = :id"),
            {"id": reservation_id},
        )
        connection.execute(
            text(
                """
                INSERT INTO stock_movements
                    (id, tenant_id, warehouse_id, item_id, movement_type, direction,
                     quantity, source_type, source_id, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id,
                        'RESERVATION_CONSUMPTION', 'OUT', 40, 'SALES_ORDER', 'SO-1001', :created_by)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        balance = connection.execute(
            text(
                """
                SELECT quantity_on_hand, quantity_reserved
                FROM stock_balances
                WHERE tenant_id = :tenant_id AND warehouse_id = :warehouse_id AND item_id = :item_id
                """
            ),
            {"tenant_id": tenant_id, "warehouse_id": warehouse_id, "item_id": item_id},
        ).one()
        assert balance.quantity_on_hand == 60
        assert balance.quantity_reserved == 0


def test_released_reservation_returns_available_stock(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, user_id, warehouse_id, item_id, _ = _seed_stock(connection)
        reservation_id = uuid4()
        connection.execute(
            text(
                """
                INSERT INTO stock_reservations
                    (id, tenant_id, warehouse_id, item_id, reference_type,
                     reference_id, quantity, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id,
                        'SALES_ORDER', 'SO-1002-L1', 40, :created_by)
                """
            ),
            {
                "id": reservation_id,
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        connection.execute(
            text("UPDATE stock_reservations SET status = 'RELEASED' WHERE id = :id"),
            {"id": reservation_id},
        )
        connection.execute(
            text(
                """
                INSERT INTO stock_movements
                    (id, tenant_id, warehouse_id, item_id, movement_type, direction, quantity, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id, 'ISSUE', 'OUT', 60, :created_by)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        balance = connection.execute(
            text(
                """
                SELECT quantity_on_hand, quantity_reserved
                FROM stock_balances
                WHERE tenant_id = :tenant_id AND warehouse_id = :warehouse_id AND item_id = :item_id
                """
            ),
            {"tenant_id": tenant_id, "warehouse_id": warehouse_id, "item_id": item_id},
        ).one()
        assert balance.quantity_on_hand == 40
        assert balance.quantity_reserved == 0


def test_stock_cannot_be_issued_below_reserved_quantity(sync_engine) -> None:
    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        tenant_id, user_id, warehouse_id, item_id, _ = _seed_stock(connection)
        connection.execute(
            text(
                """
                INSERT INTO stock_reservations
                    (id, tenant_id, warehouse_id, item_id, reference_type,
                     reference_id, quantity, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id,
                        'SALES_ORDER', 'SO-1003-L1', 40, :created_by)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        connection.execute(
            text(
                """
                INSERT INTO stock_movements
                    (id, tenant_id, warehouse_id, item_id, movement_type, direction, quantity, created_by)
                VALUES (:id, :tenant_id, :warehouse_id, :item_id, 'ISSUE', 'OUT', 70, :created_by)
                """
            ),
            {
                "id": uuid4(),
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )


def test_stock_movement_ledger_is_append_only(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, _, _, _, movement_id = _seed_stock(connection)

    with pytest.raises(DBAPIError), sync_engine.begin() as connection:
        connection.execute(
            text("UPDATE stock_movements SET quantity = 999 WHERE tenant_id = :tenant_id AND id = :id"),
            {"tenant_id": tenant_id, "id": movement_id},
        )


def test_stock_balance_reconciles_with_movement_ledger(sync_engine) -> None:
    with sync_engine.begin() as connection:
        tenant_id, user_id, warehouse_id, item_id, _ = _seed_stock(connection)
        connection.execute(
            text(
                """
                INSERT INTO stock_movements
                    (id, tenant_id, warehouse_id, item_id, movement_type, direction,
                     quantity, unit_cost, created_by)
                VALUES
                    (:issue_id, :tenant_id, :warehouse_id, :item_id, 'ISSUE', 'OUT', 35, NULL, :created_by),
                    (:receipt_id, :tenant_id, :warehouse_id, :item_id, 'RECEIPT', 'IN', 12.5, 2.75, :created_by)
                """
            ),
            {
                "issue_id": uuid4(),
                "receipt_id": uuid4(),
                "tenant_id": tenant_id,
                "warehouse_id": warehouse_id,
                "item_id": item_id,
                "created_by": user_id,
            },
        )
        ledger_total = connection.execute(
            text(
                """
                SELECT SUM(CASE WHEN direction = 'IN' THEN quantity ELSE -quantity END)
                FROM stock_movements
                WHERE tenant_id = :tenant_id
                  AND warehouse_id = :warehouse_id
                  AND item_id = :item_id
                """
            ),
            {"tenant_id": tenant_id, "warehouse_id": warehouse_id, "item_id": item_id},
        ).scalar_one()
        balance_quantity = connection.execute(
            text(
                """
                SELECT quantity_on_hand
                FROM stock_balances
                WHERE tenant_id = :tenant_id
                  AND warehouse_id = :warehouse_id
                  AND item_id = :item_id
                """
            ),
            {"tenant_id": tenant_id, "warehouse_id": warehouse_id, "item_id": item_id},
        ).scalar_one()
        assert ledger_total == balance_quantity
        assert ledger_total == 77.5
