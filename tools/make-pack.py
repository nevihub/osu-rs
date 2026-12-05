"""Builds a portable osu-rs folder for a PC without lazer.

    python tools/make-pack.py <out-dir> <exe> [--sets N] [--words "song words" ...]

Copies the exe, the runtime .assets folders, and a small library: the N newest sets of the lazer index (default 20)
plus every set matching each --words, with their files copied out of lazer's store (read-only) into
<out>/reference/library/files. Both indexes in the pack use the relative root "files". Only the selected skin is
copied. Nothing is written to the lazer data folder.
"""

import argparse
import json
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ASSET_DIRS = ["fonts", "lazer", "lazer-classic", "stable-skin"]


def store_path(root: Path, h: str) -> Path:
    return root / h[0] / h[0:2] / h


def copy_hashes(hashes, src_root: Path, dst_root: Path, missing: list) -> int:
    """Copies the files; hashes absent from the source store are appended to `missing`."""
    total = 0
    for h in sorted(hashes):
        src, dst = store_path(src_root, h), store_path(dst_root, h)
        if dst.exists():
            continue
        if not src.is_file():
            missing.append(h)
            continue
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dst)
        total += src.stat().st_size
    return total


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("exe")
    ap.add_argument("--sets", type=int, default=20)
    ap.add_argument("--words", action="append", default=[])
    ap.add_argument("--allow-missing", action="store_true", help="build the pack even when files are missing in the lazer store")
    a = ap.parse_args()

    out = Path(a.out)
    lib_in = ROOT / "reference" / "library"
    lib_out = out / "reference" / "library"
    files_out = lib_out / "files"
    lib_out.mkdir(parents=True, exist_ok=True)

    index = json.loads((lib_in / "index.json").read_text(encoding="utf-8"))
    src_root = Path(index["files_root"])
    sets = index["sets"]
    chosen = sorted(sets, key=lambda s: s.get("date_added_ms") or 0, reverse=True)[: a.sets]
    for w in a.words:
        words = w.lower().split()
        for s in sets:
            text = " ".join([s["title"], s["artist"], s["creator"]] + [d["difficulty_name"] for d in s["difficulties"]]).lower()
            if all(x in text for x in words) and s not in chosen:
                chosen.append(s)
    md5s = {d["md5"] for s in chosen for d in s["difficulties"]}
    missing: list = []
    size = copy_hashes({h for s in chosen for h in s["files"].values()}, src_root, files_out, missing)
    if missing:
        shown = ", ".join(missing[:5]) + (", ..." if len(missing) > 5 else "")
        print(f"{len(missing)} file(s) missing in the lazer store (first: {shown})", file=sys.stderr)
        if not a.allow_missing:
            sys.exit("error: the pack would be incomplete; use --allow-missing to build it anyway")
    index.update(files_root="files", sets=chosen, set_count=len(chosen),
                 difficulty_count=sum(len(s["difficulties"]) for s in chosen),
                 collections=[{"name": c["name"], "md5s": [m for m in c["md5s"] if m in md5s]} for c in index.get("collections", [])])
    (lib_out / "index.json").write_text(json.dumps(index), encoding="utf-8")

    skins = json.loads((lib_in / "skins.json").read_text(encoding="utf-8"))
    sel = [s for s in skins["skins"] if s["id"] == skins.get("selected_skin_id")]
    size += copy_hashes({h for s in sel for h in s["files"].values()}, Path(skins["files_root"]), files_out)
    skins.update(files_root="files", skins=sel)
    (lib_out / "skins.json").write_text(json.dumps(skins), encoding="utf-8")

    offsets = lib_in / "offsets.json"
    if offsets.is_file():
        shutil.copyfile(offsets, lib_out / "offsets.json")

    for d in ASSET_DIRS:
        src = ROOT / ".assets" / d
        if src.is_dir():
            shutil.copytree(src, out / ".assets" / d, dirs_exist_ok=True)
    shutil.copyfile(a.exe, out / "osu-rs.exe")
    names = ", ".join(f"{s['artist']} - {s['title']}" for s in chosen)
    print(f"{len(chosen)} sets, {sum(len(s['difficulties']) for s in chosen)} difficulties, skin: "
          f"{sel[0]['name'] if sel else 'default'}, {size / 1e6:.0f} MB of map and skin files")
    print(names)


if __name__ == "__main__":
    main()
