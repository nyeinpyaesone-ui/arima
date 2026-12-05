"""Prevent mutation of posted invoices and settlement evidence."""

from alembic import op

revision = "0018_financial_document_immutability"
down_revision = "0017_bank_reconciliation"
branch_labels = None
depends_on = None


def upgrade():
    # Alembic defaults version_num to VARCHAR(32); this revision id exceeds 32 chars.
    # Widen before Alembic writes the new revision id after this upgrade returns.
    op.execute(
        "ALTER TABLE alembic_version ALTER COLUMN version_num TYPE VARCHAR(128)"
    )
    op.execute("""
        CREATE FUNCTION public.arima_guard_posted_financial_document()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        DECLARE v_status text;
        BEGIN
            IF TG_TABLE_NAME IN ('sales_invoices','supplier_invoices','customer_receipts','supplier_payments') THEN
                IF TG_OP <> 'INSERT' AND OLD.status = 'POSTED' THEN
                    RAISE EXCEPTION 'posted financial documents are immutable';
                END IF;
                IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
                RETURN NEW;
            END IF;
            IF TG_OP <> 'INSERT' THEN
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status FROM public.sales_invoices WHERE tenant_id=OLD.tenant_id AND id=OLD.invoice_id FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status FROM public.supplier_invoices WHERE tenant_id=OLD.tenant_id AND id=OLD.invoice_id FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status FROM public.customer_receipts WHERE tenant_id=OLD.tenant_id AND id=OLD.receipt_id FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status FROM public.supplier_payments WHERE tenant_id=OLD.tenant_id AND id=OLD.payment_id FOR UPDATE;
                    ELSE RAISE EXCEPTION 'unsupported financial child table';
                END CASE;
                IF v_status = 'POSTED' THEN RAISE EXCEPTION 'children of posted financial documents are immutable'; END IF;
            END IF;
            IF TG_OP <> 'DELETE' THEN
                v_status := NULL;
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status FROM public.sales_invoices WHERE tenant_id=NEW.tenant_id AND id=NEW.invoice_id FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status FROM public.supplier_invoices WHERE tenant_id=NEW.tenant_id AND id=NEW.invoice_id FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status FROM public.customer_receipts WHERE tenant_id=NEW.tenant_id AND id=NEW.receipt_id FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status FROM public.supplier_payments WHERE tenant_id=NEW.tenant_id AND id=NEW.payment_id FOR UPDATE;
                    ELSE RAISE EXCEPTION 'unsupported financial child table';
                END CASE;
                IF v_status = 'POSTED' THEN RAISE EXCEPTION 'cannot add children to posted financial documents'; END IF;
            END IF;
            IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
            RETURN NEW;
        END;
        $$
    """)
    for table in (
        "sales_invoices", "supplier_invoices", "customer_receipts", "supplier_payments",
        "sales_invoice_lines", "supplier_invoice_lines",
        "customer_receipt_allocations", "supplier_payment_allocations",
    ):
        op.execute(f"""
            CREATE TRIGGER {table}_posted_immutable
            BEFORE INSERT OR UPDATE OR DELETE ON public.{table}
            FOR EACH ROW EXECUTE FUNCTION public.arima_guard_posted_financial_document()
        """)


def downgrade():
    for table in (
        "supplier_payment_allocations", "customer_receipt_allocations",
        "supplier_invoice_lines", "sales_invoice_lines",
        "supplier_payments", "customer_receipts", "supplier_invoices", "sales_invoices",
    ):
        op.execute(f"DROP TRIGGER IF EXISTS {table}_posted_immutable ON public.{table}")
    op.execute("DROP FUNCTION IF EXISTS public.arima_guard_posted_financial_document()")
