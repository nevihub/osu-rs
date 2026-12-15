"""The muted 1080p pair. Publish only the chart inputs, never local paths or process records."""
from html import escape
from math import isfinite
from statistics import median

CLIENTS = ("osu-rs", "lazer")
CAPPED = ("exclusive-1000", "borderless-1000")
UNLIMITED = "exclusive-unlimited"
SCENARIOS = (*CAPPED, UNLIMITED)
UNLIMITED_COLUMNS = [
    "round", "client", "avg_fps", "low_1pct_fps", "frame_ms_p99", "frame_ms_p99_9",
    "frame_ms_max", "cpu_percent_of_one_core_avg", "working_set_mb_peak", "frames_in_window",
]
UNLIMITED_ROWS = [
    ("frame_ms_max", "Worst stutter spike", "ms in 60 s · lower is better", ".2f"),
    ("low_1pct_fps", "1% low FPS", "Higher is better", ",.0f"),
    ("frame_ms_p99_9", "Frame time (P99.9)", "ms · rare hiccups · lower is better", ".2f"),
    ("frame_ms_p99", "Frame time (P99)", "ms · lower is better", ".2f"),
    ("working_set_mb_peak", "Peak memory", "MiB · lower is better", ".0f"),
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
    return dict(source_sha256=digest, scenario=play["id"], date=date, map_search=play["map_search"],
                seconds=play["seconds"], rounds=play["rounds_requested"], refresh_hz=rates.pop(),
                modes=modes, columns=cols, runs=rows)


def medians(data):
    rows, n, cols = data["runs"], data["rounds"], data["columns"]
    unlimited = data["scenario"] == UNLIMITED
    schemas = (UNLIMITED_COLUMNS,) if unlimited else (COLUMNS, LEGACY_COLUMNS)
    if (data.get("sample") or data["scenario"] not in SCENARIOS or cols not in schemas
            or n < 8 or n % 2 or len(rows) != 2 * n or data["refresh_hz"] <= 1 or data["seconds"] <= 0):
        raise ValueError("need at least eight complete, balanced rounds")
    if set(data["modes"]) != set(CLIENTS) or not all(data["modes"].values()):
        raise ValueError("missing presentation mode")
    if data["scenario"] == "borderless-1000" and data["modes"]["osu-rs"] != data["modes"]["lazer"]:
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
        if unlimited:
            _, _, fps, low, p99, p999, worst, _, _, frames = row
            if (low > fps or not p99 <= p999 <= worst or type(frames) is not int
                    or abs(frames / data["seconds"] - fps) > fps * 0.01):
                raise ValueError("inconsistent uncapped frame metrics")
    return {cols[k]: [median(row[k] for row in rows if row[1] == c) for c in CLIENTS] for k in range(2, len(cols))}


def render(data, theme, wide):
    values = medians(data)
    unlimited = data["scenario"] == UNLIMITED
    title = "Uncapped gameplay" if unlimited else "Gameplay responsiveness"
    dark = theme["bg"].lower() != "#ffffff"
    bg = "#16161d" if dark else "#ffffff"
    fg = "#f3f4f6" if dark else "#111827"
    muted = "#9ca3af" if dark else "#6b7280"
    pink = "#ec6ca6" if dark else "#d9468f"
    accent = "#b92167" if unlimited and not dark else pink
    slate = "#8c91a4" if dark else "#94a3b8"
    divider = "#ffffff" if dark else "#000000"
    border = "#262734" if dark else "#e5e7eb"

    active_rows = UNLIMITED_ROWS if unlimited else [row for row in ROWS if row[0] in values]
    pad = 28 if wide else 20
    row_h = 70 if wide else 90
    header_h = 136 if wide else 148
    footer_h = 72 if wide else 84
    width = 880 if wide else 440
    height = header_h + len(active_rows) * row_h + footer_h

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" font-family="Segoe UI, Helvetica, Arial, sans-serif" role="img">',
        f'<title>osu-rs vs osu!lazer {title.lower()} at 1920 × 1080</title>',
        f'<rect x="0.5" y="0.5" width="{width - 1}" height="{height - 1}" rx="12" fill="{bg}" stroke="{border}"/>',
    ]

    def text(x, y, value, size=14, fill=fg, weight=400, anchor="start", extra=""):
        parts.append(
            f'<text x="{x}" y="{y}" font-size="{size}" fill="{fill}" font-weight="{weight}" '
            f'text-anchor="{anchor}"{extra}>{escape(value)}</text>'
        )

    text(pad, 34, "osu-rs / PERFORMANCE", 12, accent, weight=700, extra=' letter-spacing="0.04em"')
    text(pad, 66, title, 28 if wide else 23, fg, weight=700)
    sub = f'1920 × 1080 · {data["refresh_hz"]} Hz · '
    if unlimited:
        sub += f'Median of {data["rounds"]} runs · {data["seconds"]:g} s each'
    else:
        sub += ("1,000 FPS cap · " if wide else "") + f'median of {data["rounds"]} runs · lower is better'
    text(pad, 90 if wide else 88, sub, 13 if wide else 12, muted)

    # Legend
    ly = 114 if wide else 112
    parts.append(f'<rect x="{pad}" y="{ly - 10}" width="11" height="11" rx="3" fill="{pink}"/>')
    text(pad + 18, ly, "osu-rs", 13, fg, weight=500)
    parts.append(f'<rect x="{pad + 88}" y="{ly - 10}" width="11" height="11" rx="3" fill="{slate}"/>')
    text(pad + 106, ly, "osu!lazer (cap lifted for this test)" if unlimited else "osu!lazer", 13, fg, weight=500)
    text(width - pad, 34, data["date"], 12, muted, anchor="end")

    bar_x = (292 if unlimited else 342) if wide else pad
    bar_max = (width - pad - bar_x - 62) if wide else (width - 2 * pad - 58)
    if unlimited:
        bar_max -= 12  # room for three-digit CPU percentages

    for idx, (col_key, label, unit, fmt) in enumerate(active_rows):
        y = header_h + idx * row_h
        if idx > 0:
            parts.append(f'<path d="M{pad} {y}H{width - pad}" stroke="{divider}" opacity=".10"/>')
        pair = values[col_key]
        hi = max(pair)
        if wide:
            text(pad, y + 30, label, 15, fg, weight=600)
            text(pad, y + 50, unit, 12.5, muted)
            bar_top = y + 15
        else:
            text(pad, y + 23, label, 14.5, fg, weight=600)
            text(width - pad, y + 23, unit, 12, muted, anchor="end")
            bar_top = y + 35
        for j, v in enumerate(pair):
            by = bar_top + j * 23
            bw = max(6.0, bar_max * v / hi)
            col = pink if j == 0 else slate
            val_col = accent if j == 0 else muted
            number = format(v, fmt)
            if unlimited and col_key == "cpu_percent_of_one_core_avg":
                number += "%"
            parts.append(f'<rect x="{bar_x}" y="{by}" width="{bw:.2f}" height="15" rx="4" fill="{col}"/>')
            text(bar_x + bw + 10, by + 12, number, 14 if unlimited else 13, val_col, weight=600 if j == 0 else 400)

    fy = header_h + len(active_rows) * row_h + 4
    parts.append(f'<path d="M{pad} {fy}H{width - pad}" stroke="{divider}" opacity=".10"/>')
    mode_label = "Borderless" if data["scenario"] == "borderless-1000" else "Fullscreen"
    descriptions = {"Hardware: Legacy Flip": "Exclusive fullscreen", "Composed: Flip": "Composited by Windows"}
    modes = []
    for client, name in zip(CLIENTS, ("osu-rs", "osu!lazer")):
        mode = data["modes"][client]
        modes.append(name + (" · " if unlimited else ": ") + descriptions.get(mode, mode))
    modes_str = ("     /     " if unlimited else " · ").join(modes)
    text(pad, fy + 26, f"{mode_label} requested in both clients", 12.5, fg if unlimited else pink, weight=600)
    if unlimited and wide:
        text(pad, fy + 48, modes_str, 13, muted)
    elif unlimited:
        for i, mode in enumerate(modes):
            text(pad, fy + 47 + 18 * i, mode, 13, muted)
    elif wide:
        text(pad, fy + 46, f'Windows muted autoplay ({data["rounds"]} × {data["seconds"]:g} s) · {modes_str}', 12, muted)
    else:
        text(pad, fy + 45, f'Windows muted autoplay ({data["rounds"]} × {data["seconds"]:g} s)', 11.5, muted)
        text(pad, fy + 63, modes_str, 11.5, muted)

    parts.append("</svg>")
    return "\n".join(parts) + "\n"
