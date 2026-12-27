"""Summarise private Pure input traces without exporting player, map, key or cursor data."""
import argparse
import json
import math
from pathlib import Path

COUNTS = ("omitted_buttons", "omitted_moves", "omitted_results", "unavailable_sounds",
          "unmatched_sounds", "pending", "live_updates", "coalesced_ticks")
DOWNS = {key + "_down" for key in ("Z", "X", "MouseLeft", "MouseRight")}


def distribution(samples):
    """Nearest-rank percentiles. Empty measurements stay missing."""
    if not samples:
        return {"count": 0, "p50": None, "p95": None}
    ordered = sorted(samples)
    return {"count": len(samples), **{
        f"p{p}": round(ordered[math.ceil(len(samples) * p / 100) - 1], 5) for p in (50, 95)
    }}


def number(value):
    if type(value) not in (int, float) or not math.isfinite(value):
        raise ValueError("invalid timestamp")
    return value


def count(value):
    if type(value) is not int or value < 0:
        raise ValueError("invalid counter")
    return value


def summarise(play):
    trace = play["input_trace"]
    if trace["version"] != 1 or type(play["lazer_input_timing"]) is not bool:
        raise ValueError("unsupported input trace")
    totals = {k: count(trace[k]) for k in COUNTS}
    dropped = play.get("raw_dropped")
    totals["raw_dropped"] = None if dropped is None else count(dropped)
    samples = {k: [] for k in ("assignment_minus_report", "judged", "queued", "mix",
                               "reported_device_delay", "render_start", "present_return")}
    raw = window = with_result = with_audio = 0
    for event in trace["events"]:
        if event["kind"] not in DOWNS:
            continue
        if event["source"] == "Winit":
            window += 1
            continue
        if event["source"] != "Raw":
            raise ValueError("unknown input source")
        raw += 1
        with_result += bool(event["dispatch_results"])
        with_audio += bool(event["mixed_sounds"])
        delta = number(event["assigned_map_ms"]) - number(event["report_map_ms"])
        samples["assignment_minus_report"].append(number(delta))
        # Both branches start at the OS report. Audio can mix before or after a draw.
        def stamp(row, key, earliest=0):
            value = row[key + "_ms"]
            if value is None:
                return earliest
            if number(value) < earliest:
                raise ValueError(f"out-of-order {key} timestamp")
            samples[key].append(value)
            return value
        judged = stamp(event, "judged")
        render = stamp(event, "render_start", judged)
        stamp(event, "present_return", render)
        for voice in event["mixed_sounds"]:
            queued = stamp(voice, "queued", judged)
            stamp(voice, "mix", queued)
            stamp(voice, "reported_device_delay")
    return dict(lazer_input_timing=play["lazer_input_timing"], raw_presses=raw,
                window_presses=window, raw_with_dispatch_result=with_result,
                raw_with_mixed_sound=with_audio, counts=totals,
                ms={k: distribution(v) for k, v in samples.items()})


def summaries(doc):
    plays = list(doc["plays"])
    if doc.get("in_progress") is not None:
        plays.append(doc["in_progress"])
    results = [summarise(p) for p in plays if "input_trace" in p]
    if not results:
        raise ValueError("no traced plays in this diagnostics file")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("diagnostics", type=Path)
    args = parser.parse_args()
    try:
        data = summaries(json.loads(args.diagnostics.read_bytes()))
        print(json.dumps(data, indent=2, allow_nan=False))
    except (KeyError, OSError, TypeError, ValueError, OverflowError) as e:
        parser.error(str(e))


if __name__ == "__main__":
    main()
