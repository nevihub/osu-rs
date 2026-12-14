using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using osu.Game.Beatmaps.Legacy;
using osu.Game.Database;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Difficulty;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Scoring.Legacy;

namespace LazerOracle
{
    /// <summary>
    /// <c>legacy-score-convert &lt;maps folder&gt; -o out.json</c>: lazers stable-score conversion for fixed cases.
    /// Per case it builds the <c>ScoreInfo</c> a fresh stable import carries (the order and calls of
    /// <c>LegacyScoreDecoder.Parse</c>: mods from <c>OsuRuleset.ConvertFromLegacyMods</c> plus <c>ModClassic</c>,
    /// counts as Great/Ok/Meh/Miss statistics, <c>LegacyTotalScore</c> copied from <c>TotalScore</c>), then calls
    /// <see cref="LegacyScoreDecoder.PopulateMaximumStatistics"/> and
    /// <see cref="StandardisedScoreMigrationTools.UpdateFromLegacy"/> exactly as a real import does, and prints the
    /// converted totals. A case where lazer throws prints <c>"error": "&lt;exception type&gt;"</c> instead.
    /// Maps: the reference maps the Rust converter tests use (linear, repeat_sliders, snd_spin, spinner_heavy,
    /// long_hard, stacks), plus three synthetic maps (circles only, one spinner, one slider with repeats) written to a
    /// temp folder. Legacy totals are fixed by formula from the map's top-level object count (full combo:
    /// 300*n + 6*n*n; mid: half; bad: 15%); every case carries its full input so a Rust test can replay it.
    /// Golden: <c>reference/golden/stable-import/legacy-score-convert.json</c>.
    /// </summary>
    public static class LegacyScoreConvertCommand
    {
        private sealed record ModBits(string Name, LegacyMods Bits);

        private static readonly ModBits[] MOD_BITS =
        {
            new("None", LegacyMods.None),
            new("HD", LegacyMods.Hidden),
            new("HR", LegacyMods.HardRock),
            new("DT", LegacyMods.DoubleTime),
            new("HD+DT", LegacyMods.Hidden | LegacyMods.DoubleTime),
            new("EZ", LegacyMods.Easy),
            new("HT", LegacyMods.HalfTime),
            new("NF", LegacyMods.NoFail),
            new("SO", LegacyMods.SpunOut),
            new("FL", LegacyMods.Flashlight),
            new("ScoreV2", LegacyMods.ScoreV2),
            new("Relax", LegacyMods.Relax),
        };

        // The reference maps crates/osu-pp/src/legacy_score.rs (full_combo_on_reference_maps) uses.
        private static readonly string[] REFERENCE_MAPS =
        {
            "linear.osu",
            "repeat_sliders.osu",
            "snd_spin.osu",
            "spinner_heavy.osu",
            "long_hard.osu",
            "stacks.osu",
        };

        private sealed record PlayShape(string Name, long Total, int Great, int Ok, int Meh, int Miss, int MaxCombo);

        public static void Run(string mapsDir, string outPath)
        {
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-legacy-score-convert-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            var lines = new List<string>();

            try
            {
                var mapCases = new List<(string displayName, string path)>();
                foreach (string name in REFERENCE_MAPS)
                {
                    string path = Path.Combine(mapsDir, name);
                    if (!File.Exists(path))
                        throw new FileNotFoundException($"legacy-score-convert reference map not found: {path}");
                    mapCases.Add((name, path));
                }

                // Synthetic maps, byte-identical to the ones the Rust converter tests build (circles_map, spinner_map,
                // the single repeat slider in slider_ticks_and_repeats).
                var synthetics = new (string displayName, string fileName, string contents)[]
                {
                    ("synthetic-circles", "synthetic-circles.osu", circlesMap(20)),
                    ("synthetic-spinner", "synthetic-spinner.osu", spinnerMap()),
                    ("synthetic-slider", "synthetic-slider.osu", sliderMap()),
                };
                foreach (var s in synthetics)
                {
                    string path = Path.Combine(scratch, s.fileName);
                    File.WriteAllText(path, s.contents);
                    mapCases.Add((s.displayName, path));
                }

                foreach (var (displayName, path) in mapCases)
                {
                    LoadedMap map = LoadedMap.Load(path, null);
                    var ruleset = new OsuRuleset();
                    int objects = map.GetPlayable().HitObjects.Count;
                    var attributes = (OsuDifficultyAttributes)ruleset.CreateDifficultyCalculator(map.Working).Calculate(Array.Empty<Mod>());
                    int fullMaxCombo = attributes.MaxCombo;
                    long fcTotal = 300L * objects + 6L * objects * objects;

                    var plays = new[]
                    {
                        new PlayShape("fc", fcTotal, objects, 0, 0, 0, fullMaxCombo),
                        midPlay(objects, fullMaxCombo, fcTotal),
                        badPlay(objects, fullMaxCombo, fcTotal),
                    };

                    foreach (ModBits mb in MOD_BITS)
                    {
                        foreach (PlayShape play in plays)
                            lines.Add(convertCase(map, displayName, mb, play));
                    }

                    // Legacy score 0, counts all 0, max combo 0 (NoFail-free, no mods besides Classic).
                    lines.Add(convertCase(map, displayName, MOD_BITS[0], new PlayShape("zero", 0, 0, 0, 0, 0, 0)));
                }
            }
            finally
            {
                try { Directory.Delete(scratch, true); } catch { }
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
            };
            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"legacy-score-convert: {lines.Count} cases -> {outPath}");
        }

