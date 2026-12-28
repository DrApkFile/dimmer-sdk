#!/usr/bin/env bash
# Copy @dimmer/sdk into a Gloam checkout as the workspace package packages/dimmer.
# Usage: scripts/sync-gloam.sh /path/to/gloam
# Deletes nothing: a file that exists in packages/dimmer but no longer in
# packages/sdk is listed, and the script fails so a person removes it.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
gloam="${1:?path to a Gloam checkout}"
test -f "$gloam/pnpm-workspace.yaml" || { echo "not a Gloam checkout: $gloam" >&2; exit 1; }
target="$gloam/packages/dimmer"
mkdir -p "$target"
cp -R "$here/packages/sdk/src" "$here/packages/sdk/test" "$target/"
cp "$here/packages/sdk/package.json" "$here/packages/sdk/tsconfig.json" "$here/packages/sdk/tsconfig.test.json" "$target/"
if test -f "$here/packages/sdk/README.md"; then cp "$here/packages/sdk/README.md" "$target/"; fi
stale=0
for dir in src test; do
  while IFS= read -r file; do
    rel="${file#"$target/"}"
    if ! test -e "$here/packages/sdk/$rel"; then echo "stale in Gloam, remove by hand: $rel" >&2; stale=1; fi
  done < <(find "$target/$dir" -type f)
done
printf 'Synced from DrApkFile/dimmer %s by scripts/sync-gloam.sh. Edit there, not here.\n' "$(git -C "$here" rev-parse --short HEAD)" > "$target/UPSTREAM"
test "$stale" = 0
echo "synced into $target"
