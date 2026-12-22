#!/usr/bin/env bash
# Configure GitHub Environment deployment branch policies idempotently.
#
# Dry-run by default. With --apply, this script only:
#   1. enables custom deployment branch policies for one environment
#      (resending any existing wait-timer/reviewer settings unchanged), and
#   2. adds missing branch policies for the branches given on the command line.
#
# Secret and variable values are never read or printed. The script only
# compares expected names (EXPECTED_* env vars, plus the staging kube names)
# against the names already configured in GitHub.
set -Eeuo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/operations/configure-github-environments.sh [--apply] [--require-names] <environment> <branch> [<branch> ...]

Dry-run by default. With --apply, enables custom deployment branch policies
for the environment and adds any missing branch policies. Secret/variable
values are never read or printed; only names are compared.

Options:
  --apply          Apply branch-policy changes (default: dry-run)
  --require-names  Exit non-zero if expected secret/variable names are missing

Environment:
  GH_REPO                    owner/repo (default: detected with `gh repo view`)
  EXPECTED_SECRET_NAMES      comma-separated secret names expected in the environment
  EXPECTED_VARIABLE_NAMES    comma-separated variable names expected in the environment

Examples:
  scripts/operations/configure-github-environments.sh development feat/example-branch
  scripts/operations/configure-github-environments.sh --apply development feat/example-branch
  scripts/operations/configure-github-environments.sh --apply staging main
USAGE
}

apply=0
require_names=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --apply) apply=1 ;;
    --require-names) require_names=1 ;;
    -h|--help) usage; exit 0 ;;
    --*) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
    *) break ;;
  esac
  shift
done

