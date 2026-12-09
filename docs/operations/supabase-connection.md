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

## Local credential setup

Run `bash scripts/supabase-env-setup.sh`. It prompts without echoing and
creates `supabase/.env.local` with mode `0600`. The file is ignored by Git
and is not automatically imported into the caller's shell. It refuses to
overwrite an existing file.

The script writes credentials as single-quoted dotenv values, which the
pinned Supabase CLI v3.5.0 parser treats literally (including dollar signs,
double quotes, backslashes, spaces and `#`). Since that parser does not
support escaping a single quote inside a single-quoted value, the script
rejects credentials containing an apostrophe or line break before installing
the file. Use a generated password without apostrophes in that case.

It stores `SUPABASE_PROJECT_REF`, `SUPABASE_PROJECT_ID`,
`SUPABASE_ACCESS_TOKEN`, and `SUPABASE_DB_PASSWORD`. Use a scoped personal
access token and the database password for this project. The local file is a
convenience; prefer an OS secret store where available.

## Connect with psql

```bash
set -a
. supabase/.env.local
set +a
trap 'unset SUPABASE_ACCESS_TOKEN SUPABASE_DB_PASSWORD PGPASSWORD' EXIT
PGPASSWORD="$SUPABASE_DB_PASSWORD" psql \
  "host=aws-0-ap-southeast-1.pooler.supabase.com port=5432 dbname=postgres user=postgres.gjvzghqblfkvdcedyulv sslmode=require"
```

## Supabase CLI v3 migration workflow

Load the ignored local credentials into the current shell before running CLI
commands. The file is generated with shell-safe single-quoted values and
rejects values containing apostrophes or line breaks:

```bash
set -a
. supabase/.env.local
set +a

supabase link --project-ref "$SUPABASE_PROJECT_REF"
supabase migration list --remote="$SUPABASE_PROJECT_REF"
supabase db push --dry-run --remote="$SUPABASE_PROJECT_REF" --password "$SUPABASE_DB_PASSWORD"
```

Only after reviewing the preview and obtaining explicit release approval may
the migration be applied:

```bash
supabase db push --remote="$SUPABASE_PROJECT_REF" --password "$SUPABASE_DB_PASSWORD"
```

CLI v3 database commands target the local stack unless `--remote` is
specified. The personal access token authenticates the CLI; the database
password is passed explicitly to the remote database command. Do not use
`supabase link --password`, which is deprecated and ignored. No migration is
run by this setup script.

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
