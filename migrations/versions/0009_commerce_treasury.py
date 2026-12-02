"""Add normalized customer, sales, settlement, treasury and stock-control tables."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0009_commerce_treasury"
down_revision = "0008_operational_modules"
branch_labels = None
depends_on = None

TABLES = (
    "customers", "sales_orders", "sales_order_lines", "sales_invoices",
    "customer_receipts", "customer_receipt_allocations",
    "supplier_invoices", "supplier_payments", "supplier_payment_allocations",
    "bank_accounts", "bank_statement_lines", "stock_transfers",
    "stock_adjustments", "stock_transfer_lines", "stock_adjustment_lines", "sales_invoice_lines", "supplier_invoice_lines", "bank_reconciliations", "bank_reconciliation_lines", "branch_warehouses", "branches", "units_of_measure", "item_uom_conversions",
)

PERMISSIONS = (
    ("90000000-0000-4000-8000-000000000001", "crm.customers.read", "Read customers"),
    ("90000000-0000-4000-8000-000000000002", "crm.customers.create", "Create customers"),
    ("90000000-0000-4000-8000-000000000003", "sales.orders.read", "Read sales orders"),
    ("90000000-0000-4000-8000-000000000004", "sales.orders.create", "Create sales orders"),
    ("90000000-0000-4000-8000-000000000005", "sales.invoices.read", "Read sales invoices"),
    ("90000000-0000-4000-8000-000000000006", "sales.invoices.create", "Create sales invoices"),
    ("90000000-0000-4000-8000-000000000007", "finance.customer_receipts.read", "Read customer receipts"),
    ("90000000-0000-4000-8000-000000000008", "finance.customer_receipts.create", "Create customer receipts"),
    ("90000000-0000-4000-8000-000000000009", "finance.supplier_invoices.read", "Read supplier invoices"),
    ("90000000-0000-4000-8000-000000000010", "finance.supplier_invoices.create", "Create supplier invoices"),
    ("90000000-0000-4000-8000-000000000011", "finance.supplier_payments.read", "Read supplier payments"),
    ("90000000-0000-4000-8000-000000000012", "finance.supplier_payments.create", "Create supplier payments"),
    ("90000000-0000-4000-8000-000000000013", "treasury.bank_accounts.read", "Read bank accounts"),
    ("90000000-0000-4000-8000-000000000014", "treasury.bank_accounts.create", "Create bank accounts"),
    ("90000000-0000-4000-8000-000000000015", "treasury.bank_statements.read", "Read bank statement lines"),
    ("90000000-0000-4000-8000-000000000016", "treasury.bank_statements.create", "Import bank statement lines"),
    ("90000000-0000-4000-8000-000000000017", "inventory.transfers.read", "Read stock transfers"),
    ("90000000-0000-4000-8000-000000000018", "inventory.transfers.create", "Create stock transfers"),
    ("90000000-0000-4000-8000-000000000019", "inventory.adjustments.read", "Read stock adjustments"),
    ("90000000-0000-4000-8000-000000000020", "inventory.adjustments.create", "Create stock adjustments"),
    ("90000000-0000-4000-8000-000000000021", "organization.branches.read", "Read branches"),
    ("90000000-0000-4000-8000-000000000022", "organization.branches.create", "Create branches"),
    ("90000000-0000-4000-8000-000000000023", "inventory.uom.read", "Read units of measure"),
    ("90000000-0000-4000-8000-000000000024", "inventory.uom.create", "Manage units of measure"),
)

def _tenant_table(name, *columns, constraints=()):
    op.create_table(
        name,
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        *columns,
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name=f"uq_{name}_tenant_id"),
        *constraints,
    )

def upgrade():
    _tenant_table(
        "customers",
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(180), nullable=False),
        sa.Column("email", sa.String(254)),
        sa.Column("phone", sa.String(40)),
        sa.Column("tax_identifier", sa.String(80)),
        sa.Column("credit_limit", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.UniqueConstraint("tenant_id", "code", name="uq_customers_tenant_code"),
            sa.CheckConstraint("credit_limit >= 0", name="ck_customers_credit_limit"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_customers_currency"),
        ),
    )
    op.create_index("ix_customers_tenant_active", "customers", ["tenant_id", "is_active", "code"])

    _tenant_table(
        "sales_orders",
        sa.Column("customer_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("order_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("notes", sa.String(1000), nullable=False, server_default=""),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "customer_id"], ["customers.tenant_id", "customers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "order_number", name="uq_sales_orders_tenant_number"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_sales_orders_currency"),
            sa.CheckConstraint("status IN ('DRAFT','CONFIRMED','CANCELLED')", name="ck_sales_orders_status"),
        ),
    )
    op.create_index("ix_sales_orders_tenant_customer_created", "sales_orders", ["tenant_id", "customer_id", "created_at"])

    _tenant_table(
        "sales_order_lines",
        sa.Column("sales_order_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.Column("discount_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "sales_order_id"], ["sales_orders.tenant_id", "sales_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "sales_order_id", "line_number", name="uq_sales_order_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0 AND unit_price >= 0 AND discount_amount >= 0 AND discount_amount <= quantity * unit_price", name="ck_sales_order_lines_amounts"),
        ),
    )

    _tenant_table(
        "sales_invoices",
        sa.Column("customer_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("sales_order_id", postgresql.UUID(as_uuid=True)),
        sa.Column("invoice_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("subtotal", sa.Numeric(20, 4), nullable=False),
        sa.Column("tax_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("total_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("due_date", sa.Date()),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "customer_id"], ["customers.tenant_id", "customers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "sales_order_id"], ["sales_orders.tenant_id", "sales_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "invoice_number", name="uq_sales_invoices_tenant_number"),
            sa.CheckConstraint("subtotal >= 0 AND tax_amount >= 0 AND total_amount = subtotal + tax_amount", name="ck_sales_invoices_total"),
            sa.CheckConstraint("status IN ('DRAFT','POSTED','VOID')", name="ck_sales_invoices_status"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_sales_invoices_currency"),
        ),
    )

    _tenant_table(
        "customer_receipts",
        sa.Column("customer_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("receipt_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("received_on", sa.Date(), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "customer_id"], ["customers.tenant_id", "customers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "receipt_number", name="uq_customer_receipts_number"),
            sa.CheckConstraint("amount > 0 AND status IN ('DRAFT','POSTED','VOID')", name="ck_customer_receipts_amount_status"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_customer_receipts_currency"),
        ),
    )
    _tenant_table(
        "customer_receipt_allocations",
        sa.Column("receipt_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "receipt_id"], ["customer_receipts.tenant_id", "customer_receipts.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "invoice_id"], ["sales_invoices.tenant_id", "sales_invoices.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "receipt_id", "invoice_id", name="uq_customer_receipt_invoice"),
            sa.CheckConstraint("amount > 0", name="ck_customer_receipt_allocation_amount"),
        ),
    )

    _tenant_table(
        "supplier_invoices",
        sa.Column("supplier_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("purchase_order_id", postgresql.UUID(as_uuid=True)),
        sa.Column("invoice_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("subtotal", sa.Numeric(20, 4), nullable=False),
        sa.Column("tax_amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("total_amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("due_date", sa.Date()),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "supplier_id"], ["suppliers.tenant_id", "suppliers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "purchase_order_id"], ["purchase_orders.tenant_id", "purchase_orders.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "invoice_number", name="uq_supplier_invoices_number"),
            sa.CheckConstraint("subtotal >= 0 AND tax_amount >= 0 AND total_amount = subtotal + tax_amount", name="ck_supplier_invoices_total"),
            sa.CheckConstraint("status IN ('DRAFT','POSTED','VOID')", name="ck_supplier_invoices_status"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_supplier_invoices_currency"),
        ),
    )
    _tenant_table(
        "supplier_payments",
        sa.Column("supplier_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("payment_number", sa.String(48), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("paid_on", sa.Date(), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "supplier_id"], ["suppliers.tenant_id", "suppliers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "payment_number", name="uq_supplier_payments_number"),
            sa.CheckConstraint("amount > 0 AND status IN ('DRAFT','POSTED','VOID')", name="ck_supplier_payments_amount_status"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_supplier_payments_currency"),
        ),
    )
    _tenant_table(
        "supplier_payment_allocations",
        sa.Column("payment_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "payment_id"], ["supplier_payments.tenant_id", "supplier_payments.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "invoice_id"], ["supplier_invoices.tenant_id", "supplier_invoices.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "payment_id", "invoice_id", name="uq_supplier_payment_invoice"),
            sa.CheckConstraint("amount > 0", name="ck_supplier_payment_allocation_amount"),
        ),
    )

    _tenant_table(
        "bank_accounts",
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(160), nullable=False),
        sa.Column("bank_name", sa.String(120), nullable=False),
        sa.Column("account_reference", sa.String(120), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.UniqueConstraint("tenant_id", "code", name="uq_bank_accounts_code"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_bank_accounts_currency"),
        ),
    )
    _tenant_table(
        "bank_statement_lines",
        sa.Column("bank_account_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("external_reference", sa.String(120), nullable=False),
        sa.Column("transaction_date", sa.Date(), nullable=False),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False),
        sa.Column("currency", sa.String(3), nullable=False),
        sa.Column("reconciled", sa.Boolean(), nullable=False, server_default=sa.false()),
        sa.Column("imported_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "bank_account_id"], ["bank_accounts.tenant_id", "bank_accounts.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "bank_account_id", "external_reference", name="uq_bank_statement_external_ref"),
            sa.CheckConstraint("amount <> 0", name="ck_bank_statement_nonzero"),
            sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_bank_statement_currency"),
        ),
    )

    _tenant_table(
        "stock_transfers",
        sa.Column("transfer_number", sa.String(48), nullable=False),
        sa.Column("source_warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("target_warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "source_warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "target_warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "transfer_number", name="uq_stock_transfers_number"),
            sa.CheckConstraint("source_warehouse_id <> target_warehouse_id", name="ck_stock_transfers_distinct_warehouses"),
            sa.CheckConstraint("status IN ('DRAFT','POSTED','CANCELLED')", name="ck_stock_transfers_status"),
        ),
    )
    _tenant_table(
        "stock_adjustments",
        sa.Column("adjustment_number", sa.String(48), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("reason", sa.String(255), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "adjustment_number", name="uq_stock_adjustments_number"),
            sa.CheckConstraint("status IN ('DRAFT','POSTED','CANCELLED')", name="ck_stock_adjustments_status"),
        ),
    )

    _tenant_table(
        "stock_transfer_lines",
        sa.Column("transfer_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "transfer_id"], ["stock_transfers.tenant_id", "stock_transfers.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "transfer_id", "line_number", name="uq_stock_transfer_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0", name="ck_stock_transfer_lines_quantity"),
        ),
    )
    _tenant_table(
        "stock_adjustment_lines",
        sa.Column("adjustment_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("direction", sa.String(3), nullable=False),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_cost", sa.Numeric(20, 4)),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "adjustment_id"], ["stock_adjustments.tenant_id", "stock_adjustments.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "adjustment_id", "line_number", name="uq_stock_adjustment_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0", name="ck_stock_adjustment_lines_quantity"),
            sa.CheckConstraint("direction IN ('IN','OUT') AND (unit_cost IS NULL OR unit_cost >= 0)", name="ck_stock_adjustment_lines_direction_cost"),
        ),
    )

    _tenant_table(
        "sales_invoice_lines",
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.Column("line_total", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "invoice_id"], ["sales_invoices.tenant_id", "sales_invoices.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "invoice_id", "line_number", name="uq_sales_invoice_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0 AND unit_price >= 0 AND line_total = quantity * unit_price", name="ck_sales_invoice_line_amount"),
        ),
    )
    _tenant_table(
        "supplier_invoice_lines",
        sa.Column("invoice_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("line_number", sa.Integer(), nullable=False),
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("purchase_order_line_id", postgresql.UUID(as_uuid=True)),
        sa.Column("description", sa.String(255), nullable=False, server_default=""),
        sa.Column("quantity", sa.Numeric(20, 4), nullable=False),
        sa.Column("unit_price", sa.Numeric(20, 4), nullable=False),
        sa.Column("line_total", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "invoice_id"], ["supplier_invoices.tenant_id", "supplier_invoices.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "purchase_order_line_id"], ["purchase_order_lines.tenant_id", "purchase_order_lines.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "invoice_id", "line_number", name="uq_supplier_invoice_lines_number"),
            sa.CheckConstraint("line_number > 0 AND quantity > 0 AND unit_price >= 0 AND line_total = quantity * unit_price", name="ck_supplier_invoice_line_amount"),
        ),
    )
    _tenant_table(
        "bank_reconciliations",
        sa.Column("bank_account_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("statement_start", sa.Date(), nullable=False),
        sa.Column("statement_end", sa.Date(), nullable=False),
        sa.Column("opening_balance", sa.Numeric(20, 4), nullable=False),
        sa.Column("closing_balance", sa.Numeric(20, 4), nullable=False),
        sa.Column("status", sa.String(12), nullable=False, server_default="DRAFT"),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "bank_account_id"], ["bank_accounts.tenant_id", "bank_accounts.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
            sa.CheckConstraint("statement_start <= statement_end AND status IN ('DRAFT','COMPLETED')", name="ck_bank_reconciliation_period_status"),
        ),
    )
    _tenant_table(
        "bank_reconciliation_lines",
        sa.Column("reconciliation_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("statement_line_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("matched_amount", sa.Numeric(20, 4), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "reconciliation_id"], ["bank_reconciliations.tenant_id", "bank_reconciliations.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "statement_line_id"], ["bank_statement_lines.tenant_id", "bank_statement_lines.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "reconciliation_id", "statement_line_id", name="uq_bank_reconciliation_statement_line"),
            sa.CheckConstraint("matched_amount <> 0", name="ck_bank_reconciliation_matched_amount"),
        ),
    )
    _tenant_table(
        "branches",
        sa.Column("code", sa.String(40), nullable=False),
        sa.Column("name", sa.String(160), nullable=False),
        sa.Column("address", sa.String(255), nullable=False, server_default=""),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        constraints=(sa.UniqueConstraint("tenant_id", "code", name="uq_branches_code"),),
    )

    _tenant_table(
        "branch_warehouses",
        sa.Column("branch_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("warehouse_id", postgresql.UUID(as_uuid=True), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "branch_id"], ["branches.tenant_id", "branches.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "branch_id", "warehouse_id", name="uq_branch_warehouse"),
            sa.UniqueConstraint("tenant_id", "warehouse_id", name="uq_warehouse_branch_assignment"),
        ),
    )
    _tenant_table(
        "units_of_measure",
        sa.Column("code", sa.String(12), nullable=False),
        sa.Column("name", sa.String(80), nullable=False),
        sa.Column("dimension", sa.String(24), nullable=False),
        sa.Column("is_active", sa.Boolean(), nullable=False, server_default=sa.true()),
        constraints=(
            sa.UniqueConstraint("tenant_id", "code", name="uq_uom_code"),
            sa.CheckConstraint("dimension IN ('COUNT','MASS','VOLUME','LENGTH','AREA','TIME')", name="ck_uom_dimension"),
        ),
    )
    _tenant_table(
        "item_uom_conversions",
        sa.Column("item_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("from_uom_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("to_uom_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("factor", sa.Numeric(20, 8), nullable=False),
        constraints=(
            sa.ForeignKeyConstraint(["tenant_id", "item_id"], ["inventory_items.tenant_id", "inventory_items.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "from_uom_id"], ["units_of_measure.tenant_id", "units_of_measure.id"], ondelete="RESTRICT"),
            sa.ForeignKeyConstraint(["tenant_id", "to_uom_id"], ["units_of_measure.tenant_id", "units_of_measure.id"], ondelete="RESTRICT"),
            sa.UniqueConstraint("tenant_id", "item_id", "from_uom_id", "to_uom_id", name="uq_item_uom_conversion"),
            sa.CheckConstraint("from_uom_id <> to_uom_id AND factor > 0", name="ck_item_uom_conversion_factor"),
        ),
    )

    for table in TABLES:
        op.create_index(f"ix_{table}_tenant", table, ["tenant_id"])
        op.execute(f"ALTER TABLE {table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE {table} FORCE ROW LEVEL SECURITY")
        op.execute(f"""
            CREATE POLICY tenant_scope_{table} ON {table}
            USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        """)

    op.execute("INSERT INTO permissions (id,code,description) VALUES " + ", ".join(
        f"('{id}','{code}','{description}')" for id, code, description in PERMISSIONS
    ) + " ON CONFLICT (code) DO NOTHING")

def downgrade():
    op.execute("DELETE FROM permissions WHERE code LIKE 'crm.customers.%' OR code LIKE 'sales.invoices.%' OR code LIKE 'finance.customer_receipts.%' OR code LIKE 'finance.supplier_invoices.%' OR code LIKE 'finance.supplier_payments.%' OR code LIKE 'treasury.bank_accounts.%' OR code LIKE 'treasury.bank_statements.%' OR code LIKE 'inventory.adjustments.%' OR code LIKE 'organization.branches.%' OR code LIKE 'inventory.uom.%'")
    for table in reversed(TABLES):
        op.execute(f"DROP POLICY IF EXISTS tenant_scope_{table} ON {table}")
        op.drop_index(f"ix_{table}_tenant", table_name=table)
        op.drop_table(table)
