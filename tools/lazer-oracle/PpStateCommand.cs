using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading;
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
    /// <c>pp-state &lt;map.osu&gt; -o out.json</c>: what lazer's pp counter shows. For a fixed list of mod sets, the difficulty attributes after the first N
    /// objects (<c>DifficultyCalculator.CalculateTimed</c>, as <c>PerformancePointsCounter</c> reads them) and <c>OsuPerformanceCalculator</c> on a made-up score of
    /// those N objects (the score shapes of <c>perf</c>). Classic sets also get scores with a <c>LegacyTotalScore</c> (the legacy score miss calculator runs).
    /// The full attributes (legacy score attributes included) are written beside each case. Format: reference/golden/SCHEMA.md ("pp-state").
    /// </summary>
    public static class PpStateCommand
    {
        private sealed record ModCase(string Name, Func<Mod[]> Mods);

        private static OsuModDoubleTime dt() => new OsuModDoubleTime { SpeedChange = { Value = 1.5 } };

        private static readonly ModCase[] MODS =
        {
            new("NM", () => Array.Empty<Mod>()),
            new("HD", () => new Mod[] { new OsuModHidden() }),
            new("HR", () => new Mod[] { new OsuModHardRock() }),
            new("EZ+HT", () => new Mod[] { new OsuModEasy(), new OsuModHalfTime() }),
            new("DT", () => new Mod[] { dt() }),
            new("FL", () => new Mod[] { new OsuModFlashlight() }),
            new("TC", () => new Mod[] { new OsuModTraceable() }),
            new("NF", () => new Mod[] { new OsuModNoFail() }),
            new("SO", () => new Mod[] { new OsuModSpunOut() }),
            new("HD+DT+FL", () => new Mod[] { new OsuModHidden(), dt(), new OsuModFlashlight() }),
            new("CL", () => new Mod[] { new OsuModClassic() }),
            new("CL+DT", () => new Mod[] { new OsuModClassic(), dt() }),
            new("CL+HD+HR", () => new Mod[] { new OsuModClassic(), new OsuModHidden(), new OsuModHardRock() }),
            new("CL+NF+SO", () => new Mod[] { new OsuModClassic(), new OsuModNoFail(), new OsuModSpunOut() }),
            new("CL+EZ+HT+FL", () => new Mod[] { new OsuModClassic(), new OsuModEasy(), new OsuModHalfTime(), new OsuModFlashlight() }),
        };

        private sealed record Shape(string Name, double Ok, double Meh, double Miss, double TailMiss, int TickMiss, double Combo);

        private static readonly Shape[] SHAPES =
        {
            new("perfect", 0, 0, 0, 0, 0, 1),
            new("fc_oks", 1 / 20.0, 1 / 50.0, 0, 0, 0, 1),
            new("late_break", 1 / 30.0, 0, 1 / 60.0, 0.05, 2, 0.85),
            new("few_misses", 1 / 15.0, 0, 1 / 40.0, 0.1, 4, 0.6),
            new("messy", 1 / 8.0, 1 / 12.0, 1 / 10.0, 0.5, 9, 0.3),
        };

        /// <summary>
        /// The legacy total score is made up as the score a play would have had at its max combo (the formula of <c>OsuLegacyScoreMissCalculator</c> with the
        /// mods' multiplier left out) times 1 plus these: negative (nothing left over: the maximum miss count), small (score-based count above 1), large (the 1 floor).
        /// </summary>
        private static readonly double[] LEGACY_EXTRA = { -0.2, 0.05, 0.3, 1, 4 };

        private static double legacyScoreAtCombo(OsuDifficultyAttributes attr, double accuracy, int totalHits, int miss, double combo)
        {
            double comboScore = attr.MaximumLegacyComboScore / (300.0 / 25.0 * attr.LegacyScoreBaseMultiplier);
            double perObject = (attr.MaxCombo - 2) * attr.MaxCombo / Math.Max(attr.MaxCombo + 2 * (comboScore - 1), 1);
            double objects = combo / perObject - 1;
            double score = perObject > 0 ? (2 * (perObject - 1) + (objects - 1) * perObject) * objects / 2 : 0;
            score *= accuracy * 300 / 25 * attr.LegacyScoreBaseMultiplier;
            return score + (300 + attr.NestedScorePerObject) * accuracy * ((totalHits - miss) * combo / attr.MaxCombo);
        }

        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var ruleset = new OsuRuleset();
            var lines = new List<string>();
            int total = map.Working.Beatmap.HitObjects.Count;

            var prefixes = new SortedSet<int> { 1, Math.Min(3, total), Math.Max(1, (int)Math.Ceiling(total * 0.1)), Math.Max(1, (int)Math.Ceiling(total * 0.5)), total };
            int mid = prefixes.ElementAt(prefixes.Count / 2);

            foreach (var mc in MODS)
            {
                Mod[] mods = mc.Mods();

                if (!ModUtils.CheckCompatibleSet(mods, out var invalid))
                    throw new InvalidOperationException($"pp-state case {mc.Name}: lazer rejects the mod set: {string.Join("+", invalid.Select(m => m.Acronym))}");

                bool classic = mods.Any(m => m is OsuModClassic);
                var timed = ruleset.CreateDifficultyCalculator(map.Working).CalculateTimed(mods, new CancellationTokenSource(TimeSpan.FromMinutes(30)).Token);

                if (timed.Count != total)
                    throw new InvalidOperationException($"CalculateTimed gave {timed.Count} entries for {total} objects");

                foreach (int n in prefixes)
                {
                    var attr = (OsuDifficultyAttributes)timed[n - 1].Attributes;
                    int objects = attr.HitCircleCount + attr.SliderCount + attr.SpinnerCount;

                    if (objects != n)
                        throw new InvalidOperationException($"prefix {n}: attributes count {objects} objects");

                    foreach (var shape in SHAPES)
                    {
                        int miss = (int)Math.Round(objects * shape.Miss);
                        int ok = Math.Min((int)Math.Round(objects * shape.Ok), objects - miss);
                        int meh = Math.Min((int)Math.Round(objects * shape.Meh), objects - miss - ok);
                        int great = objects - miss - ok - meh;
                        int tail = attr.SliderCount - (int)Math.Round(attr.SliderCount * shape.TailMiss);
                        int combo = (int)Math.Round(attr.MaxCombo * shape.Combo);
                        double accuracy = (great * 300.0 + ok * 100.0 + meh * 50.0) / (objects * 300.0);

                        // one plain case; classic sets also with legacy total scores (made up: fractions of a rough maximum)
                        var legacyTotals = new List<long?> { null };

                        if (classic && shape.Name != "perfect" && (n == total || n == mid))
                        {
                            double atMaxCombo = legacyScoreAtCombo(attr, accuracy, objects, miss, combo);
                            legacyTotals.AddRange(LEGACY_EXTRA.Select(g => (long?)Math.Max(1, (long)Math.Round(atMaxCombo * (1 + g)))));
                        }

                        foreach (long? legacy in legacyTotals)
                        {
                            var score = new ScoreInfo(map.Working.BeatmapInfo, ruleset.RulesetInfo)
                            {
                                Passed = true,
                                Accuracy = accuracy,
                                Mods = mods,
                                MaxCombo = combo,
                                LegacyTotalScore = legacy,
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

                            // a calculator per score: lazer's keeps its estimated slider breaks from the last score when the next has no miss (they are only read
                            // when it has misses, so no pp changes, but the attributes would show the old numbers)
                            var p = (OsuPerformanceAttributes)new OsuPerformanceCalculator().Calculate(score, attr);

                            lines.Add(JsonOut.Compact(w =>
                            {
                                w.WriteStartObject();
                                w.WriteString("name", $"{mc.Name}.{n}.{shape.Name}" + (legacy == null ? "" : $".legacy{legacy}"));
                                w.WriteStartArray("mods");
                                foreach (Mod m in mods) w.WriteStringValue(m.Acronym);
                                w.WriteEndArray();
                                w.Int("objects", n);
                                w.Double("accuracy", accuracy);
                                w.Int("max_combo", combo);
                                w.Int("great", great);
                                w.Int("ok", ok);
                                w.Int("meh", meh);
                                w.Int("miss", miss);
                                w.Int("slider_tail_hit", tail);
                                w.Int("large_tick_miss", shape.TickMiss);
                                if (legacy is long l) w.WriteNumber("legacy_total_score", l);
                                else w.WriteNull("legacy_total_score");
                                writeDifficulty(w, attr);
                                writePerformance(w, p);
                                w.WriteEndObject();
                            }));
                        }
                    }
                }
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
            };

            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"pp-state: {lines.Count} cases -> {outPath}");
        }

        /// <summary>A double; NaN and infinities (which JSON cannot hold) as their names.</summary>
        private static void num(Utf8JsonWriter w, string name, double v)
        {
            if (double.IsFinite(v)) w.WriteNumber(name, v);
            else w.WriteString(name, v.ToString(System.Globalization.CultureInfo.InvariantCulture));
        }

        private static void writeDifficulty(Utf8JsonWriter w, OsuDifficultyAttributes a)
        {
            w.WriteStartObject("difficulty");
            num(w, "star_rating", a.StarRating);
            w.Int("max_combo", a.MaxCombo);
            w.Int("hit_circle_count", a.HitCircleCount);
            w.Int("slider_count", a.SliderCount);
            w.Int("spinner_count", a.SpinnerCount);
            num(w, "aim_difficulty", a.AimDifficulty);
            num(w, "aim_difficult_slider_count", a.AimDifficultSliderCount);
            num(w, "speed_difficulty", a.SpeedDifficulty);
            num(w, "speed_note_count", a.SpeedNoteCount);
            if (a.FlashlightDifficulty is double f) num(w, "flashlight_difficulty", f);
            else w.WriteNull("flashlight_difficulty");
            num(w, "reading_difficulty", a.ReadingDifficulty);
            num(w, "slider_factor", a.SliderFactor);
            num(w, "aim_top_weighted_slider_factor", a.AimTopWeightedSliderFactor);
            num(w, "speed_top_weighted_slider_factor", a.SpeedTopWeightedSliderFactor);
            num(w, "aim_difficult_strain_count", a.AimDifficultStrainCount);
            num(w, "speed_difficult_strain_count", a.SpeedDifficultStrainCount);
            num(w, "reading_difficult_note_count", a.ReadingDifficultNoteCount);
            num(w, "nested_score_per_object", a.NestedScorePerObject);
            num(w, "legacy_score_base_multiplier", a.LegacyScoreBaseMultiplier);
            num(w, "maximum_legacy_combo_score", a.MaximumLegacyComboScore);
            w.WriteEndObject();
        }

        private static void writePerformance(Utf8JsonWriter w, OsuPerformanceAttributes p)
        {
            w.WriteStartObject("performance");
            num(w, "aim", p.Aim);
            num(w, "speed", p.Speed);
            num(w, "accuracy", p.Accuracy);
            num(w, "flashlight", p.Flashlight);
            num(w, "reading", p.Reading);
            num(w, "effective_miss_count", p.EffectiveMissCount);
            num(w, "combo_based_estimated_miss_count", p.ComboBasedEstimatedMissCount);
            if (p.ScoreBasedEstimatedMissCount is double s) num(w, "score_based_estimated_miss_count", s);
            else w.WriteNull("score_based_estimated_miss_count");
            num(w, "aim_estimated_slider_breaks", p.AimEstimatedSliderBreaks);
            num(w, "speed_estimated_slider_breaks", p.SpeedEstimatedSliderBreaks);
            if (p.SpeedDeviation is double d) num(w, "speed_deviation", d);
            else w.WriteNull("speed_deviation");
            num(w, "total", p.Total);
            w.WriteEndObject();
        }
    }
}
