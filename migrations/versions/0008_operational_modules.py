"""Add tenant-scoped operational documents for sales, fulfillment, AR/AP, treasury and transfers."""

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision = "0008_operational_modules"
down_revision = "0007_procurement_core"
branch_labels = None
depends_on = None

TABLE = "operational_documents"

PERMISSIONS = (
    ("80000000-0000-4000-8000-000000000001", "sales.orders.read", "Read sales orders"),
    ("80000000-0000-4000-8000-000000000002", "sales.orders.create", "Create sales orders"),
    ("80000000-0000-4000-8000-000000000003", "fulfillment.shipments.read", "Read fulfillment documents"),
    ("80000000-0000-4000-8000-000000000004", "fulfillment.shipments.create", "Create fulfillment documents"),
    ("80000000-0000-4000-8000-000000000005", "sales.returns.read", "Read sales returns"),
    ("80000000-0000-4000-8000-000000000006", "sales.returns.create", "Create sales returns"),
    ("80000000-0000-4000-8000-000000000007", "finance.receivables.read", "Read receivables"),
    ("80000000-0000-4000-8000-000000000008", "finance.receivables.create", "Create receivables"),
    ("80000000-0000-4000-8000-000000000009", "finance.payables.read", "Read payables"),
    ("80000000-0000-4000-8000-000000000010", "finance.payables.create", "Create payables"),
    ("80000000-0000-4000-8000-000000000011", "treasury.documents.read", "Read treasury documents"),
    ("80000000-0000-4000-8000-000000000012", "treasury.documents.create", "Create treasury documents"),
    ("80000000-0000-4000-8000-000000000013", "inventory.transfers.read", "Read warehouse transfers"),
    ("80000000-0000-4000-8000-000000000014", "inventory.transfers.create", "Create warehouse transfers"),
)

def upgrade():
    op.create_table(
        TABLE,
        sa.Column("id", postgresql.UUID(as_uuid=True), primary_key=True),
        sa.Column("tenant_id", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("document_type", sa.String(32), nullable=False),
        sa.Column("document_number", sa.String(64), nullable=False),
        sa.Column("party_id", postgresql.UUID(as_uuid=True)),
        sa.Column("source_warehouse_id", postgresql.UUID(as_uuid=True)),
        sa.Column("target_warehouse_id", postgresql.UUID(as_uuid=True)),
        sa.Column("amount", sa.Numeric(20, 4), nullable=False, server_default="0"),
        sa.Column("currency", sa.String(3), nullable=False, server_default="MMK"),
        sa.Column("status", sa.String(16), nullable=False, server_default="DRAFT"),
        sa.Column("payload", postgresql.JSONB(astext_type=sa.Text()), nullable=False, server_default=sa.text("'{}'::jsonb")),
        sa.Column("created_by", postgresql.UUID(as_uuid=True), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False, server_default=sa.func.now()),
        sa.ForeignKeyConstraint(["tenant_id"], ["tenants.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "created_by"], ["users.tenant_id", "users.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "source_warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
        sa.ForeignKeyConstraint(["tenant_id", "target_warehouse_id"], ["warehouses.tenant_id", "warehouses.id"], ondelete="RESTRICT"),
        sa.UniqueConstraint("tenant_id", "id", name="uq_operational_documents_tenant_id"),
        sa.UniqueConstraint("tenant_id", "document_type", "document_number", name="uq_operational_documents_number"),
        sa.CheckConstraint("document_type IN ('SALES_ORDER','SHIPMENT','SALES_RETURN','RECEIVABLE','PAYABLE','TREASURY','WAREHOUSE_TRANSFER')", name="ck_operational_documents_type"),
        sa.CheckConstraint("status IN ('DRAFT','CANCELLED')", name="ck_operational_documents_status"),
        sa.CheckConstraint("amount >= 0", name="ck_operational_documents_amount"),
        sa.CheckConstraint("currency ~ '^[A-Z]{3}$'", name="ck_operational_documents_currency"),
        sa.CheckConstraint("source_warehouse_id IS NULL OR target_warehouse_id IS NULL OR source_warehouse_id <> target_warehouse_id", name="ck_operational_documents_transfer_warehouses"),
    )
    op.create_index("ix_operational_documents_tenant_type_created", TABLE, ["tenant_id", "document_type", "created_at"])
    op.execute(f"ALTER TABLE {TABLE} ENABLE ROW LEVEL SECURITY")
    op.execute(f"ALTER TABLE {TABLE} FORCE ROW LEVEL SECURITY")
    op.execute(f"""
        CREATE POLICY tenant_scope_{TABLE} ON {TABLE}
        USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
        WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    """)
    op.execute("""
        INSERT INTO permissions (id, code, description) VALUES
    """ + ",\n".join(f"('{i}', '{code}', '{desc}')" for i, code, desc in PERMISSIONS) + """
        ON CONFLICT (code) DO NOTHING
    """)

def downgrade():
    op.execute("DELETE FROM permissions WHERE code LIKE 'sales.orders.%' OR code LIKE 'fulfillment.shipments.%' OR code LIKE 'sales.returns.%' OR code LIKE 'finance.receivables.%' OR code LIKE 'finance.payables.%' OR code LIKE 'treasury.documents.%' OR code LIKE 'inventory.transfers.%'")
    op.execute(f"DROP POLICY IF EXISTS tenant_scope_{TABLE} ON {TABLE}")
    op.execute(f"ALTER TABLE {TABLE} NO FORCE ROW LEVEL SECURITY")
    op.execute(f"ALTER TABLE {TABLE} DISABLE ROW LEVEL SECURITY")
    op.drop_index("ix_operational_documents_tenant_type_created", table_name=TABLE)
    op.drop_table(TABLE)
