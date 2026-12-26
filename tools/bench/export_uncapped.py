"""Reduce the saved fullscreen runs and PresentMon traces to public chart inputs."""
import argparse
from datetime import date
import hashlib
import json
import math
from pathlib import Path, PureWindowsPath
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "readme")]
import bench_core
import paired_chart
import pm_client


# Only the matched harness targets both processes by PID. The exporter rechecks
# every in-window PID in the raw CSV. Keep rejecting every other warning.
NAME_WARNING = (
    "warning: PresentMon requires elevated privilege in order to query processes that are "
    "short-running or started on another account. Without it, those processes will "
    "be listed as '<unknown>' and they can't be targeted by --process_name nor trigger "
    "--terminate_on_proc_exit."
)


def check_run(run, matched=False):
    setup = run["setup"]
    resolution = run["resolution"]
    if (setup["cap_requested"] != "unlimited" or setup["window_mode_requested"] != ("borderless" if matched else "exclusive")
            or resolution["window"] != [1920, 1080] or resolution["desktop"] != [1920, 1080]
            or not run["foreground_at_end"] or run["pid"] != run["measured_pid"]
            or run.get("start_crashes") or run.get("sample")):
        raise ValueError("expected foreground 1080p fullscreen gameplay")
    log = run["presentmon_console"]
    warnings = " ".join(log.split())
    if matched:
        warnings = warnings.removeprefix(NAME_WARNING)
    if ("Stopped recording." not in log or pm_client.capture_loss(log)
            or "warning" in warnings.lower() or run["present_buffer_size"] < 16384):
        raise ValueError("incomplete or lossy PresentMon recording")
    if matched:
        name = PureWindowsPath(setup["exe"]["path"]).name.lower()
        if run["client"] == "lazer":
            if (name != "pacebench.exe" or not run["notes"]["lazer_assembly"]["sha256"]
                    or f" pid={run['pid']} " not in run.get("host_rates", "")
                    or run["notes"]["lazer_framework_ini_requested"] != bench_core.fullscreen_1000_settings("lazer", "borderless")):
                raise ValueError("wrong benchmark host or settings")
        elif name != "osu-pure.exe" or run["notes"]["backend_requested"] != "dx12":
            raise ValueError("expected Pure with DX12 requested")
    if run["client"] == "lazer":
        if "unlimited=True draw=2147483647 update=2147483647" not in run.get("host_rates", ""):
            raise ValueError("missing confirmation of uncapped lazer draw and update rates")
    elif not matched and (run["notes"]["backend_requested"] != "vulkan" or run["notes"]["short_queue"]):
        raise ValueError("expected the Vulkan overlap build")


def export(root):
    """Check the raw files in recorded play order. Hash both inputs to each row."""
    matched = root.name == paired_chart.MATCHED
    records = []
    for folder in root.glob("round*-*"):
        meta = (folder / "run.json").read_bytes()
        records.append((json.loads(meta), folder, hashlib.sha256(meta).digest()))
    records.sort(key=lambda entry: entry[0]["qpc_bounds_ms"][0])
    rows, dates, modes, setups = [], set(), {}, {}
    digest = hashlib.sha256()
    previous_end = -1
    for r, folder, meta_hash in records:
        check_run(r, matched)
        client, setup = r["client"], r["setup"]
        if client not in paired_chart.CLIENTS or r["position_in_round"] != len(rows) % 2 + 1:
            raise ValueError("unexpected client or order")
        if client == "lazer":
            dates.add(date.fromisoformat(r["host_rates"][:10]).isoformat())
        common = (setup["map_search"], setup["refresh_hz"], setup["gpu_driver"])
        signature = (common, setup["exe"]["sha256"], setup["skin"], r["notes"].get("lazer_assembly", {}).get("sha256"))
        if not signature[1] or setups.setdefault(client, signature) != signature:
            raise ValueError("client build or setup changed")
        start, end = r["qpc_bounds_ms"]
        if (start <= previous_end or abs(end - start - 60_000) > 50
                or abs(r["window_seconds"] * 1000 - (end - start)) > 1):
            raise ValueError("expected separate 60-second captures")
        previous_end = end
        trace, = folder.glob("*.presentmon.csv")
        with trace.open("rb") as f:
            raw_hash = hashlib.sha256()
            for block in iter(lambda: f.read(1024 * 1024), b""):
                raw_hash.update(block)
        digest.update(meta_hash + raw_hash.digest())
        measured = bench_core.analyse_presents(trace, start / 1000, end / 1000, expected_pid=r["measured_pid"])
        mode = measured["present_mode"]
        if (modes.setdefault(client, mode) != mode or mode != r["present_mode"]
                or measured["frames_in_window"] != r["frames_in_window"]
                or not math.isclose(measured["avg_fps"], r["avg_fps"])):
            raise ValueError("trace disagrees with the recorded mode, frame count or FPS")
        gaps = measured["present_interval_ms"]
        memory = r["memory_cpu"]
        if memory["samples"] < 60:
            raise ValueError("incomplete CPU and memory sampling")
        rows.append([r["round"], client, measured["avg_fps"], 1000 / gaps["worst_1pct_mean"],
                     gaps["p99"], gaps["p99_9"], gaps["max"], memory["cpu_percent_of_one_core_avg"],
                     memory["working_set_mb_peak"], measured["frames_in_window"]])
    if len(dates) != 1 or len({v[0] for v in setups.values()}) != 1:
        raise ValueError("expected one capture date, map, refresh rate and GPU driver")
    data = dict(source_sha256=digest.hexdigest(), scenario=paired_chart.MATCHED if matched else paired_chart.UNLIMITED, date=dates.pop(),
                map_search=common[0], seconds=60, rounds=len(rows) // 2, refresh_hz=common[1],
                modes=modes, columns=paired_chart.UNLIMITED_COLUMNS, runs=rows)
    if matched:
        data.update(edition="Pure", binary_sha256={"osu-pure.exe": setups["osu-rs"][1],
                                                   "PaceBench.exe": setups["lazer"][1], "osu!.dll": setups["lazer"][3]})
    paired_chart.medians(data)
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="borderless-unlimited or exclusive-unlimited directory containing round folders")
    args = parser.parse_args()
    print(json.dumps(export(args.directory), indent=2, allow_nan=False))
