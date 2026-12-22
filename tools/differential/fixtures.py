"""Inventory golden inputs independently of test discovery. Run from the workspace root."""
import argparse
import hashlib
from pathlib import Path

LOCK = Path(__file__).with_name("fixtures.sha256")


def inventory():
    base = Path("reference/golden")
    for folder in (base, base / "mods-proof", Path("reference/maps")):
        for path in sorted(folder.iterdir()):
            if path.is_file() and path.suffix in {".osu", ".osr", ".json"}:
                yield path


def check(lines):
    expected = {}
    for line in lines:
        digest, name = line.split("  ", 1)
        expected[Path(name)] = digest
    if not expected:
        raise ValueError("empty fixture manifest")
    errors = []
    for path, digest in expected.items():
        if not path.is_file():
            errors.append(f"missing {path}")
        elif hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            errors.append(f"changed {path}")
    for path in sorted(set(inventory()) - expected.keys()):
        errors.append(f"unlisted {path}")
    if errors:
        raise ValueError("\n".join(errors))
    print(f"verified {len(expected)} fixture files")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--list", action="store_true", help="print candidate manifest for review")
    if parser.parse_args().list:
        for item in inventory():
            print(hashlib.sha256(item.read_bytes()).hexdigest(), item.as_posix(), sep="  ")
    else:
        check(LOCK.read_text().splitlines())
