"""The muted 1080p pair. Publish only the chart inputs, never local paths or process records."""
from html import escape
from math import isfinite
from pathlib import PureWindowsPath
from statistics import median

CLIENTS = ("osu-rs", "lazer")
CAPPED = ("exclusive-1000", "borderless-1000")
UNLIMITED = "exclusive-unlimited"
MATCHED = "borderless-unlimited"
SCENARIOS = (*CAPPED, UNLIMITED, MATCHED)
UNLIMITED_COLUMNS = [
    "round", "client", "avg_fps", "low_1pct_fps", "frame_ms_p99", "frame_ms_p99_9",
    "frame_ms_max", "cpu_percent_of_one_core_avg", "working_set_mb_peak", "frames_in_window",
]
UNLIMITED_ROWS = [
    ("avg_fps", "Average FPS", "Higher is better", ",.0f"),
    ("low_1pct_fps", "1% low FPS", "Higher is better", ",.0f"),
    ("frame_ms_p99_9", "Frame time (P99.9)", "ms · rare hiccups · lower is better", ".2f"),
    ("frame_ms_p99", "Frame time (P99)", "ms · lower is better", ".2f"),
    ("cpu_percent_of_one_core_avg", "CPU use", "% of one logical core", ".1f"),
    ("working_set_mb_peak", "Peak working set", "MiB · lower is better", ".0f"),
]
COLUMNS = [
    "round", "client", "avg_fps", "frame_ms_p99", "frame_ms_p99_9",
    "frame_ms_worst_0_1pct_mean", "present_to_display_ms_p99",
    "working_set_mb_avg", "cpu_percent_of_one_core_avg",
]
LEGACY_COLUMNS = ["round", "client", "avg_fps", "frame_ms_p99", "working_set_mb_avg", "cpu_percent_of_one_core_avg"]
# For capped runs lower is better on every row. Both clients run close to the cap.
ROWS = [
    ("present_to_display_ms_p99", "Present → display", "P99 · ms", ".2f"),
    ("frame_ms_p99", "Frame submission interval", "P99 · ms", ".2f"),
    ("frame_ms_p99_9", "Tail frame interval", "P99.9 · ms", ".2f"),
    ("frame_ms_worst_0_1pct_mean", "Worst 0.1% frame gap", "mean · ms", ".2f"),
    ("cpu_percent_of_one_core_avg", "CPU consumption", "% of one logical core", ".1f"),
    ("working_set_mb_avg", "Memory consumption", "MiB · working set", ".1f"),
]


def extract(play, date, digest):
    """Validate a run_bench scenario before reducing it to public data."""
    if (play["id"] != f'{play["window_mode"]}-1000' or str(play["cap"]) != "1000"
            or play["id"] not in CAPPED or not play["complete"] or play.get("failures")
            or play.get("incomplete_reasons") or set(play["clients"]) != set(CLIENTS)):
        raise ValueError("need a complete 1000 FPS pair")
    rows, modes, rates = [], {}, set()
    for r in play["runs"]:
        client = r["client"]
        resolution = r["resolution"]
        if (not r["foreground_at_end"] or resolution["window"] != [1920, 1080]
                or resolution["desktop"] != [1920, 1080] or r["pid"] != r["measured_pid"]
                or r["frames_in_window"] <= 0 or r.get("start_crashes")):
            raise ValueError("invalid gameplay window or process")
        mode = modes.setdefault(client, r["present_mode"])
        if not mode or mode != r["present_mode"] or r["present_modes_in_window"] != {mode: r["frames_in_window"]}:
            raise ValueError("presentation mode changed or is unknown")
        rates.add(r["setup"]["refresh_hz"])
        mem = r["memory_cpu"]
        pi = r["present_interval_ms"]
        p2d = r.get("present_to_display_ms") or {}
        if all(k in pi for k in ("p99_9", "worst_0_1pct_mean")) and "p99" in p2d:
            rows.append([
                r["round"], client, r["avg_fps"], pi["p99"], pi["p99_9"],
                pi["worst_0_1pct_mean"], p2d["p99"],
                mem["working_set_mb_avg"], mem["cpu_percent_of_one_core_avg"],
            ])
        else:
            rows.append([r["round"], client, r["avg_fps"], pi["p99"],
                         mem["working_set_mb_avg"], mem["cpu_percent_of_one_core_avg"]])
    if len(rates) != 1:
        raise ValueError("refresh rate changed")
    cols = COLUMNS if rows and len(rows[0]) == len(COLUMNS) else LEGACY_COLUMNS
    binaries = [r["setup"].get("exe") for r in play["runs"] if r["client"] == "osu-rs"]
    editions = {isinstance(b, dict) and PureWindowsPath(b.get("path", "")).name.lower() == "osu-pure.exe"
                for b in binaries}
    if len(editions) != 1:
        raise ValueError("mixed editions")
    metadata = {"edition": "Pure"} if True in editions else {}
    return dict(**metadata, source_sha256=digest, scenario=play["id"], date=date, map_search=play["map_search"],
                seconds=play["seconds"], rounds=play["rounds_requested"], refresh_hz=rates.pop(),
                modes=modes, columns=cols, runs=rows)


