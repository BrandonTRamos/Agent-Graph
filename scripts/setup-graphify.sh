#!/usr/bin/env bash
# Run once per clone. Git shares its hooks directory across linked worktrees.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
command -v graphify >/dev/null || { echo "Install graphifyy first" >&2; exit 1; }
if git config --get core.hooksPath >/dev/null; then
  echo "Custom core.hooksPath configured. Integrate Graphify manually." >&2
  exit 1
fi
common=$(git rev-parse --git-common-dir)
hooks=$common/hooks
events=(post-checkout post-commit post-merge post-rewrite)
mkdir -p "$hooks"
template=$(mktemp)
trap 'rm -f "$template"' EXIT
cat > "$template" <<'HOOK'
#!/bin/sh
# Graphify worktree refresh
# Git runs these hooks at the root of the affected working tree.
export PATH="$PATH:$HOME/.local/bin"
if ! graphify update . </dev/null >/dev/null; then
  echo "Graphify refresh failed. Run graphify update . before querying." >&2
fi
exit 0
HOOK

for event in "${events[@]}"; do
  target=$hooks/$event
  if [[ -L $target ]] || { [[ -e $target ]] && ! cmp -s "$template" "$target"; }; then
    echo "Existing hook left untouched: $target" >&2
    exit 1
  fi
done

graphify update .
for event in "${events[@]}"; do
  target=$hooks/$event
  if [[ ! -e $target ]]; then
    (set -C; cat "$template" > "$target")
  fi
  chmod +x "$target"
done
