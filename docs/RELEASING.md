# Releases

Complete the [quality checks](QUALITY.md) first. Run from the repository root.

After the user approves a release, use GitHub’s signed build. Run `bash tools/release.sh <version>`, push the tag it prints, wait for the release workflow's draft, then run the printed `gh release edit --draft=false --latest` command. Never upload a local build.
