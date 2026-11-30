"""Add tenant-scoped stock control and reservation ledger."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0005_inventory_core"
down_revision = "0004_finance_core"
branch_labels = None
depends_on = None

INVENTORY_TABLES = (
    "warehouses",
    "inventory_items",
    "stock_balances",
    "stock_movements",
    "stock_reservations",
)


def upgrade():
    op.create_table(
        "warehouses",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(160), nullable=False),
        sa.Column("location", sa.String(255), nullable=False, server_default=""),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_warehouses_tenant_id"),
        sa.UniqueConstraint("tenant_id", "code", name="uq_warehouses_tenant_code"),
    )
    op.create_index("ix_warehouses_tenant_active", "warehouses", ["tenant_id", "is_active"])

    op.create_table(
        "inventory_items",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("sku", sa.String(64), nullable=False),
        sa.Column("name", sa.String(160), nullable=False),
        sa.Column("base_uom", sa.String(12), nullable=False),
        sa.Column("reorder_point", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("safety_stock", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_inventory_items_tenant_id"),
        sa.UniqueConstraint("tenant_id", "sku", name="uq_inventory_items_tenant_sku"),
        sa.CheckConstraint("reorder_point >= 0", name="ck_inventory_items_reorder_point"),
        sa.CheckConstraint("safety_stock >= 0", name="ck_inventory_items_safety_stock"),
    )
    op.create_index(
        "ix_inventory_items_tenant_active", "inventory_items", ["tenant_id", "is_active"]
    )

    op.create_table(
        "stock_balances",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity_on_hand", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("quantity_reserved", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(
            ["tenant_id", "warehouse_id"],
            ["warehouses.tenant_id", "warehouses.id"],
            ondelete="RESTRICT",
            name="fk_stock_balances_tenant_warehouse",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "item_id"],
            ["inventory_items.tenant_id", "inventory_items.id"],
            ondelete="RESTRICT",
            name="fk_stock_balances_tenant_item",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_stock_balances_tenant_id"),
        sa.UniqueConstraint(
            "tenant_id", "warehouse_id", "item_id", name="uq_stock_balances_warehouse_item"
        ),
        sa.CheckConstraint("quantity_on_hand >= 0", name="ck_stock_balances_on_hand"),
        sa.CheckConstraint(
            "quantity_reserved >= 0 AND quantity_reserved <= quantity_on_hand",
            name="ck_stock_balances_reserved",
        ),
    )

    op.create_table(
        "stock_movements",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("movement_type", sa.String(32), nullable=False),
        sa.Column("direction", sa.String(3), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_cost", sa.Numeric(20, 4), nullable=True),
        sa.Column("source_type", sa.String(40), nullable=True),
        sa.Column("source_id", sa.String(120), nullable=True),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("occurred_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(
            ["tenant_id", "warehouse_id"],
            ["warehouses.tenant_id", "warehouses.id"],
            ondelete="RESTRICT",
            name="fk_stock_movements_tenant_warehouse",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "item_id"],
            ["inventory_items.tenant_id", "inventory_items.id"],
            ondelete="RESTRICT",
            name="fk_stock_movements_tenant_item",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "created_by"],
            ["users.tenant_id", "users.id"],
            ondelete="RESTRICT",
            name="fk_stock_movements_tenant_creator",
        ),
        sa.CheckConstraint("quantity > 0", name="ck_stock_movements_quantity"),
        sa.CheckConstraint("direction IN ('IN', 'OUT')", name="ck_stock_movements_direction"),
        sa.CheckConstraint(
            "movement_type IN ('RECEIPT', 'ISSUE', 'ADJUSTMENT_IN', "
            "'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION')",
            name="ck_stock_movements_type",
        ),
        sa.CheckConstraint(
            "(movement_type IN ('RECEIPT', 'ADJUSTMENT_IN') AND direction = 'IN') OR "
            "(movement_type IN ('ISSUE', 'ADJUSTMENT_OUT', 'RESERVATION_CONSUMPTION') "
            "AND direction = 'OUT')",
            name="ck_stock_movements_direction_type",
        ),
        sa.CheckConstraint(
            "unit_cost IS NULL OR unit_cost >= 0",
            name="ck_stock_movements_unit_cost",
        ),
    )
    op.create_index(
        "ix_stock_movements_tenant_item_time",
        "stock_movements",
        ["tenant_id", "item_id", "occurred_at"],
    )

    op.create_table(
        "stock_reservations",
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("reference_type", sa.String(40), nullable=False),
        sa.Column("reference_id", sa.String(120), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="ACTIVE"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(
            ["tenant_id", "warehouse_id"],
            ["warehouses.tenant_id", "warehouses.id"],
            ondelete="RESTRICT",
            name="fk_stock_reservations_tenant_warehouse",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "item_id"],
            ["inventory_items.tenant_id", "inventory_items.id"],
            ondelete="RESTRICT",
            name="fk_stock_reservations_tenant_item",
        ),
        sa.ForeignKeyConstraint(
            ["tenant_id", "created_by"],
            ["users.tenant_id", "users.id"],
            ondelete="RESTRICT",
            name="fk_stock_reservations_tenant_creator",
        ),
        sa.UniqueConstraint("tenant_id", "id", name="uq_stock_reservations_tenant_id"),
        sa.UniqueConstraint(
            "tenant_id", "reference_type", "reference_id", "warehouse_id", "item_id",
            name="uq_stock_reservations_reference_item",
        ),
        sa.CheckConstraint("quantity > 0", name="ck_stock_reservations_quantity"),
        sa.CheckConstraint(
            "status IN ('ACTIVE', 'RELEASED', 'CONSUMED')",
            name="ck_stock_reservations_status",
        ),
    )

    for table in INVENTORY_TABLES:
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(
            f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (
                tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            WITH CHECK (
                tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
            )
            """
        )

    op.execute(
        """
        CREATE FUNCTION arima_apply_stock_movement()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, pg_temp
        AS $$
        DECLARE
            v_context_tenant uuid;
            v_delta numeric;
            v_balance_id uuid;
        BEGIN
            v_context_tenant := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
            IF v_context_tenant IS NULL OR v_context_tenant <> NEW.tenant_id THEN
                RAISE EXCEPTION 'stock movement tenant context mismatch';
            END IF;

            v_delta := CASE WHEN NEW.direction = 'IN' THEN NEW.quantity ELSE -NEW.quantity END;
            IF v_delta > 0 THEN
                INSERT INTO public.stock_balances
                    (id, tenant_id, warehouse_id, item_id, quantity_on_hand, quantity_reserved)
                VALUES
                    (gen_random_uuid(), NEW.tenant_id, NEW.warehouse_id, NEW.item_id, v_delta, 0)
                ON CONFLICT (tenant_id, warehouse_id, item_id) DO NOTHING
                RETURNING id INTO v_balance_id;

                IF FOUND THEN
                    RETURN NEW;
                END IF;
            END IF;

            UPDATE public.stock_balances
            SET quantity_on_hand = quantity_on_hand + v_delta,
                updated_at = now()
            WHERE tenant_id = NEW.tenant_id
              AND warehouse_id = NEW.warehouse_id
              AND item_id = NEW.item_id;

            IF NOT FOUND THEN
                RAISE EXCEPTION 'stock balance does not exist for outbound movement';
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER stock_movement_apply_balance
        AFTER INSERT ON stock_movements
        FOR EACH ROW
        EXECUTE FUNCTION arima_apply_stock_movement()
        """
    )

    op.execute(
        """
        CREATE FUNCTION arima_reject_stock_movement_mutation()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        BEGIN
            RAISE EXCEPTION 'stock movements are append-only';
            RETURN NULL;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER stock_movements_immutable
        BEFORE UPDATE OR DELETE ON stock_movements
        FOR EACH ROW
        EXECUTE FUNCTION arima_reject_stock_movement_mutation()
        """
    )
    op.execute(
        """
        CREATE TRIGGER stock_movements_no_truncate
        BEFORE TRUNCATE ON stock_movements
        FOR EACH STATEMENT
        EXECUTE FUNCTION arima_reject_stock_movement_mutation()
        """
    )

    op.execute(
        """
        CREATE FUNCTION arima_apply_stock_reservation()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, pg_temp
        AS $$
        DECLARE
            v_context_tenant uuid;
            v_tenant_id uuid;
            v_warehouse_id uuid;
            v_item_id uuid;
            v_delta numeric := 0;
        BEGIN
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'stock reservations cannot be deleted; release or consume them';
            ELSIF TG_OP = 'INSERT' THEN
                v_tenant_id := NEW.tenant_id;
                v_warehouse_id := NEW.warehouse_id;
                v_item_id := NEW.item_id;
                IF NEW.status <> 'ACTIVE' THEN
                    RAISE EXCEPTION 'new stock reservations must be ACTIVE';
                END IF;
                v_delta := NEW.quantity;
            ELSE
                IF NEW.id <> OLD.id
                   OR NEW.tenant_id <> OLD.tenant_id
                   OR NEW.warehouse_id <> OLD.warehouse_id
                   OR NEW.item_id <> OLD.item_id
                   OR NEW.reference_type <> OLD.reference_type
                   OR NEW.reference_id <> OLD.reference_id
                   OR NEW.quantity <> OLD.quantity
                   OR NEW.created_by <> OLD.created_by
                   OR NEW.created_at <> OLD.created_at THEN
                    RAISE EXCEPTION 'stock reservation details are immutable';
                END IF;
                v_tenant_id := OLD.tenant_id;
                v_warehouse_id := OLD.warehouse_id;
                v_item_id := OLD.item_id;

                IF OLD.status = NEW.status THEN
                    RETURN NEW;
                ELSIF OLD.status = 'ACTIVE' AND NEW.status IN ('RELEASED', 'CONSUMED') THEN
                    v_delta := -OLD.quantity;
                ELSE
                    RAISE EXCEPTION 'invalid stock reservation status transition';
                END IF;
            END IF;

            v_context_tenant := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
            IF v_context_tenant IS NULL OR v_context_tenant <> v_tenant_id THEN
                RAISE EXCEPTION 'stock reservation tenant context mismatch';
            END IF;

            UPDATE public.stock_balances
            SET quantity_reserved = quantity_reserved + v_delta,
                updated_at = now()
            WHERE tenant_id = v_tenant_id
              AND warehouse_id = v_warehouse_id
              AND item_id = v_item_id;

            IF NOT FOUND THEN
                RAISE EXCEPTION 'stock balance does not exist for reservation';
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE TRIGGER stock_reservations_apply_balance
        BEFORE INSERT OR UPDATE OR DELETE ON stock_reservations
        FOR EACH ROW
        EXECUTE FUNCTION arima_apply_stock_reservation()
        """
    )

    op.execute(
        """
        INSERT INTO permissions (id, code, description) VALUES
        ('60000000-0000-4000-8000-000000000001', 'inventory.warehouses.read', 'Read warehouses'),
        ('60000000-0000-4000-8000-000000000002', 'inventory.warehouses.create', 'Create warehouses'),
        ('60000000-0000-4000-8000-000000000003', 'inventory.items.read', 'Read inventory items'),
        ('60000000-0000-4000-8000-000000000004', 'inventory.items.create', 'Create inventory items'),
        ('60000000-0000-4000-8000-000000000005', 'inventory.stock.read', 'Read stock balances'),
        ('60000000-0000-4000-8000-000000000006', 'inventory.stock.receive', 'Receive stock'),
        ('60000000-0000-4000-8000-000000000007', 'inventory.stock.issue', 'Issue stock'),
        ('60000000-0000-4000-8000-000000000008', 'inventory.stock.reserve', 'Reserve stock'),
        ('60000000-0000-4000-8000-000000000009', 'inventory.stock.release', 'Release stock reservations'),
        ('60000000-0000-4000-8000-000000000010', 'inventory.stock.consume', 'Consume stock reservations')
        ON CONFLICT (code) DO NOTHING
        """
    )


