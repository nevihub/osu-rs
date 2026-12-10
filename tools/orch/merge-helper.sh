#!/bin/bash
# Merges a finished helper's worktree into the main checkout as one staged change, ready for checks and one commit.
# Usage (from the main checkout):  bash tools/orch/merge-helper.sh <worktree path> [golden path relative to reference/golden ...]
#
# 1. Saves the helper's work as a commit on its own branch (helpers never commit; git belongs to the orchestrator).
# 2. `git merge --squash` that branch into main: a real three-way merge from the commit the helper started on, so main's
#    newer commits merge cleanly where they don't touch the same lines.
# 3. Cargo.lock is never merged by hand: on a clash it takes main's copy and lets cargo add the helper's new packages.
# Then: read the printed file list, run clippy and the tests, and `git commit`.
set -euo pipefail
W="${1:?usage: merge-helper.sh <worktree path>}"
W="${W%/}"
shift
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
[ "$(git branch --show-current)" = main ] || { echo "error: the main checkout is not on main"; exit 1; }
if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "error: main has uncommitted changes; commit or clear them first"; exit 1
fi
B="$(git -C "$W" branch --show-current)"
[ -n "$B" ] || { echo "error: $W has no branch"; exit 1; }

SRC_GOLDEN="$W/reference/golden"
DST_GOLDEN="$ROOT/reference/golden"
if [ "$#" -gt 0 ] && [ ! -f "$SRC_GOLDEN/.worktree-copy.json" ]; then
  echo "error: run link-data.ps1 to isolate the worktree's oracle files before promoting them"; exit 1
fi
for rel in "$@"; do
  case "/$rel/" in
    //* | */../* | */./* | *//* | *:* | *\\* | */.worktree-copy.json/) echo "error: invalid golden path: $rel"; exit 1 ;;
  esac
  if [ ! -f "$SRC_GOLDEN/$rel" ] || ! git check-ignore -q -- "reference/golden/$rel"; then
    echo "error: expected an existing ignored golden file in the worktree: $rel"; exit 1
  fi
done

git -C "$W" add -A
if git -C "$W" diff --cached --quiet; then
  echo "note: nothing new to save in $W"
else
  git -C "$W" commit -q -m "helper work on $B"
fi

if out="$(git merge --squash "$B" 2>&1)"; then
  echo "merged cleanly"
elif [ -z "$(git diff --name-only --diff-filter=U)" ]; then
  # Not a conflict: git refused before merging (an untracked file in the way, a bad branch). Say why and stop.
  echo "error: the merge did not run:"; echo "$out" | tail -n 8; exit 1
else
  if git diff --name-only --diff-filter=U | grep -qx Cargo.lock; then
    git checkout --ours Cargo.lock
    cargo metadata --format-version 1 -q >/dev/null
    git add Cargo.lock
    echo "Cargo.lock: kept main's and let cargo add the helper's packages"
  fi
fi

left="$(git diff --name-only --diff-filter=U)"
if [ -n "$left" ]; then
  echo "CONFLICTS to fix by hand:"; echo "$left"; exit 2
fi
# Golden answers are gitignored and never committed, even when a helper's snapshot commit picked them up.
ignored="$(git diff --cached --name-only | git check-ignore --no-index --stdin || true)"
if [ -n "$ignored" ]; then
  echo "$ignored" | git rm -q --cached --pathspec-from-file=-
  echo "kept out of the commit (gitignored, left on disk): $(echo "$ignored" | wc -l) file(s)"
fi
# Promote only the captures the orchestrator named. The private fixture tree may also contain older copies of main's data.
for rel in "$@"; do
  dst="$DST_GOLDEN/$rel"
  if [ -f "$dst" ] && cmp -s "$SRC_GOLDEN/$rel" "$dst"; then
    continue
  fi
  mkdir -p "$(dirname "$dst")"
  chmod u+w "$dst" 2>/dev/null || true
  rm -f "$dst"
  cp "$SRC_GOLDEN/$rel" "$dst"
  echo "golden: $rel"
done
echo "staged:"
git diff --cached --stat | tail -n 40
