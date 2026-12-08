"""Pure parts of the public benchmark (no Win32, no processes): round order, statistics, PresentMon CSV analysis,
completeness, the results file. `run_bench.py` drives the clients; `tools/readme/bench_chart.py` draws the chart from the
file written here. Unit tests: `test_bench_core.py`.

Results file (`bench-results.json`, schema 1):
  schema, sample (true only in the made-up sample file), date, pc {...}, assets {install_mb, download_mb: {client: MB}},
  external {audio_latency_ms: {client: {value, note}}}, scenarios [ {
    id ("<window_mode>-<cap>" or "launch-<cold|warm>"), kind ("play" | "launch"), window_mode, cap, start (launch only),
    map_search, skin, rounds_requested, clients, order [[client, ...] per round], complete, incomplete_reasons [...],
    failures [{client, round, reason}], setup {client: {...}}, runs [ per run ], summary {client: {metric: stats}} } ]
A stats object is {n, median, p25, p75, min, max}. A scenario is complete only when every client finished every round
and every run reached the requested window mode and cap; otherwise `complete` is false and the reasons are listed.
"""
import csv
import statistics

MIN_ROUNDS = 8
NOT_MEASURED = "not measured"

# Metrics of a summary, as (key, dotted path in a run record). Chart and README use the keys.
PLAY_METRICS = [
    ("frame_ms_avg", ("present_interval_ms", "avg")),
    ("frame_ms_p99", ("present_interval_ms", "p99")),
    ("frame_ms_p99_9", ("present_interval_ms", "p99_9")),
    ("frame_ms_worst_0_1pct_mean", ("present_interval_ms", "worst_0_1pct_mean")),
    ("avg_fps", ("avg_fps",)),
    ("frames_late", ("late_frames", "count")),
    ("frames_not_displayed", ("not_displayed_frames", "count")),
    ("present_to_display_ms_avg", ("present_to_display_ms", "avg")),
    ("present_to_display_ms_p99", ("present_to_display_ms", "p99")),
    ("working_set_mb_peak", ("memory_cpu", "working_set_mb_peak")),
    ("working_set_mb_avg", ("memory_cpu", "working_set_mb_avg")),
    ("cpu_percent_of_one_core_avg", ("memory_cpu", "cpu_percent_of_one_core_avg")),
]
LAUNCH_METRICS = [
    ("launch_to_menu_s", ("launch_to_menu_s",)),
    ("launch_to_first_present_s", ("launch_to_first_present_s",)),
]


# ---------------------------------------------------------------------------------------------- order and statistics
def round_orders(clients, rounds):
    """Client order of each round: round 1 as given, every next round rotated by one place. With 3 clients and a
    multiple of 3 rounds each client is first, second and last equally often."""
    n = len(clients)
    return [[clients[(i + r) % n] for i in range(n)] for r in range(rounds)]


def percentile(sorted_vals, p):
    """Linear-interpolated percentile of a sorted list."""
    if not sorted_vals:
        return None
    k = (len(sorted_vals) - 1) * p / 100.0
    lo = int(k)
    hi = min(lo + 1, len(sorted_vals) - 1)
    return sorted_vals[lo] + (sorted_vals[hi] - sorted_vals[lo]) * (k - lo)


def stats(values):
    """Median and spread of one metric over rounds. None when there is no value."""
    v = sorted(x for x in values if isinstance(x, (int, float)))
    if not v:
        return None
    return {"n": len(v), "median": statistics.median(v), "p25": percentile(v, 25), "p75": percentile(v, 75),
            "min": v[0], "max": v[-1]}


def dig(run, path):
    v = run
    for p in path:
        v = v.get(p) if isinstance(v, dict) else None
    return v


def summarize(runs, clients, kind):
    """{client: {metric: stats}} over the successful runs of each client; a client without runs is absent."""
    metrics = PLAY_METRICS if kind == "play" else LAUNCH_METRICS
    out = {}
    for c in clients:
        mine = [r for r in runs if r.get("client") == c]
        if not mine:
            continue
        out[c] = {key: stats([dig(r, path) for r in mine]) for key, path in metrics}
    return out


