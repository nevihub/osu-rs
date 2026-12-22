"""Print the transitive reverse workspace dependency closure, including test dependencies."""
import json
import subprocess
import sys


def affected(packages, changed):
    names = {p["name"] for p in packages}
    selected = set(changed)
    if selected - names:
        raise ValueError(f"unknown workspace packages: {selected - names}")
    while True:
        more = {p["name"] for p in packages if any(d["name"] in selected for d in p["dependencies"])}
        if more <= selected:
            return sorted(selected)
        selected.update(more)


if __name__ == "__main__":
    data = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"])
    print(*affected(json.loads(data)["packages"], sys.argv[1:]), sep="\n")
