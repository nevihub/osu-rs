"""Analyse continuous Windows cursor motion. Total latency ends at CPU present return.

visual.json records [repeat, Hz, dx, injection QPC]. frames.json contains
[frames, events]. Each frame extends cursor_timing's nine columns with the
cumulative number of drained events. Events are [raw QPC, dequeue QPC, dx].
The phase probe appends build, upload, encode, submit and present durations
in ns, then CPU indices before and after rendering. Report durations in ms
once per distinct motion frame, even if several reports shared the frame.
Optional visual.json usage rows are [Hz, process CPU seconds, elapsed seconds]
in the same order as the sweep blocks.
Optional calls rows bracket SendInput in QPC ticks. Optional raw.json records
[GetMessage entry, return, handled, dispatched] per WM_INPUT. The caller and
raw thread run concurrently, so their durations must not be added together.
Use --adaptive-wait only on uninterrupted, fixed 1,000 FPS traces. It
reconstructs the scheduled deadline from frame entries, including frames
without input. The resulting lead is an estimate, not a scheduler trace.
post_motion_gap measures up to ten consecutive frame intervals without
new input after each sweep, including the first interval.
Multiple directories pool samples without joining their clocks or bursts.
first_motion is the latency of the first report of each (repeat, Hz) block,
including the first block of a run. These reports still count toward total
latency and each block's p95, even when a later move shares the same frame.
resume_gap is the present interval into that first motion frame if a
preceding idle frame exists. This catches short intervals at burst onset
that would be missed by measuring only between successive motion reports.
Optional prepared.json records [begin acquire, acquired, wake or zero,
frame entry] in QPC ticks for every frame. image_acquire measures that
interval once per motion frame, including work before the input arrived.
acquire_after_raw measures only the overlap with each report's latency.
wait_after_raw measures the part of the prepared frame's input wait after
the report arrived and before it was drained. A zero wake means no wait.
The older acquire column still measures time from frame entry to image
readiness, which is zero if the image was already available at entry.
For a single report rate, window_gap includes the rests between bursts
through ten frames after the last move (or the end of the trace).
"""
import argparse
from collections import Counter, defaultdict
import json
import math
from pathlib import Path

from cursor_timing import summarize


def adaptive_leads(frames, freq):
    """Replay App::schedule_next_frame in QPC ticks, starting without debt."""
    deadline = frames[0][2]
    for row in frames:
        yield (deadline - row[2]) * 1000 / freq
        deadline = max(deadline + freq / 1000, row[2])


def report(visual, frames, events, raw_rows=None, *, adaptive_wait=False):
    return report_many([(visual, frames, events, raw_rows)], adaptive_wait=adaptive_wait)


class _Samples:
    def __init__(self):
        self.groups = {}
        self.render_cpus = {}
        self.sweep_p95 = {}
        self.lead_streaks = {}
        self.cpu_totals = defaultdict(lambda: [0., 0.])