# ---------------------------------------------------------------------------------------------- window mode / cap checks
def dominant(modes):
    """The most frequent key of a {name: count} dict, or None."""
    if not modes:
        return None
    return max(modes.items(), key=lambda kv: kv[1])[0]


def check_window_mode(requested, present_mode, window_size, desktop):
    """(ok, note). PresentMon cannot tell exclusive fullscreen from an Independent Flip borderless window, so for
    exclusive the check only rejects a composed present path; borderless must cover the desktop."""
    if requested == "exclusive":
        if present_mode is None:
            return False, "no present mode in the measured window"
        if present_mode.lower().startswith("composed"):
            return False, f"asked for exclusive fullscreen but PresentMon saw '{present_mode}' (composed by the desktop)"
        return True, f"present mode '{present_mode}'"
    if requested == "borderless":
        if window_size and desktop and (window_size[0] < desktop[0] or window_size[1] < desktop[1]):
            return False, f"asked for borderless but the window is {window_size[0]}x{window_size[1]} on a {desktop[0]}x{desktop[1]} desktop"
        return True, f"present mode '{present_mode}'"
    return True, f"window mode '{requested}' not checked"


def check_cap(requested, present_interval_avg_ms, refresh_hz):
    """(ok, note) for a frame cap: vsync must not present faster than about 1.3 x the refresh rate (osu-rs presents ~3 per
    refresh with vsync, see QUIET-PC-QUEUE.md, so this check only notes it); unlimited has nothing to check."""
    if requested == "vsync" and present_interval_avg_ms and refresh_hz:
        fps = 1000.0 / present_interval_avg_ms
        return True, f"{fps:.0f} presents/s at {refresh_hz} Hz"
    return True, ""


# ---------------------------------------------------------------------------------------------- PresentMon CSV
def pick_col(header, *names):
    for n in names:
        if n in header:
            return n
    return None


def analyse_presents(csv_path, t0, t1, refresh_hz=None):
    """Read a PresentMon CSV; frames starting in [t0, t1] (time.perf_counter seconds; PresentMon --qpc_time_ms shares that
    clock) give the frame statistics: interval percentiles, the present modes seen, frames that were never displayed
    (PresentMon's Dropped column, else MsUntilDisplayed = NA) and late frames (a displayed frame stayed on screen for
    more than 1.5 refresh periods, from MsBetweenDisplayChange)."""
    with open(csv_path, newline="", encoding="utf-8-sig", errors="replace") as f:
        rd = csv.DictReader(f)
        header = rd.fieldnames or []
        c_time = pick_col(header, "CPUStartQPCTimeInMs", "CPUStartQPCTime", "TimeInSeconds")
        c_between = pick_col(header, "MsBetweenPresents")
        c_disp = pick_col(header, "MsUntilDisplayed")
        c_chg = pick_col(header, "MsBetweenDisplayChange")
        c_drop = pick_col(header, "Dropped")
        if not c_time or not c_between:
            raise RuntimeError(f"unexpected PresentMon columns: {header}")
        rows = []
        for r in rd:
            try:
                rows.append((float(r[c_time]) / 1000.0, float(r[c_between]), r.get(c_disp) if c_disp else None,
                             r.get("PresentMode"), r.get(c_chg) if c_chg else None, r.get(c_drop) if c_drop else None))
            except (ValueError, KeyError, AttributeError, TypeError):
                continue
    first_present = rows[0][0] if rows else None
    win = [r for r in rows if t0 <= r[0] <= t1]
    between = sorted(r[1] for r in win)
    disp = sorted(float(r[2]) for r in win if r[2] not in (None, "", "NA"))
    modes = {}
    for r in win:
        modes[r[3]] = modes.get(r[3], 0) + 1
    res = {"present_modes_in_window": modes, "present_mode": dominant(modes), "first_present_qpc_s": first_present,
           "frames_total_in_csv": len(rows), "frames_in_window": len(win)}
    if between:
        tail = between[max(0, int(len(between) * 0.999)):]
        avg = statistics.fmean(between)
        res["present_interval_ms"] = {"avg": avg, "p50": percentile(between, 50), "p99": percentile(between, 99),
                                      "p99_9": percentile(between, 99.9), "max": between[-1],
                                      "worst_0_1pct_mean": statistics.fmean(tail)}
        res["avg_fps"] = 1000.0 / avg if avg > 0 else None
    if disp:
        res["present_to_display_ms"] = {"avg": statistics.fmean(disp), "p99": percentile(disp, 99),
                                        "column": c_disp, "samples": len(disp)}
    else:
        res["present_to_display_ms"] = {"note": "no display latency in the CSV (column missing or no frame followed to the display)", "column": c_disp}
    if win and c_drop:
        n = sum(1 for r in win if (r[5] or "").strip() in ("1", "true", "True"))
        res["not_displayed_frames"] = {"count": n, "of": len(win), "source": c_drop}
    elif win and c_disp:
        n = sum(1 for r in win if r[2] in (None, "", "NA"))
        res["not_displayed_frames"] = {"count": n, "of": len(win), "source": f"{c_disp} is NA"}
    if win and c_chg and refresh_hz:
        period = 1000.0 / refresh_hz
        chg = [float(r[4]) for r in win if r[4] not in (None, "", "NA")]
        res["late_frames"] = {"count": sum(1 for v in chg if v > 1.5 * period), "of_displayed": len(chg),
                              "threshold_ms": 1.5 * period, "refresh_hz": refresh_hz}
    return res


