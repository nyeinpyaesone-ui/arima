"""Harden existing accounting and posted-document triggers without rewriting applied revisions."""

from alembic import op

revision = "0019_fin_posting_guard"
down_revision = "0018_fin_doc_immutable"
branch_labels = None
depends_on = None


def upgrade():
    # Preserve the trigger OID while removing SECURITY DEFINER from the
    # previously applied 0006 function. Every relation is schema-qualified.
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_prevent_accounting_period_overlap()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            PERFORM 1
            FROM public.tenants
            WHERE id = NEW.tenant_id
            FOR UPDATE;

            IF NOT FOUND THEN
                RAISE EXCEPTION 'accounting period tenant does not exist';
            END IF;

            IF EXISTS (
                SELECT 1
                FROM public.accounting_periods p
                WHERE p.tenant_id = NEW.tenant_id
                  AND p.id <> NEW.id
                  AND daterange(p.starts_on, p.ends_on, '[]')
                      && daterange(NEW.starts_on, NEW.ends_on, '[]')
            ) THEN
                RAISE EXCEPTION 'accounting periods cannot overlap within a tenant';
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )

    # The 0018 trigger is already installed on all financial headers/children.
    # Replace only its function body so existing databases receive the journal
    # linkage rule while preserving the original trigger bindings and row locks.
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_posted_financial_document()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY INVOKER
        SET search_path = pg_catalog
        AS $$
        DECLARE
            v_status text;
        BEGIN
            IF TG_TABLE_NAME IN (
                'sales_invoices',
                'supplier_invoices',
                'customer_receipts',
                'supplier_payments'
            ) THEN
                IF TG_OP <> 'INSERT' AND OLD.status = 'POSTED' THEN
                    RAISE EXCEPTION 'posted financial documents are immutable';
                END IF;

                IF TG_OP <> 'DELETE' THEN
                    IF NEW.status = 'POSTED' AND NOT EXISTS (
                        SELECT 1
                        FROM public.journal_entries
                        WHERE tenant_id = NEW.tenant_id
                          AND id = NEW.posted_journal_id
                          AND status = 'POSTED'
                          AND currency = NEW.currency
                    ) THEN
                        RAISE EXCEPTION
                            'posted financial documents must reference a posted journal in the same currency';
                    END IF;
                ELSE
                    RETURN OLD;
                END IF;

                RETURN NEW;
            END IF;

            IF TG_OP <> 'INSERT' THEN
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.sales_invoices
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.invoice_id
                        FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_invoices
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.invoice_id
                        FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.customer_receipts
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.receipt_id
                        FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_payments
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.payment_id
                        FOR UPDATE;
                    ELSE
                        RAISE EXCEPTION 'unsupported financial child table';
                END CASE;

                IF v_status = 'POSTED' THEN
                    RAISE EXCEPTION 'children of posted financial documents are immutable';
                END IF;
            END IF;

            IF TG_OP <> 'DELETE' THEN
                v_status := NULL;
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.sales_invoices
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id
                        FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_invoices
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id
                        FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.customer_receipts
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.receipt_id
                        FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_payments
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.payment_id
                        FOR UPDATE;
                    ELSE
                        RAISE EXCEPTION 'unsupported financial child table';
                END CASE;

                IF v_status = 'POSTED' THEN
                    RAISE EXCEPTION 'cannot add children to posted financial documents';
                END IF;
            ELSE
                RETURN OLD;
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )


def downgrade():
    # Restore the exact pre-0019 accounting-period function behavior.
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_prevent_accounting_period_overlap()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog, public, pg_temp
        AS $$
        BEGIN
            PERFORM 1
            FROM public.tenants
            WHERE id = NEW.tenant_id
            FOR UPDATE;

            IF NOT FOUND THEN
                RAISE EXCEPTION 'accounting period tenant does not exist';
            END IF;

            IF EXISTS (
                SELECT 1
                FROM public.accounting_periods p
                WHERE p.tenant_id = NEW.tenant_id
                  AND p.id <> NEW.id
                  AND daterange(p.starts_on, p.ends_on, '[]')
                      && daterange(NEW.starts_on, NEW.ends_on, '[]')
            ) THEN
                RAISE EXCEPTION 'accounting periods cannot overlap within a tenant';
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )

    # Restore the original 0018 behavior for a deliberate rollback.
    op.execute(
        """
        CREATE OR REPLACE FUNCTION public.arima_guard_posted_financial_document()
        RETURNS trigger
        LANGUAGE plpgsql
        AS $$
        DECLARE
            v_status text;
        BEGIN
            IF TG_TABLE_NAME IN (
                'sales_invoices',
                'supplier_invoices',
                'customer_receipts',
                'supplier_payments'
            ) THEN
                IF TG_OP <> 'INSERT' AND OLD.status = 'POSTED' THEN
                    RAISE EXCEPTION 'posted financial documents are immutable';
                END IF;
                IF TG_OP = 'DELETE' THEN
                    RETURN OLD;
                END IF;
                RETURN NEW;
            END IF;

            IF TG_OP <> 'INSERT' THEN
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.sales_invoices
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.invoice_id
                        FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_invoices
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.invoice_id
                        FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.customer_receipts
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.receipt_id
                        FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_payments
                        WHERE tenant_id = OLD.tenant_id AND id = OLD.payment_id
                        FOR UPDATE;
                    ELSE
                        RAISE EXCEPTION 'unsupported financial child table';
                END CASE;

                IF v_status = 'POSTED' THEN
                    RAISE EXCEPTION 'children of posted financial documents are immutable';
                END IF;
            END IF;

            IF TG_OP <> 'DELETE' THEN
                v_status := NULL;
                CASE TG_TABLE_NAME
                    WHEN 'sales_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.sales_invoices
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id
                        FOR UPDATE;
                    WHEN 'supplier_invoice_lines' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_invoices
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id
                        FOR UPDATE;
                    WHEN 'customer_receipt_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.customer_receipts
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.receipt_id
                        FOR UPDATE;
                    WHEN 'supplier_payment_allocations' THEN
                        SELECT status INTO v_status
                        FROM public.supplier_payments
                        WHERE tenant_id = NEW.tenant_id AND id = NEW.payment_id
                        FOR UPDATE;
                    ELSE
                        RAISE EXCEPTION 'unsupported financial child table';
                END CASE;

                IF v_status = 'POSTED' THEN
                    RAISE EXCEPTION 'cannot add children to posted financial documents';
                END IF;
            ELSE
                RETURN OLD;
            END IF;

            RETURN NEW;
        END;
        $$
        """
    )
