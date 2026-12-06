using System;
using System.Collections.Generic;
using System.Linq;
using osu.Game.Online.API;
using osu.Game.Rulesets.Difficulty;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Difficulty;
using osu.Game.Rulesets.Osu.Mods;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>perf &lt;map.osu&gt; -o out.json</c>: what lazer's <c>OsuPerformanceCalculator</c> gives for made-up scores of one map: a fixed list of mod
    /// sets times a fixed list of score shapes (a perfect play, a full combo with Oks and Mehs, a few misses, a messy play, only misses). The score
    /// shapes are fractions of the map's object counts, the integers are written into the file so a test builds the same score. Each case also holds the
    /// perfect play's performance (the "Maximum" of the performance breakdown chart). Format: reference/golden/SCHEMA.md ("perf").
    /// </summary>
    public static class PerfCommand
    {
        private sealed record ModCase(string Name, Func<Mod[]> Mods);

        private static OsuModDoubleTime dt(double rate = 1.5) => new OsuModDoubleTime { SpeedChange = { Value = rate } };

        private static readonly ModCase[] MODS =
        {
            new("NM", () => Array.Empty<Mod>()),
            new("HD", () => new Mod[] { new OsuModHidden() }),
            new("HR", () => new Mod[] { new OsuModHardRock() }),
            new("EZ", () => new Mod[] { new OsuModEasy() }),
            new("FL", () => new Mod[] { new OsuModFlashlight() }),
            new("TC", () => new Mod[] { new OsuModTraceable() }),
            new("DT", () => new Mod[] { dt() }),
            new("HT", () => new Mod[] { new OsuModHalfTime() }),
            new("DT+HR", () => new Mod[] { dt(), new OsuModHardRock() }),
            new("HD+DT+FL", () => new Mod[] { new OsuModHidden(), dt(), new OsuModFlashlight() }),
            new("NF", () => new Mod[] { new OsuModNoFail() }),
            new("SO", () => new Mod[] { new OsuModSpunOut() }),
            new("CL", () => new Mod[] { new OsuModClassic() }),
            new("CL+DT", () => new Mod[] { new OsuModClassic(), dt() }),
            new("TC+DT", () => new Mod[] { new OsuModTraceable(), dt() }),
        };

        private sealed record Shape(string Name, double Ok, double Meh, double Miss, double TailMiss, int TickMiss, double Combo);

        private static readonly Shape[] SHAPES =
        {
            new("perfect", 0, 0, 0, 0, 0, 1),
            new("fc_oks", 1 / 20.0, 1 / 50.0, 0, 0, 0, 1),
            new("few_misses", 1 / 15.0, 0, 0, 0.1, 4, 0.6),
            new("messy", 1 / 8.0, 1 / 12.0, 1 / 10.0, 0.5, 9, 0.3),
            new("only_misses", 0, 0, 1, 1, 0, 0),
        };

        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var ruleset = new OsuRuleset();
            var lines = new List<string>();

            foreach (var mc in MODS)
            {
                Mod[] mods = mc.Mods();

                if (!ModUtils.CheckCompatibleSet(mods, out var invalid))
                    throw new InvalidOperationException($"perf case {mc.Name}: lazer rejects the mod set: {string.Join("+", invalid.Select(m => m.Acronym))}");

                var attr = (OsuDifficultyAttributes)ruleset.CreateDifficultyCalculator(map.Working).Calculate(mods);
                int objects = attr.HitCircleCount + attr.SliderCount + attr.SpinnerCount;
                var calculator = new OsuPerformanceCalculator();

                // lazer: BeatmapDifficultyCache.computeDifficulty (the perfect score)
                var perfectScore = new ScoreInfo(map.Working.BeatmapInfo, ruleset.RulesetInfo)
                {
                    Passed = true,
                    Accuracy = 1,
                    Mods = mods,
                    MaxCombo = attr.MaxCombo,
                    Statistics = new Dictionary<HitResult, int>
                    {
                        [HitResult.Great] = objects,
                        [HitResult.SliderTailHit] = attr.SliderCount,
                    },
                };
                var perfect = (OsuPerformanceAttributes)calculator.Calculate(perfectScore, attr);

                foreach (var shape in SHAPES)
                {
                    int miss = (int)Math.Round(objects * shape.Miss);
                    int ok = Math.Min((int)Math.Round(objects * shape.Ok), objects - miss);
                    int meh = Math.Min((int)Math.Round(objects * shape.Meh), objects - miss - ok);
                    int great = objects - miss - ok - meh;
                    int tail = attr.SliderCount - (int)Math.Round(attr.SliderCount * shape.TailMiss);
                    int combo = (int)Math.Round(attr.MaxCombo * shape.Combo);
                    double accuracy = objects == 0 ? 1 : (great * 300.0 + ok * 100.0 + meh * 50.0) / (objects * 300.0);

                    var score = new ScoreInfo(map.Working.BeatmapInfo, ruleset.RulesetInfo)
                    {
                        Passed = true,
                        Accuracy = accuracy,
                        Mods = mods,
                        MaxCombo = combo,
                        Statistics = new Dictionary<HitResult, int>
                        {
                            [HitResult.Great] = great,
                            [HitResult.Ok] = ok,
                            [HitResult.Meh] = meh,
                            [HitResult.Miss] = miss,
                            [HitResult.SliderTailHit] = tail,
                            [HitResult.LargeTickMiss] = shape.TickMiss,
                        },
                    };

                    var p = (OsuPerformanceAttributes)calculator.Calculate(score, attr);

                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("name", $"{mc.Name}.{shape.Name}");
                        w.WriteStartArray("mods");

                        foreach (Mod m in mods)
                        {
                            var api = new APIMod(m);
                            w.WriteStartObject();
                            w.WriteString("acronym", m.Acronym);
                            w.WriteStartObject("settings");

                            foreach (var kv in api.Settings.OrderBy(kv => kv.Key, StringComparer.Ordinal))
                                w.WriteString(kv.Key, kv.Value?.ToString() ?? "null");

                            w.WriteEndObject();
                            w.WriteEndObject();
                        }

                        w.WriteEndArray();
                        w.Double("accuracy", accuracy);
                        w.Int("max_combo", combo);
                        w.Int("great", great);
                        w.Int("ok", ok);
                        w.Int("meh", meh);
                        w.Int("miss", miss);
                        w.Int("slider_tail_hit", tail);
                        w.Int("large_tick_miss", shape.TickMiss);
                        writeAttributes(w, "performance", p);
                        writeAttributes(w, "perfect", perfect);
                        w.WriteEndObject();
                    }));
                }
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
            };

            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"perf: {lines.Count} cases -> {outPath}");
        }

        private static void writeAttributes(System.Text.Json.Utf8JsonWriter w, string name, OsuPerformanceAttributes p)
        {
            w.WriteStartObject(name);
            w.Double("aim", p.Aim);
            w.Double("speed", p.Speed);
            w.Double("accuracy", p.Accuracy);
            w.Double("flashlight", p.Flashlight);
            w.Double("reading", p.Reading);
            w.Double("effective_miss_count", p.EffectiveMissCount);
            w.Double("combo_based_estimated_miss_count", p.ComboBasedEstimatedMissCount);
            w.Double("aim_estimated_slider_breaks", p.AimEstimatedSliderBreaks);
            w.Double("speed_estimated_slider_breaks", p.SpeedEstimatedSliderBreaks);
            if (p.SpeedDeviation is double d) w.Double("speed_deviation", d);
            else w.WriteNull("speed_deviation");
            w.Double("total", p.Total);
            w.WriteEndObject();
        }
    }
}