def _collect(samples, visual, frames, events, raw_rows, adaptive_wait):
    steps = visual["trace"]
    if not steps or not frames or visual["freq"] <= 0:
        raise ValueError("missing trace, frames or invalid QPC frequency")
    if any(len(row) != len(frames[0]) or len(row) not in (10, 17) for row in frames):
        raise ValueError("incomplete or inconsistent frame columns")
    if any(b[9] < a[9] or b[6] <= a[6] for a, b in zip(frames, frames[1:])):
        raise ValueError("out-of-order frame records")
    prepared = visual.get("prepared")
    if prepared is not None:
        for row, (begin, acquired, wake, entry) in zip(frames, prepared, strict=True):
            if entry != row[2] or begin > min(entry, acquired) or max(entry, acquired) != row[3]:
                raise ValueError("invalid or misaligned image acquisition timing")
            if wake and not acquired <= wake <= entry:
                raise ValueError("wake outside the prepared frame wait")
    scale = 1000 / visual["freq"]
    first = next((i for i, event in enumerate(events) if event[0] >= steps[0][3]), len(events))
    if len(events) - first != len(steps):
        raise ValueError("raw report count differs from injection count")
    calls = visual.get("calls")
    if calls is not None and len(calls) != len(steps):
        raise ValueError("SendInput call count differs from injection count")
    messages = {}
    if raw_rows is not None:
        for wait, stamp, handled, done in raw_rows:
            if not wait <= stamp <= handled <= done or stamp in messages:
                raise ValueError("invalid raw message timing")
            messages[stamp] = (wait, handled, done)
    phases = ("build", "upload", "encode", "submit", "present")
    sweep = []
    leads = list(adaptive_leads(frames, visual["freq"])) if adaptive_wait else []
    streak = longest = 0
    index = 0
    previous = None
    for i, (rep, hz, dx, start) in enumerate(steps, first):
        raw, seen, actual = events[i]
        while index < len(frames) and frames[index][9] <= i:
            index += 1
        if index == len(frames):
            raise ValueError("missing frame")
        row = frames[index]
        if actual != dx or not row[7] or not start <= raw <= seen <= row[4] <= row[6]:
            raise ValueError(f"unmatched report {i}")
        if i == first:
            first_frame = index
        g = samples.groups.setdefault(hz, dict(total=[], queue=[], acquire=[], gap=[], interval=[], latest=[], stop_gap=[]))
        g["total"].append((row[6] - start) * scale)
        g.setdefault("start_to_raw", []).append((raw - start) * scale)
        g.setdefault("raw_to_present", []).append((row[6] - raw) * scale)
        # A move drained inside the frame has no wait for frame entry.
        wait_ms = max(0, row[2] - seen) * scale
        g.setdefault("dequeue_to_entry", []).append(wait_ms)
        if adaptive_wait:
            # Allow 20 µs for the difference between the frame's Instant
            # and the probe QPC. Ignore brief waits on otherwise fast frames.
            near_limit = abs(leads[index] - 2) <= .020 and wait_ms >= .100
            streak = streak + 1 if near_limit else 0
            longest = max(longest, streak)
        if calls is not None:
            begin, end = calls[i - first]
            if not start <= begin <= raw or end < begin:
                raise ValueError("invalid SendInput timing")
            g.setdefault("preparation", []).append((begin - start) * scale)
            g.setdefault("send_call", []).append((end - begin) * scale)
            g.setdefault("send_to_raw", []).append((raw - begin) * scale)
            g.setdefault("after_send", []).append(max(0, raw - end) * scale)
            g.setdefault("send_to_present", []).append((row[6] - begin) * scale)
        if raw_rows is not None:
            if raw not in messages:
                raise ValueError("missing raw message timing")
            wait, handled, done = messages[raw]
            g.setdefault("handler", []).append((handled - raw) * scale)
            g.setdefault("dispatch", []).append((done - handled) * scale)
            if calls is not None:
                g.setdefault("before_wait", []).append(max(0, wait - begin) * scale)
        if not sweep:
            g.setdefault("first_motion", []).append(g["total"][-1])
            if index and frames[index - 1][9] == (frames[index - 2][9] if index > 1 else 0):
                if not frames[index - 1][7]:
                    raise ValueError("failed present before motion")
                g.setdefault("resume_gap", []).append((row[6] - frames[index - 1][6]) * scale)
        sweep.append(g["total"][-1])
        if prepared is not None:
            acq_start, acq_end, wake, _ = prepared[index]
            g.setdefault("acquire_after_raw", []).append(max(0, acq_end - max(raw, acq_start)) * scale)
            g.setdefault("wait_after_raw", []).append(max(0, min(seen, wake) - max(raw, acq_end)) * scale)
        g["queue"].append((seen - raw) * scale)
        if previous and previous[:2] == (rep, hz):
            g["interval"].append((start - previous[2]) * scale)
        if row[9] == i + 1:
            g["latest"].append(g["total"][-1])
        if not previous or previous[3] != index:
            g["acquire"].append((row[3] - row[2]) * scale)
            if prepared is not None:
                g.setdefault("image_acquire", []).append((acq_end - acq_start) * scale)
            g.setdefault("render", []).append((row[6] - row[5]) * scale)
            if len(row) == 17:
                samples.render_cpus.setdefault(hz, Counter())[row[15], row[16]] += 1
                for name, ns in zip(phases, row[10:15], strict=True):
                    if ns < 0 or not math.isfinite(ns):
                        raise ValueError("invalid render phase duration")
                    g.setdefault(name, []).append(ns / 1_000_000)
        if previous and previous[:2] == (rep, hz):
            for j in range(previous[3] + 1, index + 1):
                if not frames[j][7]:
                    raise ValueError("failed present between motion reports")
                g["gap"].append((frames[j][6] - frames[j - 1][6]) * scale)
        following = i - first + 1
        if following == len(steps) or tuple(steps[following][:2]) != (rep, hz):
            samples.sweep_p95.setdefault(hz, []).append(summarize(sweep)["p95"])
            if adaptive_wait:
                samples.lead_streaks.setdefault(hz, []).append(longest)
                streak = longest = 0
            sweep.clear()
            # Keep the first gap after motion separate from sustained pacing.
            if index + 1 < len(frames):
                if not frames[index + 1][7]:
                    raise ValueError("failed present after motion")
                g["stop_gap"].append((frames[index + 1][6] - row[6]) * scale)
            for j in range(index + 1, min(index + 11, len(frames))):
                if frames[j][9] != row[9]:
                    break
                if not frames[j][7]:
                    raise ValueError("failed present during idle recovery")
                g.setdefault("post_motion_gap", []).append((frames[j][6] - frames[j - 1][6]) * scale)
        previous = rep, hz, start, index
    if all(step[1] == hz for step in steps):
        gaps = g.setdefault("window_gap", [])
        for j in range(first_frame + 1, min(index + 11, len(frames))):
            if not frames[j][7]:
                raise ValueError("failed present in measurement window")
            gaps.append((frames[j][6] - frames[j - 1][6]) * scale)
    if "usage" in visual:
        blocks = list(dict.fromkeys((rep, hz) for rep, hz, _, _ in steps))
        for (_, expected), (hz, cpu, elapsed) in zip(blocks, visual["usage"], strict=True):
            if hz != expected or not math.isfinite(cpu) or cpu < 0 or not math.isfinite(elapsed) or elapsed <= 0:
                raise ValueError("invalid CPU sample or mismatched sweep")
            samples.cpu_totals[hz][0] += cpu
            samples.cpu_totals[hz][1] += elapsed


