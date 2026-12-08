# Supabase database connection

## Project

- Project: `arima`
- Project reference: `gjvzghqblfkvdcedyulv`
- Region: `ap-southeast-1`
- Connection: shared pooler
- Host: `aws-0-ap-southeast-1.pooler.supabase.com`
- Port: `5432`
- Database: `postgres`
- User: `postgres.gjvzghqblfkvdcedyulv`
- TLS: required (`sslmode=require`)

## Connect with psql

The password is intentionally not stored in this repository. Read it without
echoing it, then pass it only to the psql process:

```bash
read -rsp "Supabase database password: " SUPABASE_DB_PASSWORD
printf '\\n'
PGPASSWORD="$SUPABASE_DB_PASSWORD" psql \
  "host=aws-0-ap-southeast-1.pooler.supabase.com port=5432 dbname=postgres user=postgres.gjvzghqblfkvdcedyulv sslmode=require"
unset SUPABASE_DB_PASSWORD
```

Do not paste the password into chat, commit it, put it in `.env.example`,
print it in logs, or expose it to frontend code. For automation, use protected
GitHub Actions secrets and grant them only to a reviewed deployment job.

## Keep database responsibilities separate

- `DATABASE_URL` and `RUST_DATABASE_URL` remain ARIMA application runtime
  connections. Do not silently replace them with the Supabase administrative
  connection.
- `MIGRATION_DATABASE_URL` remains the ARIMA Alembic schema-migration
  connection.
- `SUPABASE_DB_*` variables describe the Supabase project connection for
  controlled Supabase-specific administration and inspection.
- Supabase-specific SQL migrations remain under `supabase/migrations/`.
  ARIMA business-schema migrations remain under the existing Alembic
  `migrations/` lineage. Do not create competing histories or move the
  business schema without an explicit architecture decision.

The supplied port 5432 is the shared-pooler endpoint. Do not change it to
6543 or assume transaction-pooler semantics; use the exact connection mode
shown by the Supabase dashboard for the intended workload. Use a direct or
session-capable connection for operations that require session state.

## Supabase CLI and Agent Skills

The repository's CLI qualification workflow installs a pinned Supabase CLI
version using the official `supabase/setup-cli` GitHub Action. It performs
local CLI/configuration checks only; it does not authenticate to or modify the
remote project.

For local agent tooling, the optional Supabase Agent Skills package can be
installed from the repository root:

```bash
npx skills add supabase/agent-skills
```

Review any generated files before committing them.

## Remote migration safeguards

A future remote deployment job must use protected
`SUPABASE_ACCESS_TOKEN` and `SUPABASE_DB_PASSWORD` secrets, link explicitly
to project reference `gjvzghqblfkvdcedyulv`, inspect the pending migration
list, and require staging qualification and release approval before
`supabase db push`. No remote deploy credentials or automatic production
migration are configured by this change.
