using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using osu.Game.Beatmaps.Timing;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu.UI;
using osu.Game.Screens.Play;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>breaks</c>: <c>Player.IsBreakTime</c> as lazer's <c>BreakTracker</c> decides it. The map's break periods come from lazer's decoder,
    /// the periods the tracker keeps are built the way <c>BreakTracker.Breaks</c> builds them (<c>HasEffect</c>, end minus
    /// <c>BreakOverlay.BREAK_FADE_DURATION</c>) and the lookup is lazer's own <c>PeriodTracker.IsInAny</c>; the gameplay start is
    /// <c>DrawableOsuRuleset.GameplayStartTime</c>. The glue of <c>BreakTracker.updateBreakTime</c> (private, needs a loaded component with a clock)
    /// is written out here: in a break, else <c>time &lt; gameplayStartTime</c> (a finished score, the other term, needs a play).
    /// Probes: every period's edges (±1, ±0.5, 0 ms), the gameplay start's edges, and a sweep every 250 ms over the map.
    /// </summary>
    public static class BreaksCommand
    {
        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var beatmap = map.GetPlayable();

            var drawable = new DrawableOsuRuleset(map.Ruleset, beatmap, map.Mods);
            double gameplayStart = drawable.GameplayStartTime;

            var kept = beatmap.Breaks.Where(b => b.HasEffect).Select(b => new Period(b.StartTime, b.EndTime - BreakOverlay.BREAK_FADE_DURATION)).ToList();
            var tracker = new PeriodTracker(kept);

            var times = new SortedSet<double>();

            foreach (Period p in kept)
            {
                foreach (double d in new[] { -1.0, -0.5, 0, 0.5, 1.0 })
                {
                    times.Add(p.Start + d);
                    times.Add(p.End + d);
                }
            }

            foreach (double d in new[] { -1.0, -0.5, 0, 0.5, 1.0 })
                times.Add(gameplayStart + d);

            times.Add(-5000);
            times.Add(0);

            double last = beatmap.HitObjects.Max(o => o.GetEndTime());

            for (double t = 0; t <= last + 2000; t += 250)
                times.Add(t);

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("gameplay_start_time", JsonOut.Compact(w => w.WriteNumberValue(gameplayStart))),
                ("breaks", JsonOut.Compact(w =>
                {
                    w.WriteStartArray();

                    foreach (BreakPeriod b in beatmap.Breaks)
                    {
                        w.WriteStartObject();
                        w.Double("start", b.StartTime);
                        w.Double("end", b.EndTime);
                        w.Double("duration", b.Duration);
                        w.WriteBoolean("has_effect", b.HasEffect);
                        w.WriteEndObject();
                    }

                    w.WriteEndArray();
                })),
                ("tracker_periods", JsonOut.Compact(w =>
                {
                    w.WriteStartArray();

                    foreach (Period p in kept)
                    {
                        w.WriteStartObject();
                        w.Double("start", p.Start);
                        w.Double("end", p.End);
                        w.WriteEndObject();
                    }

                    w.WriteEndArray();
                })),
            };

            var lines = new List<string>();

            foreach (double t in times)
            {
                bool inBreak = tracker.IsInAny(t, out _);
                bool breakTime = inBreak || t < gameplayStart;
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Double("time", t);
                    w.WriteBoolean("in_break", inBreak);
                    w.WriteBoolean("is_break_time", breakTime);
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "probes", lines);
            Console.WriteLine($"breaks: {kept.Count} periods, {lines.Count} probes -> {outPath}");
        }
    }
}