def report_many(trials, *, adaptive_wait=False):
    """Pool comparable runs. All timestamps and sweep boundaries stay local to a run."""
    samples = _Samples()
    previous = None
    for visual, frames, events, raw in trials:
        layout = ({step[1] for step in visual["trace"]}, "usage" in visual, "calls" in visual,
                  raw is not None, visual.get("prepared") is not None, len(frames[0]) if frames else 0)
        if previous is not None and previous != layout:
            raise ValueError("cannot pool different report rates or probe fields")
        previous = layout
        _collect(samples, visual, frames, events, raw, adaptive_wait)
    if not samples.groups:
        raise ValueError("no trials")
    results = {}
    for hz, g in samples.groups.items():
        stats = {key: summarize(values) for key, values in g.items() if values}
        for key, rate in (("interval", "reports_per_second"), ("gap", "presents_per_second"),
                          ("window_gap", "window_presents_per_second")):
            if g.get(key):
                stats[rate] = 1000 * len(g[key]) / sum(g[key])
        stats["under_half_ms"] = sum(value < .5 for value in g["total"])
        stats["first_motion_under_half_ms"] = sum(value < .5 for value in g["first_motion"])
        if "send_to_raw" in g:
            stats["send_to_raw_over_half_ms"] = sum(value > .5 for value in g["send_to_raw"])
        if "image_acquire" in g:
            stats["image_acquire_over_half_ms"] = sum(value > .5 for value in g["image_acquire"])
        stats["sweep_p95_ms"] = samples.sweep_p95[hz]
        if adaptive_wait:
            stats["sweep_longest_near_lead_limit"] = samples.lead_streaks[hz]
        if hz in samples.render_cpus:
            stats["render_cpu_pairs"] = [
                {"before": a, "after": b, "frames": count}
                for (a, b), count in sorted(samples.render_cpus[hz].items())
            ]
        stats["sweeps_under_half_ms"] = sum(p95 < .5 for p95 in samples.sweep_p95[hz])
        for key in ("total", "image_acquire", "post_motion_gap", "resume_gap", "window_gap", "gap"):
            if g.get(key):
                ordered = sorted(g[key])
                stats[key]["p99"] = ordered[math.ceil(.99 * len(ordered)) - 1]
                if key in ("gap", "window_gap", "resume_gap"):
                    stats[key]["p01"] = ordered[math.ceil(.01 * len(ordered)) - 1]
        if g["gap"]:
            stats["gaps_over_1_5_ms"] = sum(gap > 1.5 for gap in g["gap"])
            stats["gaps_under_0_6_ms"] = sum(gap < .6 for gap in g["gap"])
        if hz in samples.cpu_totals:
            cpu, elapsed = samples.cpu_totals[hz]
            stats["process_cpu_cores"] = cpu / elapsed
        results[hz] = stats
    return results


def load_trial(root):
    raw = root / "raw.json"
    prepared = root / "prepared.json"
    visual = json.loads((root / "visual.json").read_text())
    if prepared.exists():
        visual["prepared"] = json.loads(prepared.read_text())
    frames, events = json.loads((root / "frames.json").read_text())
    return visual, frames, events, json.loads(raw.read_text()) if raw.exists() else None


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", nargs="+", type=Path)
    parser.add_argument("--adaptive-wait", action="store_true",
                        help="estimate consecutive waits near the 1,000 FPS adaptive lead limit")
    args = parser.parse_args()
    if len({path.resolve() for path in args.directory}) != len(args.directory):
        parser.error("each trial directory must be unique")
    print(json.dumps(report_many(map(load_trial, args.directory), adaptive_wait=args.adaptive_wait), indent=2))
