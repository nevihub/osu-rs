"""Read the Windows cursor step probe's visual.json and frames.json offline.

Each step is [block, dx, injection QPC, baseline, captures]. A capture stores
start/end ms relative to injection, pixel count and centroid x/y. Frame rows
store raw move, dequeue, entry, acquire return, drain end, render start and
CPU present return in QPC ticks, then a presented flag. The early redraw
probe appends a request marker (0 normal, 1 immediate, 2 spin). No scan-out timestamps.
"""
import argparse
import json
import math
from pathlib import Path
import statistics


def summarize(values):
    values = sorted(values)
    return dict(n=len(values), median=statistics.median(values),
                p95=values[math.ceil(.95 * len(values)) - 1], maximum=values[-1])


def report(visual, frames):
    freq = visual["freq"]
    if freq <= 0:
        raise ValueError("invalid QPC frequency")
    moves = [frame for frame in frames if frame[0]]
    groups = {}
    steps = visual["trace"]
    for index, (_, dx, start, baseline, captures) in enumerate(steps):
        stop = steps[index + 1][2] if index + 1 < len(steps) else frames[-1][6] + 1
        matches = [frame for frame in moves if start <= frame[0] < stop]
        if len(matches) != 1 or not matches[0][7]:
            raise ValueError(f"step {index + 1} needs exactly one presented move")
        frame = matches[0]
        if len(frame) != 8 and not (len(frame) == 9 and frame[8] in (0, 1, 2)):
            raise ValueError(f"invalid probe row at step {index + 1}")
        raw, seen, entry, acquired, drained, render, returned, _ = frame[:8]
        if not (start <= raw <= seen <= drained <= render <= returned and entry <= acquired <= drained):
            raise ValueError(f"invalid clock order at step {index + 1}")
        result = {"step": index + 1, "cpu_present_ms": (returned - start) * 1000 / freq,
                  "injection_to_raw_ms": (raw - start) * 1000 / freq,
                  "raw_to_dequeue_ms": (seen - raw) * 1000 / freq,
                  # Signed offset. A move may be dequeued inside an already-started frame.
                  "dequeue_to_entry_ms": (entry - seen) * 1000 / freq,
                  "entry_to_acquire_ms": (acquired - entry) * 1000 / freq,
                  "acquire_to_drain_ms": (drained - acquired) * 1000 / freq,
                  "drain_to_render_ms": (render - drained) * 1000 / freq,
                  "render_to_return_ms": (returned - render) * 1000 / freq}
        if baseline is not None:
            if not dx or baseline[3] is None:
                raise ValueError(f"missing baseline at step {index + 1}")
            for number, (begin, end, _, x, _) in enumerate(captures, 1):
                if x is not None and (x - baseline[3]) / dx >= .5:
                    result.update(capture_number=number, capture_start_ms=begin,
                                  capture_duration_ms=end - begin, capture_end_ms=end)
                    break
            else:
                raise ValueError(f"no observed movement at step {index + 1}")
        elif captures:
            raise ValueError(f"unexpected captures at step {index + 1}")
        groups.setdefault("capture" if baseline is not None else "control", []).append(result)

    output = {}
    for name, rows in groups.items():
        output[name] = {key: summarize(row[key] for row in rows)
                        for key in rows[0] if key.endswith("_ms")}
        output[name]["slowest_cpu_present"] = max(rows, key=lambda row: row["cpu_present_ms"])
        if name == "capture":
            output[name]["slowest_capture"] = max(rows, key=lambda row: row["capture_end_ms"])
            output[name]["first_capture_hits"] = sum(row["capture_number"] == 1 for row in rows)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    directory = parser.parse_args().directory
    print(json.dumps(report(json.loads((directory / "visual.json").read_text()),
                            json.loads((directory / "frames.json").read_text())), indent=2))