# ---------------------------------------------------------------------------------------------- launch milestone
def first_stable_lit(samples, fraction=0.8, need=3, dark=0.2):
    """Pixel milestone for clients with no hook. `samples` is [(t_seconds, lit_fraction)]: the share of grid points on
    the screen that are not near black. The milestone is the time of the first sample of the first `need` consecutive
    samples at or above `fraction`, counted only after one sample below `dark` (the client's black intro). Without that
    dark sample the screen was lit before the client drew (the desktop or an old window), so lit samples prove nothing.
    None when it never happens."""
    run = 0
    seen_dark = False
    for i, (t, f) in enumerate(samples):
        seen_dark = seen_dark or f < dark
        run = run + 1 if seen_dark and f >= fraction else 0
        if run >= need:
            return samples[i - need + 1][0]
    return None


# ---------------------------------------------------------------------------------------------- completeness
def scenario_status(clients, rounds_requested, runs, failures, mode_problems):
    """(complete, reasons). Complete means every client has a good run in every round and no run missed the requested
    window mode or cap. Nothing here is allowed to hide a missing client."""
    reasons = []
    for c in clients:
        done = {r["round"] for r in runs if r.get("client") == c}
        missing = [i for i in range(1, rounds_requested + 1) if i not in done]
        if missing:
            why = [f["reason"] for f in failures if f["client"] == c]
            reasons.append(f"{c}: {len(done)} of {rounds_requested} rounds" + (f" ({why[-1]})" if why else ""))
    for c, note in mode_problems:
        reasons.append(f"{c}: {note}")
    return (not reasons), reasons


def build_scenario(scenario_id, kind, clients, rounds_requested, orders, runs, failures, setup, mode_problems, **fixed):
    complete, reasons = scenario_status(clients, rounds_requested, runs, failures, mode_problems)
    sc = {"id": scenario_id, "kind": kind, **fixed, "rounds_requested": rounds_requested, "clients": list(clients),
          "order": orders, "complete": complete, "incomplete_reasons": reasons, "failures": failures, "setup": setup,
          "runs": runs, "summary": summarize(runs, clients, kind)}
    return sc
