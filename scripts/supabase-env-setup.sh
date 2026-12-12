#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_DIR="$ROOT/supabase"
ENV_FILE="$ENV_DIR/.env.local"
PROJECT_REF="gjvzghqblfkvdcedyulv"

if [[ -e "$ENV_FILE" ]]; then
  printf 'Refusing to overwrite %s. Edit it securely or move it aside first.\n' "$ENV_FILE" >&2
  exit 1
fi

mkdir -p "$ENV_DIR"
umask 077
tmp="$(mktemp "$ENV_DIR/.env.local.XXXXXX")"
cleanup() { rm -f -- "$tmp"; unset access_token db_password; }
trap cleanup EXIT

printf 'Supabase project ref: %s\n' "$PROJECT_REF"
read -r -s -p 'Supabase personal access token: ' access_token
printf '\n'
read -r -s -p 'Supabase database password: ' db_password
printf '\n'

if [[ -z "$access_token" || -z "$db_password" ]]; then
  printf 'Both credentials are required for remote migration setup. No file was installed.\n' >&2
  exit 1
fi

# Supabase CLI v3.5.0 parses single-quoted dotenv values literally. Its parser
# has no single-quote escape, so reject values that cannot be represented.
for name in access_token db_password; do
  value="${!name}"
  if [[ "$value" == *"'"* || "$value" == *$'\r'* || "$value" == *$'\n'* ]]; then
    printf 'Credential contains a character unsupported by the pinned dotenv parser; no file was installed.\n' >&2
    exit 1
  fi
done

{
  printf 'SUPABASE_PROJECT_REF=%s\n' "$PROJECT_REF"
  printf 'SUPABASE_PROJECT_ID=%s\n' "$PROJECT_REF"
  printf "SUPABASE_ACCESS_TOKEN='%s'\n" "$access_token"
  printf "SUPABASE_DB_PASSWORD='%s'\n" "$db_password"
} > "$tmp"
chmod 600 "$tmp"
mv -- "$tmp" "$ENV_FILE"
trap - EXIT
unset access_token db_password

printf 'Created %s with permissions 600. Credentials were not displayed.\n' "$ENV_FILE"
printf 'Load credentials before CLI commands: set -a; source %q; set +a\n' "$ENV_FILE"
printf 'Preview only: supabase db push --dry-run --remote=%s --password "$SUPABASE_DB_PASSWORD"\n' "$PROJECT_REF"
