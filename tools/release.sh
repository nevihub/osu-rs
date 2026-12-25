#!/bin/bash
# Prepares a release. The release itself is GitHub's signed build (.github/workflows/release.yml): pushing a
# version tag builds osu-pure-setup.exe, osu-pure-portable.zip and osu-pure-linux.zip and leaves a draft release named after the tag.
# This script never pushes, tags or creates a release itself. It fetches origin/main and asserts a clean main
# that matches that fetched tip (FETCH_HEAD, never a stale local ref), sets the README release badge (line 13)
# and commits it locally, writes draft release notes to a file for editing, then STOPs and prints the commands
# to run by hand in order: push main (the badge commit), tag and push the tag, then, once the workflow's draft
# exists, publish it with the edited notes.
#
# Usage (from the main checkout):
#   bash tools/release.sh <version> [--dry-run] [--notes-file <path>]
# <version> is YYYY.MMDD.N[-beta]. The notes file defaults to release-notes-<version>.md in the repo root.
set -euo pipefail

VERSION=""
NOTES_FILE=""
DRY_RUN=0
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      ;;
    --notes-file)
      [ $# -ge 2 ] || { echo "error: --notes-file needs a path" >&2; exit 2; }
      NOTES_FILE="$2"
      shift
      ;;
    --notes-file=*)
      NOTES_FILE="${1#--notes-file=}"
      ;;
    -h | --help)
      sed -n '2,12p' "$0"
      exit 0
      ;;
    -*)
      echo "error: unknown argument: $1" >&2
      exit 2
      ;;
    *)
      [ -z "$VERSION" ] || { echo "error: a second version was given: $1" >&2; exit 2; }
      VERSION="$1"
      ;;
  esac
  shift
done

if [ -z "$VERSION" ]; then
  echo "usage: bash tools/release.sh <version> [--dry-run] [--notes-file <path>]" >&2
  exit 2
fi
if ! [[ "$VERSION" =~ ^[0-9]{4}\.[0-9]{4}\.[0-9]+(-[A-Za-z0-9]+)?$ ]]; then
  echo "error: version must be YYYY.MMDD.N[-beta], got: $VERSION" >&2
  exit 2
fi

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT" || exit 1
[ -n "$NOTES_FILE" ] || NOTES_FILE="release-notes-$VERSION.md"

# The previous release tag: the newest version tag reachable from HEAD (read-only, also resolved for --dry-run).
PREV_TAG="$(git tag --list '[0-9]*' --merged HEAD --sort=-v:refname | grep -E '^[0-9]{4}\.[0-9]{4}\.[0-9]+(-[A-Za-z0-9]+)?$' | head -n 1 || true)"
if [ -z "$PREV_TAG" ]; then
  PREV_TAG="$(git describe --tags --abbrev=0 HEAD 2>/dev/null || true)"
fi
if [ -n "$PREV_TAG" ]; then
  NOTES_CMD="git log $PREV_TAG..HEAD --format='- %s (%h)' > $NOTES_FILE"
else
  NOTES_CMD="git log HEAD --format='- %s (%h)' > $NOTES_FILE (no previous tag: all history)"
fi

# shields.io escapes a hyphen in a badge label by doubling it (2026.1209.1-beta -> 2026.1209.1--beta).
SHIELD="${VERSION//-/--}"
BADGE_LINE="  <a href=\"../../releases\"><img src=\"https://img.shields.io/badge/release-$SHIELD-e8649f\" alt=\"Release $VERSION\" /></a>"

if [ "$DRY_RUN" = 1 ]; then
  echo "[dry-run] would run: git fetch origin main (into FETCH_HEAD; fetches only, never pushes)"
  echo "[dry-run] would assert: on branch main, a clean tree (git status --porcelain empty), HEAD == fetched origin/main tip (FETCH_HEAD, not a stale local ref)"
  echo "[dry-run] would assert: tag $VERSION does not exist yet"
  echo "[dry-run] would run: sed -i '13s|.*|$BADGE_LINE|' README.md"
  echo "[dry-run] would run: git add README.md && git commit -m \"README: release badge $VERSION\""
  echo "[dry-run] would run: $NOTES_CMD"
  echo "[dry-run] would then print:"
  echo "  git push origin main"
  echo "  git tag $VERSION && git push origin $VERSION"
  echo "  gh release edit $VERSION --draft=false --latest --notes-file $NOTES_FILE"
  echo "[dry-run] nothing was run"
  exit 0
fi

[ "$(git branch --show-current)" = main ] || { echo "error: this checkout is not on main" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "error: the tree is not clean; commit or clear changes first" >&2; exit 1; }
# Compare HEAD to the actual fetched remote tip, never to a possibly stale local tracking ref.
git fetch origin main || { echo "error: failed to fetch origin/main (git fetch origin main); cannot verify local main against the fetched remote tip" >&2; exit 1; }
REMOTE_TIP="$(git rev-parse FETCH_HEAD)" || { echo "error: failed to resolve the fetched remote main tip (FETCH_HEAD)" >&2; exit 1; }
[ -n "$REMOTE_TIP" ] || { echo "error: fetched remote main tip (FETCH_HEAD) is empty" >&2; exit 1; }
[ "$(git rev-parse HEAD)" = "$REMOTE_TIP" ] || { echo "error: local main does not match fetched remote main tip $REMOTE_TIP (fetch, merge or push first)" >&2; exit 1; }
if git rev-parse -q --verify "refs/tags/$VERSION" >/dev/null; then
  echo "error: tag $VERSION already exists" >&2
  exit 1
fi

CURRENT_BADGE="$(sed -n '13p' README.md)"
case "$CURRENT_BADGE" in
  *badge/release-*) ;;
  *)
    echo "error: README.md line 13 is not the release badge: $CURRENT_BADGE" >&2
    exit 1
    ;;
esac
sed -i "13s|.*|$BADGE_LINE|" README.md
case "$(sed -n '13p' README.md)" in
  *"badge/release-$SHIELD-e8649f"*) ;;
  *)
    echo "error: the badge line was not set: $(sed -n '13p' README.md)" >&2
    exit 1
    ;;
esac
git add README.md
git commit -q -m "README: release badge $VERSION"

if [ -n "$PREV_TAG" ]; then
  git log "$PREV_TAG..HEAD" --format='- %s (%h)' >"$NOTES_FILE"
else
  git log HEAD --format='- %s (%h)' >"$NOTES_FILE"
fi

cat <<EOF

STOP. The badge is committed and the draft notes are in $NOTES_FILE (edit it first).
The release is GitHub's signed build: run these commands by hand, in order:

  1. Push the badge commit to main (this script committed it locally only; the tag must
     point at a commit that is already on origin/main):
       git push origin main

  2. Tag and push the tag (this starts .github/workflows/release.yml, which builds a draft
     release named $VERSION with osu-pure-setup.exe, osu-pure-portable.zip and osu-pure-linux.zip):
       git tag $VERSION && git push origin $VERSION

  3. Once that draft release exists, publish it with your edited notes:
       gh release edit $VERSION --draft=false --latest --notes-file $NOTES_FILE

Nothing was pushed, tagged or released by this script.
EOF