        private static PlayShape midPlay(int objects, int fullMaxCombo, long fcTotal)
        {
            int miss = objects / 10;
            int meh = objects / 10;
            int ok = objects / 5;
            int great = objects - miss - meh - ok;
            return new PlayShape("mid", fcTotal / 2, great, ok, meh, miss, fullMaxCombo / 2);
        }

        private static PlayShape badPlay(int objects, int fullMaxCombo, long fcTotal)
        {
            int miss = objects * 6 / 10;
            int meh = objects / 10;
            int ok = objects / 10;
            int great = objects - miss - meh - ok;
            return new PlayShape("bad", fcTotal * 15 / 100, great, ok, meh, miss, fullMaxCombo / 10);
        }

        private static string convertCase(LoadedMap map, string displayName, ModBits mb, PlayShape play)
        {
            var ruleset = map.Ruleset;
            // LegacyScoreDecoder.Parse (osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs:89-93): legacy mods converted,
            // then ModClassic appended for a stable (pre-FIRST_LAZER_VERSION) score.
            Mod[] mods = ruleset.ConvertFromLegacyMods(mb.Bits).Append(ruleset.CreateMod<ModClassic>()!).ToArray();

            var score = new ScoreInfo(map.Working.BeatmapInfo, ruleset.RulesetInfo)
            {
                IsLegacyScore = true,
                LegacyTotalScore = play.Total,
                TotalScore = play.Total,
                MaxCombo = play.MaxCombo,
                Mods = mods,
                Statistics = new Dictionary<HitResult, int>
                {
                    [HitResult.Great] = play.Great,
                    [HitResult.Ok] = play.Ok,
                    [HitResult.Meh] = play.Meh,
                    [HitResult.Miss] = play.Miss,
                },
            };

            string? error = null;
            try
            {
                // LegacyScoreDecoder.Parse:150-155 calls PopulateMaximumStatistics(score, workingBeatmap), copies
                // TotalScore into LegacyTotalScore for a legacy score (done above), then UpdateToLatestScoring,
                // which for a legacy score is UpdateFromLegacy.
                LegacyScoreDecoder.PopulateMaximumStatistics(score, map.Working);
                StandardisedScoreMigrationTools.UpdateFromLegacy(score, map.Working);
            }
            catch (Exception e)
            {
                error = e.GetType().Name;
            }

            return JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("map", displayName);
                w.WriteString("map_md5", map.Md5);
                w.WriteString("play", play.Name);
                w.WriteString("legacy_mod_name", mb.Name);
                w.Int("legacy_mods", (int)mb.Bits);
                w.WriteStartArray("mods");
                foreach (Mod m in mods)
                    w.WriteStringValue(m.Acronym);
                w.WriteEndArray();
                w.Int("n300", play.Great);
                w.Int("n100", play.Ok);
                w.Int("n50", play.Meh);
                w.Int("miss", play.Miss);
                w.Int("max_combo", play.MaxCombo);
                w.WriteNumber("legacy_total_score", play.Total);
                if (error != null)
                {
                    w.WriteString("error", error);
                }
                else
                {
                    w.Double("accuracy", score.Accuracy);
                    w.WriteNumber("total_score_without_mods", score.TotalScoreWithoutMods);
                    w.WriteNumber("total_score", score.TotalScore);
                }
                w.WriteEndObject();
            });
        }

        private static string circlesMap(int count)
        {
            var s = new System.Text.StringBuilder("osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n");
            for (int i = 0; i < count; i++)
                s.Append($"256,192,{1000 + i * 500},1,0,0:0:0:0:\n");
            return s.ToString();
        }

        private static string spinnerMap()
            => "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,5000,0:0:0:0:\n";

        private static string sliderMap()
            => "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,2,0,B|306:192|356:192|406:192,3,800,0:0:0:0:\n";
    }
}