def downgrade():
    op.execute(
        """
        DELETE FROM permissions
        WHERE code IN (
            'inventory.warehouses.read',
            'inventory.warehouses.create',
            'inventory.items.read',
            'inventory.items.create',
            'inventory.stock.read',
            'inventory.stock.receive',
            'inventory.stock.issue',
            'inventory.stock.reserve',
            'inventory.stock.release',
            'inventory.stock.consume'
        )
        """
    )

    op.execute("DROP TRIGGER IF EXISTS stock_reservations_apply_balance ON stock_reservations")
    op.execute("DROP FUNCTION IF EXISTS arima_apply_stock_reservation()")
    op.execute("DROP TRIGGER IF EXISTS stock_movements_no_truncate ON stock_movements")
    op.execute("DROP TRIGGER IF EXISTS stock_movements_immutable ON stock_movements")
    op.execute("DROP FUNCTION IF EXISTS arima_reject_stock_movement_mutation()")
    op.execute("DROP TRIGGER IF EXISTS stock_movement_apply_balance ON stock_movements")
    op.execute("DROP FUNCTION IF EXISTS arima_apply_stock_movement()")

    for table in INVENTORY_TABLES:
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.execute(f"ALTER TABLE {table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} DISABLE ROW LEVEL SECURITY")

    op.drop_table("stock_reservations")
    op.drop_index("ix_stock_movements_tenant_item_time", table_name="stock_movements")
    op.drop_table("stock_movements")
    op.drop_table("stock_balances")
    op.drop_index("ix_inventory_items_tenant_active", table_name="inventory_items")
    op.drop_table("inventory_items")
    op.drop_index("ix_warehouses_tenant_active", table_name="warehouses")
    op.drop_table("warehouses")
