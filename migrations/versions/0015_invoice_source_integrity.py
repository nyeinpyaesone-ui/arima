"""Enforce party, currency, state and line consistency for source-linked invoices."""

from alembic import op

revision = "0015_invoice_source_integrity"
down_revision = "0014_cash_settlement_posting"
branch_labels = None
depends_on = None


def upgrade():
    op.execute(
        """
        CREATE FUNCTION arima_validate_sales_invoice_source()
        RETURNS trigger AS $$
        DECLARE
            v_customer_id uuid;
            v_currency text;
            v_status text;
        BEGIN
            IF NEW.sales_order_id IS NULL THEN
                RETURN NEW;
            END IF;

            SELECT customer_id, currency, status
            INTO v_customer_id, v_currency, v_status
            FROM sales_orders
            WHERE tenant_id = NEW.tenant_id AND id = NEW.sales_order_id
            FOR UPDATE;

            IF NOT FOUND
               OR v_customer_id IS DISTINCT FROM NEW.customer_id
               OR v_currency IS DISTINCT FROM NEW.currency
               OR v_status IS DISTINCT FROM 'CONFIRMED' THEN
                RAISE EXCEPTION 'sales invoice source order must be confirmed and match customer and currency';
            END IF;
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE FUNCTION arima_validate_supplier_invoice_source()
        RETURNS trigger AS $$
        DECLARE
            v_supplier_id uuid;
            v_currency text;
            v_status text;
        BEGIN
            IF NEW.purchase_order_id IS NULL THEN
                IF EXISTS (
                    SELECT 1 FROM supplier_invoice_lines
                    WHERE tenant_id = NEW.tenant_id
                      AND invoice_id = NEW.id
                      AND purchase_order_line_id IS NOT NULL
                ) THEN
                    RAISE EXCEPTION 'supplier invoice lines cannot reference a purchase order when the invoice has no source order';
                END IF;
                RETURN NEW;
            END IF;

            SELECT supplier_id, currency, status
            INTO v_supplier_id, v_currency, v_status
            FROM purchase_orders
            WHERE tenant_id = NEW.tenant_id AND id = NEW.purchase_order_id
            FOR UPDATE;

            IF NOT FOUND
               OR v_supplier_id IS DISTINCT FROM NEW.supplier_id
               OR v_currency IS DISTINCT FROM NEW.currency
               OR v_status NOT IN ('APPROVED', 'PARTIALLY_RECEIVED', 'RECEIVED') THEN
                RAISE EXCEPTION 'supplier invoice source order must be approved and match supplier and currency';
            END IF;

            IF EXISTS (
                SELECT 1
                FROM supplier_invoice_lines AS invoice_line
                JOIN purchase_order_lines AS order_line
                  ON order_line.tenant_id = invoice_line.tenant_id
                 AND order_line.id = invoice_line.purchase_order_line_id
                WHERE invoice_line.tenant_id = NEW.tenant_id
                  AND invoice_line.invoice_id = NEW.id
                  AND invoice_line.purchase_order_line_id IS NOT NULL
                  AND (
                      order_line.purchase_order_id IS DISTINCT FROM NEW.purchase_order_id
                      OR order_line.item_id IS DISTINCT FROM invoice_line.item_id
                  )
            ) THEN
                RAISE EXCEPTION 'supplier invoice line must match its source purchase order and item';
            END IF;
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE FUNCTION arima_validate_supplier_invoice_line_source()
        RETURNS trigger AS $$
        DECLARE
            v_invoice_order_id uuid;
            v_line_order_id uuid;
            v_line_item_id uuid;
        BEGIN
            IF NEW.purchase_order_line_id IS NULL THEN
                RETURN NEW;
            END IF;

            SELECT invoice.purchase_order_id, order_line.purchase_order_id, order_line.item_id
            INTO v_invoice_order_id, v_line_order_id, v_line_item_id
            FROM supplier_invoices AS invoice
            JOIN purchase_order_lines AS order_line
              ON order_line.tenant_id = invoice.tenant_id
             AND order_line.id = NEW.purchase_order_line_id
            WHERE invoice.tenant_id = NEW.tenant_id
              AND invoice.id = NEW.invoice_id
            FOR KEY SHARE OF invoice, order_line;

            IF NOT FOUND
               OR v_invoice_order_id IS NULL
               OR v_invoice_order_id IS DISTINCT FROM v_line_order_id
               OR v_line_item_id IS DISTINCT FROM NEW.item_id THEN
                RAISE EXCEPTION 'supplier invoice line must match its source purchase order and item';
            END IF;
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql
        """
    )
    op.execute(
        """
        CREATE TRIGGER sales_invoice_source_consistency
        BEFORE INSERT OR UPDATE OF tenant_id, customer_id, sales_order_id, currency, status
        ON sales_invoices
        FOR EACH ROW
        EXECUTE FUNCTION arima_validate_sales_invoice_source()
        """
    )
    op.execute(
        """
        CREATE TRIGGER supplier_invoice_source_consistency
        BEFORE INSERT OR UPDATE OF tenant_id, supplier_id, purchase_order_id, currency, status
        ON supplier_invoices
        FOR EACH ROW
        EXECUTE FUNCTION arima_validate_supplier_invoice_source()
        """
    )
    op.execute(
        """
        CREATE TRIGGER supplier_invoice_line_source_consistency
        BEFORE INSERT OR UPDATE OF tenant_id, invoice_id, purchase_order_line_id, item_id
        ON supplier_invoice_lines
        FOR EACH ROW
        EXECUTE FUNCTION arima_validate_supplier_invoice_line_source()
        """
    )


def downgrade():
    op.execute("DROP TRIGGER IF EXISTS supplier_invoice_line_source_consistency ON supplier_invoice_lines")
    op.execute("DROP TRIGGER IF EXISTS supplier_invoice_source_consistency ON supplier_invoices")
    op.execute("DROP TRIGGER IF EXISTS sales_invoice_source_consistency ON sales_invoices")
    op.execute("DROP FUNCTION IF EXISTS arima_validate_supplier_invoice_line_source()")
    op.execute("DROP FUNCTION IF EXISTS arima_validate_supplier_invoice_source()")
    op.execute("DROP FUNCTION IF EXISTS arima_validate_sales_invoice_source()")
