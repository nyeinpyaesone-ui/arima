"""Prevent overlapping accounting periods within a tenant.

Tenant row locking serializes concurrent period creation without requiring
btree_gist or changing existing period data.
"""

from alembic import op

revision = "0006_accounting_period_overlap"
down_revision = "0005_inventory_core"
branch_labels = None
depends_on = None


def upgrade():
    op.execute(
        """
        DO $$
        BEGIN
            IF EXISTS (
                SELECT 1
                FROM accounting_periods a
                JOIN accounting_periods b
                  ON b.tenant_id = a.tenant_id
                 AND b.id > a.id
                 AND daterange(a.starts_on, a.ends_on, '[]')
                     && daterange(b.starts_on, b.ends_on, '[]')
            ) THEN
                RAISE EXCEPTION
                    'existing accounting periods overlap; resolve data before migration';
            END IF;
        END;
        $$
        """
    )
    op.execute(
        """
        CREATE FUNCTION public.arima_prevent_accounting_period_overlap()
        RETURNS trigger
        LANGUAGE plpgsql
        SECURITY DEFINER
        SET search_path = pg_catalog
        AS $$
        BEGIN
            -- Serialize period writes per tenant, including concurrent inserts.
            PERFORM 1 FROM public.tenants WHERE id = NEW.tenant_id FOR UPDATE;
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
    op.execute(
        """
        CREATE TRIGGER accounting_periods_no_overlap
        BEFORE INSERT OR UPDATE OF tenant_id, starts_on, ends_on
        ON public.accounting_periods
        FOR EACH ROW
        EXECUTE FUNCTION public.arima_prevent_accounting_period_overlap()
        """
    )


def downgrade():
    op.execute(
        "DROP TRIGGER IF EXISTS accounting_periods_no_overlap ON public.accounting_periods"
    )
    op.execute(
        "DROP FUNCTION IF EXISTS public.arima_prevent_accounting_period_overlap()"
    )
