"""Platform-independent measurements from osu-app diagnostics (schema 1)."""
import math
import statistics


def numeric(value):
    return (type(value) is int and abs(value) < 2 ** 64) or (type(value) is float and math.isfinite(value))


def percentile(sorted_vals, p):
    """Linear-interpolated percentile of a sorted list (same definition as tools/bench/bench_core.py)."""
    if not sorted_vals:
        return None
    k = (len(sorted_vals) - 1) * p / 100.0
    lo = int(k)
    hi = min(lo + 1, len(sorted_vals) - 1)
    return sorted_vals[lo] + (sorted_vals[hi] - sorted_vals[lo]) * (k - lo)


def stats(values):
    """Median and spread over runs. None when there is no numeric value."""
    v = sorted(x for x in values if numeric(x) and abs(x) < 2 ** 64)
    if not v:
        return None
    return {"n": len(v), "median": statistics.median(v), "p25": percentile(v, 25), "p75": percentile(v, 75),
            "min": v[0], "max": v[-1]}


# Summary metrics of one finished run, as (key, dotted path).
SUMMARY_METRICS = [
    ("frame_ms_avg", ("frame_interval", "avg_ms")),
    ("frame_ms_p50", ("frame_interval", "p50_ms")),
    ("frame_ms_p99", ("frame_interval", "p99_ms")),
    ("frame_ms_p99_9", ("frame_interval", "p99_9_ms")),
    ("frame_ms_max", ("frame_interval", "max_ms")),
    ("frame_ms_work_p99", ("frame_work", "p99_ms")),
    ("present_return_p99_ms", ("present_return_interval", "p99_ms")),
    ("present_return_p99_9_ms", ("present_return_interval", "p99_9_ms")),
    ("acquire_p99_ms", ("acquire_wait", "p99_ms")),
    ("submit_p99_ms", ("render_phases", "submit", "p99_ms")),
    ("present_call_p99_ms", ("render_phases", "present", "p99_ms")),
    ("gpu_p99_ms", ("gpu_time", "p99_ms")),
    ("input_p99_ms", ("input_delay", "p99_ms")),
    ("input_to_present_p99_ms", ("input_to_present", "p99_ms")),
    ("keyed_hit_p99_ms", ("audio_latency", "total_ms", "p99_ms")),
    ("mix_all_hits_p99_ms", ("audio_latency", "all_hits", "mix_ms", "p99_ms")),
    ("cpu_pct_one_core", ("cpu_pct_one_core",)),
    ("working_set_mb_peak", ("memory_mb", "working_set_peak")),
    ("private_mb_peak", ("memory_mb", "private_peak")),
    ("phys_footprint_mb_peak", ("memory_mb", "phys_footprint_peak")),
    ("audio_underruns", ("audio", "underruns")),
    ("audio_max_callback_gap_ms", ("audio", "max_callback_gap_ms")),
    ("startup_ms", ("startup_ms",)),
]


def dig(obj, path):
    v = obj
    for p in path:
        v = v.get(p) if isinstance(v, dict) else None
    return v


def play_metrics(diag):
    """One finished play's metrics out of a diagnostics object, or (None, reason). The last play is this run's
    play (the harness starts the game once per run); a play still in progress means the game never finished
    the measured play, which is a failed run, not a number."""
    if not isinstance(diag, dict):
        return None, "diagnostics file is not a JSON object"
    if type(diag.get("schema", 1)) is not int or diag.get("schema", 1) != 1:
        return None, "unsupported diagnostics schema"
    plays = diag.get("plays") or []
    if not plays:
        if diag.get("in_progress"):
            return None, "the play never finished (in_progress only): the game was killed or exited early"
        return None, "no finished play in the diagnostics file"
    if not isinstance(plays, list) or len(plays) != 1 or diag.get("in_progress") is not None:
        return None, "expected exactly one finished play"
    play = plays[0]
    session = diag.get("session") or {}
    if not isinstance(play, dict) or not isinstance(session, dict):
        return None, "invalid play or session"
    fi = play.get("frame_interval") or {}
    if (not isinstance(fi, dict) or type(fi.get("count")) is not int or fi["count"] <= 0
            or not numeric(fi.get("p99_ms")) or fi["p99_ms"] < 0):
        return None, "the finished play has no frame intervals"
    gfx = session.get("gfx") or {}
    if not isinstance(gfx, dict):
        return None, "invalid graphics diagnostics"
    out = {
        "outcome": play.get("outcome"),
        "map": play.get("map"),
        "frame_interval": fi,
        "frame_work": play.get("frame_work"),
        "present_return_interval": play.get("present_return_interval"),
        "longest_present_intervals": play.get("longest_present_intervals"),
        "acquire_wait": play.get("acquire_wait"),
        "gpu_time": play.get("gpu_time"),
        "render_phases": play.get("render_phases"),
        "input_delay": play.get("input_delay"),
        "input_to_present": play.get("input_to_present"),
        "audio_latency": play.get("audio_latency"),
        "rate": play.get("rate"),
        "mods": play.get("mods"),
        "frame_interval_over": play.get("frame_interval_over"),
        "memory_mb": play.get("memory_mb"),
        "audio": play.get("audio"),
        "gfx": {"adapter": gfx.get("adapter"), "backend": gfx.get("backend"), "driver": gfx.get("driver"),
                "present_mode": gfx.get("present_mode")},
        "window": session.get("window") or {},
        "settings": session.get("settings") or {},
        "wall_ms": play.get("wall_ms"),
        "cpu_ms": play.get("cpu_ms"),
        "load": play.get("load") or {},
    }
    wall = play.get("wall_ms") or 0
    cpu = play.get("cpu_ms")
    # Earlier builds reported placeholder zeros on hosts without process accounting.
    out["cpu_pct_one_core"] = 100.0 * cpu / wall if numeric(cpu) and cpu > 0 and numeric(wall) and wall > 0 else None
    return out, None


def measurement(metrics, path):
    value = dig(metrics, path)
    if not numeric(value) or value < 0:
        return None
    if path[0] == "memory_mb" and value == 0:
        return None
    if path[-1].endswith("_ms") and path[0] not in ("audio", "startup_ms"):
        # Histograms with no samples have zeroes in every percentile.
        parent = dig(metrics, path[:-1])
        count = parent.get("count", parent.get("n"))
        if count is not None and (type(count) is not int or count <= 0):
            return None
    return value


def summarize_runs(runs):
    """{metric: stats} over the successful runs."""
    return {key: stats([measurement(r.get("metrics") or {}, path) for r in runs]) for key, path in SUMMARY_METRICS}
