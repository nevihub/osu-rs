"""Read saved osu-rs diagnostics on any host. No game, capture service or elevation required."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from diag_metrics import numeric, play_metrics, summarize_runs

RUN = re.compile(r"run-\d{8}-\d{6}\.json$")
PARTS = ("outside_frame_us", "before_work_us", "acquire_us", "work_us")
FIELDS = ("sequence", "gap_us", *PARTS, "field_us", "hud_us", "compose_us", "render_us",
          "build_us", "upload_us", "encode_us", "submit_us", "present_us", "draws")


def sources(paths):
    """Explicit JSON files or run files below directories, counted once on overlapping inputs."""
    seen = set()
    for path in paths:
        files = (sorted(p for p in path.rglob("run-*.json") if RUN.fullmatch(p.name))
                 if path.is_dir() else [path])
        if not files:
            raise ValueError(f"no run files under {path}")
        for file in files:
            resolved = file.resolve()
            if resolved not in seen:
                seen.add(resolved)
                yield file


def workload(session, play, ordinal):
    """Keep incompatible measurement conditions separate. Never include titles, paths or device names."""
    app, gfx, window, settings, audio = (session.get(key) or {} for key in ("app", "gfx", "window", "settings", "audio"))
    beatmap, skin = play.get("map") or {}, play.get("skin") or {}
    if not all(isinstance(value, dict) for value in (app, gfx, window, settings, audio, beatmap, skin)):
        raise ValueError("invalid setup")
    md5 = str(beatmap.get("md5") or "").lower()
    # Hash settings which can contain personal names, including custom skins.
    hidden = [settings, play.get("mods"), skin.get("name"), session.get("cpu"), session.get("ram_mb"),
              play.get("outcome"), play.get("start_rate"), play.get("restarts"), play.get("raw_input"),
              play.get("scenario"), gfx.get("adapter"), gfx.get("driver"), gfx.get("frame_latency"),
              gfx.get("surface_format"), window.get("monitor_refresh_hz"), audio.get("device"),
              audio.get("path"), audio.get("sample_rate"), audio.get("period_frames"), audio.get("buffer_frames")]
    setup = {
        "build": app.get("git"), "os": session.get("os") or None,
        "backend": gfx.get("backend"), "present_mode": gfx.get("present_mode"),
        "size": [window.get("width"), window.get("height")], "display": window.get("mode") or settings.get("display_mode"),
        "cap": settings.get("frame_limit"), "rate": play.get("rate"), "watch": play.get("watch_mode"),
        "map_md5": md5 if re.fullmatch("[0-9a-f]{32}", md5) else None,
        "configuration": hashlib.sha256(json.dumps(hidden, sort_keys=True, allow_nan=False).encode()).hexdigest()[:16],
    }
    if any(setup[k] is not None and not isinstance(setup[k], str) for k in
           ("build", "os", "backend", "present_mode", "display", "cap")):
        raise ValueError("invalid setup labels")
    if (any(n is not None and (type(n) is not int or n <= 0) for n in setup["size"])
            or (setup["rate"] is not None and not numeric(setup["rate"]))
            or (setup["watch"] is not None and type(setup["watch"]) is not bool)):
        raise ValueError("invalid size, rate or watch mode")
    if (not all((setup["map_md5"], setup["backend"], setup["present_mode"], setup["display"],
                 setup["cap"], setup["rate"], *setup["size"]))
            or not re.fullmatch("[a-fA-F0-9]{7,64}", setup["build"] or "")):
        setup["unmatched"] = ordinal
    return setup


def tail(metrics):
    """Attribute individual intervals, never subtract percentiles from unrelated frames."""
    rows = metrics.get("longest_present_intervals")
    if rows is None and metrics.get("present_return_interval") is None:
        return []
    hist = metrics.get("present_return_interval")
    if not isinstance(rows, list) or not isinstance(hist, dict) or type(hist.get("count")) is not int:
        raise ValueError("invalid present interval data")
    if len(rows) != min(hist["count"], 64):
        raise ValueError("missing present interval samples")
    seen = set()
    clean = []
    for row in rows:
        if not isinstance(row, dict) or any(type(row.get(k)) is not int or row[k] < 0 for k in FIELDS):
            raise ValueError("invalid frame measurement")
        if not 0 < row["sequence"] <= hist["count"] or row["sequence"] in seen:
            raise ValueError("invalid or duplicate interval sequence")
        if sum(row[k] for k in PARTS) != row["gap_us"]:
            raise ValueError("frame components do not explain the interval")
        seen.add(row["sequence"])
        clean.append({k: row[k] for k in FIELDS})
    return clean


def summarize(files):
    grouped, issues = {}, []
    for file_no, path in enumerate(files, 1):
        try:
            diag = json.loads(path.read_bytes(), parse_constant=reject_constant)
            if not isinstance(diag, dict) or type(diag.get("schema")) is not int or diag.get("schema") != 1:
                raise ValueError("expected schema 1")
            plays = diag.get("plays")
            if not isinstance(plays, list) or not plays:
                raise ValueError("no completed plays")
        except OSError as e:
            issues.append(f"file {file_no}: {e.strerror}")
            continue
        except ValueError as e:
            issues.append(f"file {file_no}: {e}")
            continue
        if diag.get("in_progress") is not None:
            issues.append(f"file {file_no}: excluded a play still in progress")
        session = diag.get("session") or {}
        for play_no, play in enumerate(plays, 1):
            ref = [file_no, play_no]
            try:
                metrics, why = play_metrics(dict(schema=1, session=session, plays=[play]))
                if why:
                    raise ValueError(why)
                setup = workload(session, play, ref)
                rows = tail(metrics)
                key = json.dumps(setup, sort_keys=True, allow_nan=False)
            except (ValueError, OverflowError, TypeError) as e:
                issues.append(f"file {file_no} play {play_no}: {e}")
                continue
            group = grouped.setdefault(key, {"setup": setup, "runs": [], "largest_component": Counter(), "worst": None})
            group["runs"].append({"metrics": metrics})
            for row in rows:
                group["largest_component"][max(PARTS, key=row.get)] += 1
                if not group["worst"] or row["gap_us"] > group["worst"]["gap_us"]:
                    group["worst"] = {"file_play": ref, **row}
    for group in grouped.values():
        runs = group.pop("runs")
        group["plays"] = len(runs)
        group["metrics"] = {k: v for k, v in summarize_runs(runs).items() if v is not None}
    return {"schema": 1, "files": len(files), "groups": list(grouped.values()), "issues": issues}


def reject_constant(_):
    raise ValueError("non-finite value in diagnostics")


def report(summary):
    print("In-app intervals and CPU present-call returns, in ms. Display timing requires a separate capture.")
    for number, group in enumerate(summary["groups"], 1):
        s = group["setup"]
        print(f"\n{number}. {s['build']} / {s['os'] or 'OS unknown'} / {s['backend']} {s['present_mode']} / "
              f"{s['size'][0]}x{s['size'][1]} {s['display']} {s['cap']} / "
              f"map {(s['map_md5'] or 'unknown')[:8]} / {s['configuration'][:8]} / {group['plays']} plays")
        if "unmatched" in s:
            print(f"  Incomplete setup, file/play {s['unmatched']} kept separate.")
        print("  {:29} {:>10} {:>10} {:>10} {:>4}".format("per-play metric", "median", "min", "max", "n"))
        for name, stat in group["metrics"].items():
            print(f"  {name:29} {stat['median']:10.3f} {stat['min']:10.3f} {stat['max']:10.3f} {stat['n']:4}")
        if group["worst"]:
            row = group["worst"]
            print("  Largest component among the retained gaps", dict(group["largest_component"]))
            print(f"  Worst gap {row['gap_us']} us, file/play {row['file_play']}, interval {row['sequence']}")
            print("  " + "  ".join(f"{k}={row[k]}" for k in PARTS))
        else:
            print("  No per-interval attribution recorded.")
    for msg in summary["issues"]:
        print(msg, file=sys.stderr)


def main(args=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sources", nargs="+", type=Path, help="run JSON files or directories")
    parser.add_argument("--json", action="store_true", help="emit machine-readable groups and sample counts")
    options = parser.parse_intermixed_args(args)
    try:
        result = summarize(list(sources(options.sources)))
    except (OSError, ValueError) as e:
        parser.error(str(e))
    if options.json:
        print(json.dumps(result, indent=2, allow_nan=False))
    else:
        report(result)
    return 2 if result["issues"] or not result["groups"] else 0


if __name__ == "__main__":
    sys.exit(main())
