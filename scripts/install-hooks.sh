#!/bin/bash
# Installs git hooks that rebuild dist/Novaplot.app in the background whenever `main` changes
# (commit on main, merge into main, pull). Hooks are shared by all worktrees, so they check
# the branch. Run once per clone.
set -eu
REPO=$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)
HOOKS=$(git -C "$REPO" rev-parse --git-common-dir)/hooks
mkdir -p "$HOOKS"
for hook in post-commit post-merge; do
  cat > "$HOOKS/$hook" <<'HOOK'
#!/bin/bash
# Installed by scripts/install-hooks.sh: rebuild the macOS app when main changes.
[ "$(git rev-parse --abbrev-ref HEAD 2>/dev/null)" = "main" ] || exit 0
[ "$(uname)" = "Darwin" ] || exit 0
REPO=$(git rev-parse --show-toplevel)
nohup "$REPO/scripts/macos/build-app.sh" >/dev/null 2>&1 &
exit 0
HOOK
  chmod +x "$HOOKS/$hook"
  echo "installed $HOOKS/$hook"
done
