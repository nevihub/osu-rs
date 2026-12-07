using System;
using System.Collections.Generic;
using System.Linq;
using osu.Game.Online.API;
using osu.Game.Rulesets.Difficulty;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Difficulty;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>pp-mods &lt;map.osu&gt; -o out.json</c>: lazer's star rating and performance for every osu!standard mod, alone and in combinations: every mod of
    /// the ruleset (the Fun mods and the System mods too, so the files show which ones change nothing) and a list of combinations that reach each
    /// calculator branch (Relax, Autopilot, Touch Device, Magnetised, Deflate, Blinds, Traceable, the map mods, rate mods with them ...).
    /// One case per mod set: the mods (acronym and the settings that differ from their defaults), the clock rate, the difficulty attributes, and
    /// for three score shapes the performance of the score and of a perfect play. Mods are written as specs (<c>RD:Seed=1234;AngleSharpness=5</c>), the
    /// way every other oracle command takes them. Format: reference/golden/SCHEMA.md ("pp-mods").
    /// </summary>
    public static class PpModsCommand
    {
        /// <summary>Every mod set of the files. Each token is a spec for <see cref="LoadedMap.CreateModWithSettings"/>; a case is its tokens joined by +.</summary>
        public static readonly string[] CASES =
        {
            "NM",
            // every mod of the ruleset alone
            "EZ", "NF", "HT", "DC", "HR", "SD", "PF", "DT", "NC", "HD", "HD:OnlyFadeApproachCircles=true", "TC", "FL", "BL", "ST", "AC",
            "TP:Seed=1234", "TP:Seed=77;Metronome=false",
            "DA:ApproachRate=9.5", "DA:CircleSize=6;OverallDifficulty=9", "DA:ApproachRate=11;ExtendedLimits=true",
            "CL", "RD:Seed=1234", "RD:Seed=99;AngleSharpness=3", "MR", "MR:Reflection=Vertical", "MR:Reflection=Both", "AL", "SG",
            "AT", "CN", "RX", "AP", "SO", "TD", "SV2",
            "TR", "WG", "SI", "GR", "DF", "DF:StartScale=9", "WU", "WD", "BR", "AD", "MU", "NS", "MG", "MG:AttractionStrength=0.9", "RP", "AS", "FR", "BU", "SY", "DP", "BM",
            "DT:SpeedChange=1.3", "HT:SpeedChange=0.6",
            // Relax and Autopilot reach every skill
            "RX+DT", "RX+HR", "RX+HD", "RX+HD+DT", "RX+EZ+NF", "RX+FL", "RX+FL+HD+DT", "RX+TD", "RX+CL", "RX+TC", "RX+BL", "RX+DA:ApproachRate=10;OverallDifficulty=10",
            "AP+DT", "AP+HR", "AP+HD", "AP+FL", "AP+HD+FL+DT", "AP+CL", "AP+TC", "AP+BL", "AP+NF", "AP+DA:CircleSize=6.5",
            // Touch Device
            "TD+HD", "TD+FL", "TD+HD+FL+DT", "TD+HR", "TD+DT", "TD+TC", "TD+CL", "TD+NF+EZ",
            // Magnetised and Deflate reach aim, reading and flashlight
            "MG+FL", "MG+HD", "MG+DT", "MG:AttractionStrength=0.2+HD+FL+HR", "MG+TD", "DF+FL", "DF:StartScale=9+FL+DT", "DF:StartScale=4+TD+FL", "DF+DT+HR", "GR+FL",
            // Blinds and Traceable
            "BL+DT", "BL+HR", "BL+EZ", "BL+NF", "BL+HD", "BL+TC", "BL+DT+HR+HD", "BL+CL", "BL+SO", "BL+TD", "BL+DA:ApproachRate=9",
            "TC+HR", "TC+DT", "TC+DT+HR", "TC+EZ", "TC+DA:ApproachRate=11;ExtendedLimits=true",
            // the map mods with rate and visibility. Mod order: lazer's difficulty cache sorts mods by acronym and the mod screen by type, so Hidden
            // always comes before Random and Target Practice, which is the order osu-core applies them in; Random after Hard Rock or a vertical Mirror
            // is the case that once differed by ~1e-7 (a flipped zero kept its sign).
            "MR+DT", "MR+HD+FL", "MR:Reflection=Both+DT+HD", "RD:Seed=11+DT", "RD:Seed=12+HD", "RD:Seed=5;AngleSharpness=9+EZ", "RD:Seed=6+DA:CircleSize=6", "RD:Seed=7+DT", "RD:Seed=5;AngleSharpness=9+HR", "RD:Seed=1+HR+DT", "MR:Reflection=Vertical+RD:Seed=8;AngleSharpness=4", "HR+TP:Seed=9", "HD+TP:Seed=22+FL", "TP:Seed=21+DT", "TP:Seed=23+NF",
            // the other mods change nothing, alone or among changing ones
            "SO+DT", "SO+HD+NF", "NF+HR", "NF+EZ+HT", "SD+HR+DT+HD", "PF+HD", "ST+HD+DT", "AL+HD", "SG+DT", "AC+HD", "SV2+HD+DT", "SV2+NF", "SV2+HR+FL", "AT+HD+DT", "CN+DT",
            "WG+HD", "SI+FL", "NS+HD+DT", "BR+HR", "FR+DT", "FR+HR+NF", "BU+HD", "SY+FL", "DP+DT", "BM+HD", "MU+HR", "AD+FL", "RP+HD", "AS+HR", "WU+HR", "WD+HR",
            // rate mods with the difficulty mods
            "DT+HR+HD+FL", "HT+EZ+FL", "NC+HD+HR", "DC+HD", "DT:SpeedChange=1.8+FL", "HT:SpeedChange=0.5+HD",
            "DA:ApproachRate=10+DT", "DA:ApproachRate=8+HT", "DA:CircleSize=6+HD+FL",
        };

        private sealed record Shape(string Name, double Ok, double Meh, double Miss, double TailMiss, int TickMiss, double Combo);

        private static readonly Shape[] SHAPES =
        {
            new("perfect", 0, 0, 0, 0, 0, 1),
            new("few_misses", 1 / 15.0, 0, 0, 0.1, 4, 0.6),
            new("messy", 1 / 8.0, 1 / 12.0, 1 / 10.0, 0.5, 9, 0.3),
        };

        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var ruleset = new OsuRuleset();
            var lines = new List<string>();
            var rejected = new List<string>();

            foreach (string name in CASES)
            {
                Mod[] mods = name == "NM" ? Array.Empty<Mod>() : name.Split('+').Select(t => LoadedMap.CreateModWithSettings(ruleset, t)).ToArray();

                if (!ModUtils.CheckCompatibleSet(mods, out var invalid))
                {
                    rejected.Add(name);
                    continue;
                }

                var attr = (OsuDifficultyAttributes)ruleset.CreateDifficultyCalculator(map.Working).Calculate(mods);
                double rate = ModUtils.CalculateRateWithMods(mods);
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

                var scores = new List<(Shape shape, double accuracy, int combo, int great, int ok, int meh, int miss, int tail, OsuPerformanceAttributes p)>();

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

                    scores.Add((shape, accuracy, combo, great, ok, meh, miss, tail, (OsuPerformanceAttributes)calculator.Calculate(score, attr)));
                }

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", name);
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
                    w.Double("clock_rate", rate);
                    w.Double("star_rating", attr.StarRating);
                    w.Int("max_combo", attr.MaxCombo);
                    w.Double("aim", attr.AimDifficulty);
                    w.Double("speed", attr.SpeedDifficulty);

                    if (attr.FlashlightDifficulty is double fl) w.Double("flashlight", fl);
                    else w.WriteNull("flashlight");

                    w.Double("reading", attr.ReadingDifficulty);
                    w.Double("slider_factor", attr.SliderFactor);
                    w.Double("speed_note_count", attr.SpeedNoteCount);
                    w.Double("aim_difficult_slider_count", attr.AimDifficultSliderCount);
                    w.Double("aim_difficult_strain_count", attr.AimDifficultStrainCount);
                    w.Double("speed_difficult_strain_count", attr.SpeedDifficultStrainCount);
                    w.Double("reading_difficult_note_count", attr.ReadingDifficultNoteCount);
                    w.Int("hit_circle_count", attr.HitCircleCount);
                    w.Int("slider_count", attr.SliderCount);
                    w.Int("spinner_count", attr.SpinnerCount);
                    writeAttributes(w, "perfect", perfect);
                    w.WriteStartArray("scores");

                    foreach (var s in scores)
                    {
                        w.WriteStartObject();
                        w.WriteString("shape", s.shape.Name);
                        w.Double("accuracy", s.accuracy);
                        w.Int("max_combo", s.combo);
                        w.Int("great", s.great);
                        w.Int("ok", s.ok);
                        w.Int("meh", s.meh);
                        w.Int("miss", s.miss);
                        w.Int("slider_tail_hit", s.tail);
                        w.Int("large_tick_miss", s.shape.TickMiss);
                        writeAttributes(w, "performance", s.p);
                        w.WriteEndObject();
                    }

                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            if (rejected.Count > 0)
                throw new InvalidOperationException($"pp-mods: lazer rejects these mod sets (take them out of the list): {string.Join(", ", rejected)}");

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
            };

            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"pp-mods: {lines.Count} cases -> {outPath}");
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