def medians(data):
    rows, n, cols = data["runs"], data["rounds"], data["columns"]
    unlimited = data["scenario"] in (UNLIMITED, MATCHED)
    schemas = (UNLIMITED_COLUMNS,) if unlimited else (COLUMNS, LEGACY_COLUMNS)
    if (data.get("sample") or data["scenario"] not in SCENARIOS or cols not in schemas
            or n < 8 or n % 2 or len(rows) != 2 * n or data["refresh_hz"] <= 1 or data["seconds"] <= 0):
        raise ValueError("need at least eight complete, balanced rounds")
    if set(data["modes"]) != set(CLIENTS) or not all(data["modes"].values()):
        raise ValueError("missing presentation mode")
    if data["scenario"] in ("borderless-1000", MATCHED) and data["modes"]["osu-rs"] != data["modes"]["lazer"]:
        raise ValueError("borderless presentation paths differ")
    first = CLIENTS.index(rows[0][1])
    for i, row in enumerate(rows):
        expected = CLIENTS[(first + i // 2 + i) % 2]
        if len(row) != len(cols) or row[:2] != [i // 2 + 1, expected]:
            raise ValueError("missing, duplicated or out-of-order run")
        if any(type(v) not in (int, float) or not isfinite(v) or v <= 0 for v in row[2:]):
            raise ValueError("invalid gameplay metric")
        if not unlimited and row[2] > 1010:
            raise ValueError("exceeded the 1,000 FPS cap")
        if data["scenario"] == MATCHED and (data.get("edition") != "Pure" or row[2] <= 1010):
            raise ValueError("expected Pure benchmark pair above the stock cap")
        if unlimited:
            _, _, fps, low, p99, p999, worst, _, _, frames = row
            if (low > fps or not p99 <= p999 <= worst or type(frames) is not int
                    or abs(frames / data["seconds"] - fps) > fps * 0.01):
                raise ValueError("inconsistent uncapped frame metrics")
    return {cols[k]: [median(row[k] for row in rows if row[1] == c) for c in CLIENTS] for k in range(2, len(cols))}


def render(data, theme, wide):
    pure = data.get("scenario") == "pure-playtest"
    unlimited = data["scenario"] in (UNLIMITED, MATCHED)
    matched_pure = data.get("edition") == "Pure" and data["scenario"] in (*CAPPED, MATCHED)
    client_name = "osu-pure" if matched_pure else "osu-rs"
    dark = theme["bg"].lower() != "#ffffff"
    bg, fg, muted, pink, blue, rail = (
        ("#201c27", "#fff8fd", "#c8bed0", "#ff93bf", "#8ed9eb", "#393342") if dark else
        ("#faf8fc", "#211d29", "#554c60", "#ac1958", "#086b85", "#e6e1ec")
    )
    pad, width = (32, 900) if wide else (18, 400)
    end = width - pad
    if pure:
        plays = data["plays"]
        wall = sum(p["wall_ms"] for p in plays)
        fps = 1000 * sum(p["frames"] for p in plays) / wall
        cpu = 100 * sum(p["cpu_ms"] for p in plays) / wall
        peak = max(p["peak_working_set_mib"] for p in plays)
        title = "Pure playtest"
        height = 330
    else:
        values = medians(data)
        rows = UNLIMITED_ROWS if unlimited else [r for r in ROWS[::-1] if r[0] in values]
        title = "Uncapped gameplay" if unlimited else "Gameplay at a 1,000 FPS cap"
        step = 68 if wide else 92
        height = 130 + step * len(rows) + (78 if wide else 94)

    if matched_pure and unlimited:
        title = "Both frame caps lifted"
    if matched_pure:
        height += 240
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" font-family="Segoe UI, Arial, sans-serif" role="img">',
        f'<title>osu-rs · {title}</title>',
        f'<rect width="{width}" height="{height}" rx="18" fill="{bg}"/>',
    ]

    def text(x, y, label, size=14, color=fg, weight=400, anchor="start"):
        parts.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" font-weight="{weight}" '
                     f'text-anchor="{anchor}">{escape(str(label))}</text>')

    def line(x, y, right, color=rail, stroke=1):
        parts.append(f'<path d="M{x} {y}H{right:.2f}" stroke="{color}" stroke-width="{stroke}" stroke-linecap="round"/>')

    def dot(x, y, color, radius=5):
        parts.append(f'<circle cx="{x:.2f}" cy="{y}" r="{radius}" fill="{color}"/>')

    text(pad, 30, "osu-rs  /  Windows", 14, pink, 700)
    text(end, 30, data["date"], 14, muted, 400, "end")
    text(pad, 64, title, 29 if wide else 23, fg, 700)
    if pure:
        text(pad, 88, f'{data["revision"][:8]} · {len(plays)} plays · {wall / 1000:.2f} s · DX12', 14, muted)
        stats = [(f"{fps:.1f}", "Average FPS"), (f"{cpu:.1f}%", "CPU · one core"), (f"{peak:.0f} MiB", "Peak RAM")]
        for i, (value, label) in enumerate(stats):
            x = pad + i * (width - pad * 2) // 3
            text(x, 136, value, 32 if wide else 23, pink, 700)
            text(x, 157, label, 14, muted)
        line(pad, 176, end)
        text(pad, 201, "P99 frame interval per play (ms)", 15, fg, 600)
        scale = max(p["p99_interval_ms"] for p in plays)
        for i, play in enumerate(plays):
            x = pad + (2*i+1)*(end-pad)//(2*len(plays))
            v = play["p99_interval_ms"]
            top = 286 - round(50 * v / scale)
            line(x - 18, 287, x + 18)
            parts.append(f'<rect x="{x-14}" y="{top}" width="28" height="{286-top}" rx="4" fill="{blue}"/>')
            text(x, top-8, f"{v:.3f}", 14, fg, 600, "middle")
            text(x, 309, i+1, 14, muted, 400, "middle")
    else:
        text(pad, 88, f'1080p · {data["refresh_hz"]} Hz · median of {data["rounds"]} runs × {data["seconds"]:g} s', 14, muted)
        for x, color, label in [(pad+5, pink, client_name), (pad+106, blue, "osu!lazer" + (" (cap lifted)" if unlimited and not matched_pure else ""))]:
            dot(x, 111, color)
            text(x+12, 116, label, 15, color, 600)
        for i, (key, label, unit, fmt) in enumerate(rows):
            y = 130 + i * step
            line(pad, y, end)
            text(pad, y + (31 if wide else 22), label, 16, fg, 600)
            if wide:
                text(pad, y+51, unit, 14, muted)
            else:
                text(end, y+22, unit.replace(" · rare hiccups", ""), 12, muted, 400, "end")
            start = 292 if wide else pad+4
            pair = values[key]
            for j, (value, color) in enumerate(zip(pair, (pink, blue))):
                cy = y + (22 if wide else 45) + 25*j
                stop = end - 76
                line(start, cy, stop, rail, 8)
                line(start, cy, start + (stop-start)*value/max(pair), color, 8)
                text(end, cy+5, format(value, fmt), 16, color, 700, "end")
        y = 130 + len(rows)*step
        line(pad, y, end)
        if matched_pure:
            text(pad, y+30, "Average FPS by round" if unlimited else "P99 frame gap by round (ms)", 17, fg, 700)
            column = data["columns"].index("avg_fps" if unlimited else "frame_ms_p99")
            gaps = {(r[0], r[1]): r[column] for r in data["runs"]}
            lo, hi = min(gaps.values()), max(gaps.values())
            stride = (end-pad) / data["rounds"]
            for rnd in range(1, data["rounds"]+1):
                x = pad + (rnd-.5)*stride
                points = [y+174-91*(gaps[rnd,c]-lo)/(hi-lo or 1) for c in CLIENTS]
                parts.append(f'<path d="M{x} {points[0]:.2f}V{points[1]:.2f}" stroke="{rail}" stroke-width="4"/>')
                for i, color in enumerate((pink, blue)):
                    dot(x, round(points[i]), color, 6)
                    offset = 22 if points[i] > points[1-i] or (points[0] == points[1] and i == 0) else -13
                    text(x, round(points[i])+offset, format(gaps[rnd,CLIENTS[i]], ",.0f" if unlimited else ".2f"), 14, color, 600, "middle")
                text(x, y+222, rnd, 14, muted, 400, "middle")
            y += 240
            line(pad, y, end)
        mode = "Borderless" if data["scenario"] in ("borderless-1000", MATCHED) else "Exclusive fullscreen" if matched_pure else "Fullscreen"
        text(pad, y+25, f"{mode} requested in both clients", 14, fg, 600)
        names = {"Hardware: Legacy Flip": "Exclusive fullscreen", "Composed: Flip": "Composited by Windows"}
        for i, client in enumerate(CLIENTS):
            actual = data["modes"][client]
            text(pad + (i*385 if wide else 0), y+49+(0 if wide else i*21),
                 (client_name if i == 0 else "osu!lazer") + " · " + names.get(actual, actual), 14, muted)
    return "\n".join(parts + ["</svg>", ""])
