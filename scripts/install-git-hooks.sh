#!/usr/bin/env bash
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  echo "Usage: bash scripts/install-git-hooks.sh [install|uninstall]"
}

action="${1:-install}"
case "$action" in
  install|uninstall) ;;
  -h|--help|help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
[[ "$#" -le 1 ]] || { usage >&2; exit 2; }

configured_hooks_dir="$(git config --path --get core.hooksPath || true)"
if [[ -n "$configured_hooks_dir" ]]; then
  if [[ "$configured_hooks_dir" = /* ]]; then
    hooks_dir="$configured_hooks_dir"
  else
    hooks_dir="$ROOT_DIR/$configured_hooks_dir"
  fi
else
  hooks_dir="$(git rev-parse --git-path hooks)"
fi
mkdir -p "$hooks_dir"

for hook in pre-commit commit-msg; do
  source_file="$ROOT_DIR/.githooks/$hook"
  target_file="$hooks_dir/$hook"
  marker="# ARIMA managed hook: $hook"

  if [[ "$action" == "install" ]]; then
    if [[ -e "$target_file" ]] && ! grep -Fq "$marker" "$target_file"; then
      echo "Refusing to overwrite existing custom hook: $target_file" >&2
      exit 1
    fi
    cat > "$target_file" <<EOF
#!/usr/bin/env bash
$marker
exec bash "$source_file" "\$@"
EOF
    chmod 700 "$target_file"
    echo "Installed $hook"
  else
    if [[ -e "$target_file" ]]; then
      if grep -Fq "$marker" "$target_file"; then
        rm -- "$target_file"
        echo "Removed $hook"
      else
        echo "Preserved non-ARIMA hook: $target_file"
      fi
    else
      echo "Not installed: $hook"
    fi
  fi
done

echo "ARIMA Git hooks $action complete."