if [[ $# -lt 2 ]]; then
  usage >&2
  exit 2
fi

environment=$1
shift
branches=("$@")

if [[ ! $environment =~ ^[A-Za-z0-9_.-]+$ ]]; then
  echo "Environment name must be a simple GitHub environment name: $environment" >&2
  exit 2
fi
for branch in "${branches[@]}"; do
  if [[ -z $branch || $branch =~ [[:cntrl:]] ]]; then
    echo "Invalid branch name: $branch" >&2
    exit 2
  fi
done

command -v gh >/dev/null 2>&1 || {
  echo "GitHub CLI (gh) is required." >&2
  exit 1
}

repo=${GH_REPO:-}
if [[ -z $repo ]]; then
  repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
fi

base="repos/$repo/environments/$environment"
tmp_policy="$(mktemp)"
trap 'rm -f "$tmp_policy"' EXIT

contains_name() {
  local needle=$1
  shift
  local item
  for item in "$@"; do
    [[ $item == "$needle" ]] && return 0
  done
  return 1
}

split_csv() {
  local csv=$1
  local part name
  IFS=',' read -ra parts <<< "$csv"
  for part in "${parts[@]}"; do
    name=${part//[[:space:]]/}
    [[ -n $name ]] && printf '%s\n' "$name"
  done
}

if ! state_tsv=$(gh api "$base" --jq '[(.deployment_branch_policy.custom_branch_policies // false), (.deployment_branch_policy.protected_branches // false), (if .can_admins_bypass == null then true else .can_admins_bypass end)] | @tsv'); then
  echo "Failed to fetch environment $environment in $repo." >&2
  exit 1
fi
read -r current_custom current_protected can_admins_bypass <<< "$state_tsv" || true
for value in "$current_custom" "$current_protected" "$can_admins_bypass"; do
  case "$value" in
    true|false) ;;
    *) echo "Unexpected environment policy state: $state_tsv" >&2; exit 1 ;;
  esac
done

existing_policies=()
if [[ $current_custom == "true" ]]; then
  if ! policies_output=$(gh api "$base/deployment-branch-policies" --paginate --jq '.branch_policies[]?.name'); then
    echo "Failed to list deployment branch policies for $environment in $repo." >&2
    exit 1
  fi
  if [[ -n $policies_output ]]; then
    mapfile -t existing_policies <<< "$policies_output"
  fi
fi

mode="dry-run"
[[ $apply -eq 1 ]] && mode="apply"
echo "repo=$repo environment=$environment mode=$mode"
echo "current_custom_branch_policies=$current_custom protected_branches=$current_protected can_admins_bypass=$can_admins_bypass"
if [[ ${#existing_policies[@]} -eq 0 ]]; then
  echo "existing_branch_policies: (none)"
else
  printf 'existing_branch_policies:'
  printf ' %s' "${existing_policies[@]}"
  printf '\n'
fi

if [[ $current_custom != "true" || $current_protected != "false" ]]; then
  if [[ $apply -eq 1 ]]; then
    if ! protection_json=$(gh api "$base" --jq '{wait_timer: ([.protection_rules[]? | select(has("wait_timer")) | .wait_timer][0]), prevent_self_review: ([.protection_rules[]? | select(has("prevent_self_review")) | .prevent_self_review][0]), reviewers: ([.protection_rules[]? | select(has("reviewers")) | [.reviewers[] | {type: .type, id: (.reviewer.id // .id)}]][0])} | with_entries(select(.value != null)) | @json'); then
      echo "Failed to fetch existing protection settings for $environment in $repo." >&2
      exit 1
    fi
    protection_inner=${protection_json#\{}
    protection_inner=${protection_inner%\}}
    protection_prefix=""
    if [[ -n $protection_inner ]]; then
      protection_prefix="${protection_inner},"
    fi
    printf '{"can_admins_bypass":%s,%s"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}' "$can_admins_bypass" "$protection_prefix" > "$tmp_policy"
    gh api --method PUT "$base" --input "$tmp_policy" >/dev/null
    echo "branch_policy: enabled custom deployment branch policies"
  else
    echo "branch_policy: would enable custom deployment branch policies"
  fi
fi

for branch in "${branches[@]}"; do
  if contains_name "$branch" "${existing_policies[@]+"${existing_policies[@]}"}"; then
    echo "branch $branch: already configured"
  elif [[ $apply -eq 1 ]]; then
    gh api --method POST "$base/deployment-branch-policies" -f name="$branch" >/dev/null
    existing_policies+=("$branch")
    echo "branch $branch: added"
  else
    echo "branch $branch: would add"
  fi
done

expected_secret_names=()
expected_variable_names=()
if [[ -n ${EXPECTED_SECRET_NAMES:-} ]]; then
  mapfile -t expected_secret_names < <(split_csv "$EXPECTED_SECRET_NAMES")
fi
if [[ -n ${EXPECTED_VARIABLE_NAMES:-} ]]; then
  mapfile -t expected_variable_names < <(split_csv "$EXPECTED_VARIABLE_NAMES")
fi
if [[ $environment == "staging" ]]; then
  expected_secret_names+=(KUBE_CONFIG_STAGING)
  expected_variable_names+=(STAGING_KUBE_CONTEXT)
fi

secret_names=()
variable_names=()
if ! secret_output=$(gh secret list -R "$repo" --env "$environment" | cut -f1); then
  echo "Failed to list secret names for $environment in $repo." >&2
  exit 1
fi
if ! variable_output=$(gh variable list -R "$repo" --env "$environment" | cut -f1); then
  echo "Failed to list variable names for $environment in $repo." >&2
  exit 1
fi
if [[ -n $secret_output ]]; then
  mapfile -t secret_names <<< "$secret_output"
fi
if [[ -n $variable_output ]]; then
  mapfile -t variable_names <<< "$variable_output"
fi

missing_secrets=()
missing_variables=()
for name in "${expected_secret_names[@]+"${expected_secret_names[@]}"}"; do
  contains_name "$name" "${secret_names[@]+"${secret_names[@]}"}" || missing_secrets+=("$name")
done
for name in "${expected_variable_names[@]+"${expected_variable_names[@]}"}"; do
  contains_name "$name" "${variable_names[@]+"${variable_names[@]}"}" || missing_variables+=("$name")
done

if [[ ${#missing_secrets[@]} -gt 0 ]]; then
  printf 'missing_secret_names:'
  printf ' %s' "${missing_secrets[@]}"
  printf '\n'
fi
if [[ ${#missing_variables[@]} -gt 0 ]]; then
  printf 'missing_variable_names:'
  printf ' %s' "${missing_variables[@]}"
  printf '\n'
fi

if [[ $require_names -eq 1 && ( ${#missing_secrets[@]} -gt 0 || ${#missing_variables[@]} -gt 0 ) ]]; then
  echo "Required environment secret/variable names are missing." >&2
  exit 1
fi

if [[ $apply -eq 1 ]]; then
  echo "GitHub Environment branch policies configured."
else
  echo "Dry-run complete; no changes made."
fi
