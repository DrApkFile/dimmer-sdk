#!/bin/sh
# Copy Raspel's compiler crate and the proof crate it depends on from a clean
# checkout of upstream gloamlabs/raspel into vendor/raspel, and record exactly
# which commit they came from.
# Usage: scripts/sync-raspel.sh /path/to/raspel-checkout
set -eu
src=${1:?usage: sync-raspel.sh RASPEL_CHECKOUT}
here=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
[ -f "$src/compiler/Cargo.toml" ] && [ -f "$src/proof/Cargo.toml" ] || { echo "not a Raspel checkout: $src" >&2; exit 2; }
if [ -n "$(git -C "$src" status --porcelain -- compiler proof)" ]; then
    echo "uncommitted changes in $src/compiler or $src/proof; commit them first" >&2
    exit 2
fi
# Remove the old copy through git (vendor/ is generated, so staged edits there
# are replaced too), so only files git tracks go. Anything
# left over is reported rather than deleted.
git -C "$here" rm -r -q -f --ignore-unmatch vendor/raspel
if [ -d "$here/vendor/raspel" ] && [ -n "$(ls -A "$here/vendor/raspel")" ]; then
    echo "untracked files remain in vendor/raspel; move them away first:" >&2
    ls -A "$here/vendor/raspel" >&2
    exit 2
fi
mkdir -p "$here/vendor/raspel"
git -C "$src" archive HEAD compiler proof | tar -x -C "$here/vendor/raspel"
git -C "$src" show HEAD:LICENSE > "$here/vendor/raspel/LICENSE"
{
    echo "upstream: https://github.com/gloamlabs/raspel (MIT, see LICENSE)"
    echo "branch: $(git -C "$src" rev-parse --abbrev-ref HEAD)"
    echo "commit: $(git -C "$src" rev-parse HEAD)"
    echo "base: $(git -C "$src" merge-base HEAD origin/main 2>/dev/null || echo unknown)"
} > "$here/vendor/raspel/UPSTREAM"
echo "vendored $(sed -n 3p "$here/vendor/raspel/UPSTREAM")"
