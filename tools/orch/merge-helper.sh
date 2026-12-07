#!/bin/bash
# Merges a finished helper's worktree into the main checkout as one staged change, ready for checks and one commit.
# Usage (from the main checkout):  bash tools/orch/merge-helper.sh <worktree path>
#
# 1. Saves the helper's work as a commit on its own branch (helpers never commit; git belongs to the orchestrator).
# 2. `git merge --squash` that branch into main: a real three-way merge from the commit the helper started on, so main's
#    newer commits merge cleanly where they don't touch the same lines.
# 3. Cargo.lock is never merged by hand: on a clash it takes main's copy and lets cargo add the helper's new packages.
# Then: read the printed file list, run clippy and the tests, and `git commit`.
set -euo pipefail
W="${1:?usage: merge-helper.sh <worktree path>}"
ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"
[ "$(git branch --show-current)" = main ] || { echo "error: the main checkout is not on main"; exit 1; }
if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "error: main has uncommitted changes; commit or clear them first"; exit 1
fi
B="$(git -C "$W" branch --show-current)"
[ -n "$B" ] || { echo "error: $W has no branch"; exit 1; }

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
echo "staged:"
git diff --cached --stat | tail -n 40
