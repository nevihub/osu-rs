#!/usr/bin/env python3
"""Extract (lookup, English fallback) pairs from lazer's Localisation *Strings.cs files.

Usage: python -I tools/lazer-oracle/scripts/make_language_keys.py
Writes tools/lazer-oracle/scripts/language-keys.txt, one `lookup<TAB>fallback` per line,
for the namespaces the settings panel and song select draw (see CLASSES). The oracle's
`language-strings` command resolves each lookup in every language; the Rust table is
generated from that by make_language_data.py. Run from anywhere; paths are repo-relative
to this file. Prints one summary line.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[3]
LOC = ROOT / "reference/upstream/osu/osu.Game/Localisation"
OUT = pathlib.Path(__file__).with_name("language-keys.txt")

CLASSES = [
    "GeneralSettingsStrings.cs",
    "SettingsStrings.cs",
    "SkinSettingsStrings.cs",
    "InputSettingsStrings.cs",
    "MouseSettingsStrings.cs",
    "BindingSettingsStrings.cs",
    "UserInterfaceStrings.cs",
    "GameplaySettingsStrings.cs",
    "AudioSettingsStrings.cs",
    "GraphicsSettingsStrings.cs",
    "LayoutSettingsStrings.cs",
    "RulesetSettingsStrings.cs",
    "CommonStrings.cs",
    "GlobalActionKeyBindingStrings.cs",
    "SongSelectStrings.cs",
    "BeatmapCarouselFilterGroupingStrings.cs",
    "CollectionsStrings.cs",
    "BeatmapLeaderboardWedgeStrings.cs",
]

# TranslatableString(getKey(@"key"), @"fallback" ...) with verbatim or regular strings.
ENTRY = re.compile(
    r'TranslatableString\(\s*getKey\(\s*[@$"]*"(?P<key>(?:[^"\\]|\\.)*)"\s*\)\s*,\s*(?P<fb>@?"(?:[^"]|"")*")',
    re.S,
)
PREFIX = re.compile(r'private\s+const\s+string\s+prefix\s*=\s*@?"(?P<prefix>[^"]*)"')
VERBATIM = re.compile(r'@"(?P<body>(?:[^"]|"")*)"')


def unquote(token: str) -> str:
    if token.startswith('@"'):
        return token[2:-1].replace('""', '"')
    return token[1:-1].encode().decode("unicode_escape")


def main() -> int:
    rows = []
    seen = {}
    unparsed = 0
    for name in CLASSES:
        text = (LOC / name).read_text(encoding="utf-8")
        m = PREFIX.search(text)
        if not m:
            print(f"no prefix in {name}", file=sys.stderr)
            return 1
        prefix = m.group("prefix")
        found = 0
        for hit in ENTRY.finditer(text):
            fb = unquote(hit.group("fb"))
            key = hit.group("key")
            lookup = f"{prefix}:{key}"
            found += 1
            if lookup in seen and seen[lookup] != fb:
                print(f"conflicting fallback for {lookup}", file=sys.stderr)
                return 1
            seen[lookup] = fb
            rows.append((lookup, fb))
        total = text.count("TranslatableString(getKey")
        unparsed += total - found
        print(f"{name}: {found}/{total}")
    rows.sort()
    OUT.write_text("".join(f"{k}\t{v}\n" for k, v in rows), encoding="utf-8")
    print(f"wrote {len(rows)} keys to {OUT} (unparsed {unparsed})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
