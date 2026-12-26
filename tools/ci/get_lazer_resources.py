"""Gets lazer's public resources for the tests on GitHub, as the game does on a PC without lazer (crates/osu-skin/src/nuget.rs).

Downloads ppy's two NuGet packages into the project's NuGet cache (.tools/dotnet-home), checks them against the SHA-256 pinned in
nuget.rs and extracts them to .assets. Both folders are git-ignored; nothing is uploaded.

    python -I tools/ci/get_lazer_resources.py
"""
import hashlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
SOURCE = ROOT / "crates/osu-skin/src/nuget.rs"
CACHE = ROOT / ".tools/dotnet-home/.nuget/packages"


def packages(text):
    """The pinned packages as (id, version, sha256, dll path inside the package)."""
    found = re.findall(r'id: "([^"]+)",\s+version: "([^"]+)",\s+sha256: "([0-9a-f]{64})",\s+entry: "([^"]+)"', text)
    if len(found) != 2:
        sys.exit(f"error: expected two pinned packages in {SOURCE}, found {len(found)}")
    return found


def download(url):
    for attempt in range(1, 4):
        try:
            with urllib.request.urlopen(url, timeout=60) as answer:
                return answer.read()
        except OSError as error:
            print(f"attempt {attempt}: {url}: {error}", file=sys.stderr)
            time.sleep(5 * attempt)
    sys.exit(f"error: cannot download {url}")


def main():
    if (ROOT / ".assets/lazer").exists():
        sys.exit("error: .assets/lazer is already there; this script is for a clean checkout")
    with tempfile.TemporaryDirectory() as install:
        for name, version, sha256, entry in packages(SOURCE.read_text(encoding="utf-8")):
            name = name.lower()
            folder = CACHE / name / version
            package = folder / f"{name}.{version}.nupkg"
            data = package.read_bytes() if package.is_file() else download(f"https://api.nuget.org/v3-flatcontainer/{name}/{version}/{package.name}")
            if (got := hashlib.sha256(data).hexdigest()) != sha256:
                sys.exit(f"error: {package.name} has SHA-256 {got}, expected {sha256}")
            folder.mkdir(parents=True, exist_ok=True)
            package.write_bytes(data)
            with zipfile.ZipFile(package) as z:
                dll = pathlib.Path(z.extract(entry, folder))
            shutil.copy(dll, install)
        subprocess.run(["cargo", "run", "--locked", "--profile", "fasttest", "-p", "osu-skin", "--example", "extract_resources", "--", str(ROOT / ".assets")],
                       cwd=ROOT, env=os.environ | {"OSU_RS_LAZER_DIR": install}, check=True)


if __name__ == "__main__":
    main()
