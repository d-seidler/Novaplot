#!/bin/sh
# Arguments are supplied separately by the running app.
set -eu
pid=$1 target=$2 archive=$3 old=$4 os=$5 action=$6
while [ "$pid" -ne 0 ] && kill -0 "$pid" 2>/dev/null; do sleep 1; done
backup=$target.previous
stage=$(mktemp -d "$(dirname "$target")/.novaplot-update.XXXXXXXX")
# Keep the displaced installation if even the recovery move fails.
trap 'if [ ! -e "$stage/replaced" ]; then rm -rf "$stage"; fi' EXIT

if [ "$action" = restore ]; then
    [ -e "$backup" ]
    mv "$target" "$stage/replaced"
    if ! mv "$backup" "$target"; then mv "$stage/replaced" "$target"; exit 1; fi
    rm -rf "$stage/replaced"
    set --
else
    [ ! -e "$backup" ]
    if [ "$os" = macos ]; then
        ditto -x -k "$archive" "$stage"
        new=$stage/Novaplot.app
        test -x "$new/Contents/MacOS/novaplot"
        if xattr -lr "$new" | grep -q 'com.apple.quarantine:'; then
            xattr -dr com.apple.quarantine "$new"
        fi
    else
        tar -xzf "$archive" -C "$stage" novaplot
        new=$stage/novaplot
        test -x "$new"
    fi
    mv "$target" "$backup"
    if ! mv "$new" "$target"; then mv "$backup" "$target"; exit 1; fi
    set -- --updated-from "$old"
fi

if [ "$os" = macos ]; then
    set -- open -n "$target" --args "$@"
else
    set -- "$target" "$@"
fi

if [ "$pid" -eq 0 ]; then
    printf '%s\n' "$@"
elif [ "$os" = macos ]; then
    "$@"
else
    "$@" </dev/null >/dev/null 2>&1 &
fi
