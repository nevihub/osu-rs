using System;
using System.Collections.Generic;
using System.Linq;
using osu.Game.Online.API;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Difficulty;
using osu.Game.Rulesets.Osu.Mods;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>stars &lt;map.osu&gt; -o out.json</c>: the star rating and skill ratings that lazer's <c>OsuDifficultyCalculator</c> gives one map for a fixed list of
    /// mod sets (the ones the practice client can make: rate changes, HR, EZ, HD, FL, TC and difficulty adjust overrides, alone and combined).
    /// One line per case: name, the mods with their settings, the clock rate, the star rating and the attributes. Nothing is recomputed here.
    /// Format: reference/golden/SCHEMA.md ("stars").
    /// </summary>
    public static class StarsCommand
    {
        private sealed record Case(string Name, Func<Mod[]> Mods);

        private static OsuModDoubleTime dt(double rate = 1.5) => new OsuModDoubleTime { SpeedChange = { Value = rate } };
        private static OsuModHalfTime ht(double rate = 0.75) => new OsuModHalfTime { SpeedChange = { Value = rate } };

        private static OsuModDifficultyAdjust da(float? cs = null, float? ar = null, float? od = null, float? hp = null)
        {
            var m = new OsuModDifficultyAdjust();
            m.CircleSize.Value = cs;
            m.ApproachRate.Value = ar;
            m.OverallDifficulty.Value = od;
            m.DrainRate.Value = hp;
            return m;
        }

        private static readonly Case[] CASES =
        {
            new("NM", () => Array.Empty<Mod>()),
            new("EZ", () => new Mod[] { new OsuModEasy() }),
            new("HR", () => new Mod[] { new OsuModHardRock() }),
            new("HD", () => new Mod[] { new OsuModHidden() }),
            new("HD-approach-only", () => new Mod[] { new OsuModHidden { OnlyFadeApproachCircles = { Value = true } } }),
            new("FL", () => new Mod[] { new OsuModFlashlight() }),
            new("TC", () => new Mod[] { new OsuModTraceable() }),
            new("DT", () => new Mod[] { dt() }),
            new("NC", () => new Mod[] { new OsuModNightcore() }),
            new("HT", () => new Mod[] { ht() }),
            new("DC", () => new Mod[] { new OsuModDaycore() }),
            new("DT-1.25", () => new Mod[] { dt(1.25) }),
            new("DT-1.8", () => new Mod[] { dt(1.8) }),
            new("HT-0.5", () => new Mod[] { ht(0.5) }),
            new("DT+HR", () => new Mod[] { dt(), new OsuModHardRock() }),
            new("DT+EZ", () => new Mod[] { dt(), new OsuModEasy() }),
            new("HT+EZ", () => new Mod[] { ht(), new OsuModEasy() }),
            new("HT+HR", () => new Mod[] { ht(), new OsuModHardRock() }),
            new("HD+HR", () => new Mod[] { new OsuModHidden(), new OsuModHardRock() }),
            new("HD+DT", () => new Mod[] { new OsuModHidden(), dt() }),
            new("HD+FL", () => new Mod[] { new OsuModHidden(), new OsuModFlashlight() }),
            new("HD+HR+DT+FL", () => new Mod[] { new OsuModHidden(), new OsuModHardRock(), dt(), new OsuModFlashlight() }),
            new("TC+HR", () => new Mod[] { new OsuModTraceable(), new OsuModHardRock() }),
            new("TC+DT", () => new Mod[] { new OsuModTraceable(), dt() }),
            new("FL+DT", () => new Mod[] { new OsuModFlashlight(), dt() }),
            new("FL+HR", () => new Mod[] { new OsuModFlashlight(), new OsuModHardRock() }),
            new("DA-AR9", () => new Mod[] { da(ar: 9f) }),
            new("DA-AR10", () => new Mod[] { da(ar: 10f) }),
            new("DA-AR3", () => new Mod[] { da(ar: 3f) }),
            new("DA-CS6", () => new Mod[] { da(cs: 6f) }),
            new("DA-CS2", () => new Mod[] { da(cs: 2f) }),
            new("DA-OD10", () => new Mod[] { da(od: 10f) }),
            new("DA-OD3", () => new Mod[] { da(od: 3f) }),
            new("DA-HP2", () => new Mod[] { da(hp: 2f) }),
            new("DA-all", () => new Mod[] { da(cs: 4.5f, ar: 9.3f, od: 8.2f, hp: 6f) }),
            new("DA-AR9+DT", () => new Mod[] { da(ar: 9f), dt() }),
            new("DA-CS6+DT", () => new Mod[] { da(cs: 6f), dt() }),
            new("DA-OD10+DT", () => new Mod[] { da(od: 10f), dt() }),
            new("DA-AR8+HT", () => new Mod[] { da(ar: 8f), ht() }),
            new("DA-OD6+HT", () => new Mod[] { da(od: 6f), ht() }),
            new("DA-all+DT-1.3+HD+FL", () => new Mod[] { da(cs: 4.5f, ar: 9.3f, od: 8.2f, hp: 6f), dt(1.3), new OsuModHidden(), new OsuModFlashlight() }),
            new("DA-AR10+TC", () => new Mod[] { da(ar: 10f), new OsuModTraceable() }),
        };

        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var ruleset = new OsuRuleset();
            var lines = new List<string>();

            foreach (var c in CASES)
            {
                Mod[] mods = c.Mods();

                if (!ModUtils.CheckCompatibleSet(mods, out var invalid))
                    throw new InvalidOperationException($"stars case {c.Name}: lazer rejects the mod set: {string.Join("+", invalid.Select(m => m.Acronym))}");

                var calc = ruleset.CreateDifficultyCalculator(map.Working);
                var attr = (OsuDifficultyAttributes)calc.Calculate(mods);
                double rate = ModUtils.CalculateRateWithMods(mods);

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", c.Name);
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
                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
            };

            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"stars: {lines.Count} cases -> {outPath}");
        }
    }
}
