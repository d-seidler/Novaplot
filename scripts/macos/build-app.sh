#!/bin/bash
# Builds dist/Novaplot.app from the current `main` commit (release build, ad-hoc signed).
#
# Runs in its own worktree (.worktrees/app, detached at main), so uncommitted work in the main
# checkout is never included and the build does not lock the main target directory. Started in
# the background by the git hooks (scripts/install-hooks.sh); can also be run by hand.
# Concurrent triggers are coalesced: a running build picks up newer commits before it finishes.
set -u
# Git hooks export GIT_DIR, GIT_INDEX_FILE, … for the triggering checkout; they would redirect
# the git commands below.
unset $(git rev-parse --local-env-vars)
REPO=$(git -C "$(dirname "$0")/../.." rev-parse --show-toplevel)
WT="$REPO/.worktrees/app"
DIST="$REPO/dist"
LOCK="$DIST/.build.lock"
PENDING="$DIST/.build.pending"
LOG="$DIST/build.log"
mkdir -p "$DIST"

touch "$PENDING"
if ! mkdir "$LOCK" 2>/dev/null; then
  # Another build is running; it will see the pending flag and build again.
  exit 0
fi
trap 'rmdir "$LOCK" 2>/dev/null' EXIT

notify() { osascript -e "display notification \"$1\" with title \"Novaplot build\"" >/dev/null 2>&1 || true; }

while [ -e "$PENDING" ]; do
  rm -f "$PENDING"
  {
    echo "=== $(date '+%Y-%m-%d %H:%M:%S') building main"
    if [ ! -d "$WT" ]; then
      git -C "$REPO" worktree add --detach "$WT" main
    fi
    git -C "$WT" checkout --detach --quiet main
    COMMIT=$(git -C "$WT" rev-parse --short HEAD)
    VERSION=$(grep -m1 '^version' "$WT/Cargo.toml" | sed 's/.*"\(.*\)".*/\1/')
    echo "commit $COMMIT, version $VERSION"

    # The commit goes into the app (About, bug reports).
    if ! (cd "$WT" && NOVAPLOT_GIT_COMMIT="$(git rev-parse --short HEAD)" cargo build --release --locked -p novaplot); then
      echo "BUILD FAILED"
      notify "Build of $COMMIT failed (see dist/build.log)"
      continue
    fi

    TMP="$DIST/.Novaplot.app.tmp"
    rm -rf "$TMP"
    mkdir -p "$TMP/Contents/MacOS" "$TMP/Contents/Resources"
    cp "$WT/target/release/novaplot" "$TMP/Contents/MacOS/novaplot"
    [ -f "$REPO/scripts/macos/Novaplot.icns" ] && cp "$REPO/scripts/macos/Novaplot.icns" "$TMP/Contents/Resources/Novaplot.icns"
    sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD@/$COMMIT/g" "$REPO/scripts/macos/Info.plist" > "$TMP/Contents/Info.plist"
    codesign --force --deep --sign - "$TMP" >/dev/null 2>&1 || echo "warning: ad-hoc signing failed"

    # Swap in atomically, so an open app or Finder never sees a half-written bundle.
    rm -rf "$DIST/Novaplot.app.old"
    [ -d "$DIST/Novaplot.app" ] && mv "$DIST/Novaplot.app" "$DIST/Novaplot.app.old"
    mv "$TMP" "$DIST/Novaplot.app"
    rm -rf "$DIST/Novaplot.app.old"
    echo "built dist/Novaplot.app ($VERSION, $COMMIT)"
    notify "Novaplot $VERSION ($COMMIT) is ready in dist/"
  } >> "$LOG" 2>&1
done
