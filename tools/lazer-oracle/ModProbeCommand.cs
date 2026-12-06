using System;
using System.Collections.Generic;
using System.Linq;
using osu.Game.Beatmaps;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.UI;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>mod-probe</c>: numbers the Random, Mirror and Target Practice ports need to match: the first values of <c>System.Random(seed)</c>
    /// and <c>OsuPlayfield.BASE_SIZE.LengthFast</c> (osuTK's fast square root).
    /// </summary>
    public static class ModProbeCommand
    {
        public static void RunProbe(string outPath)
        {
            var lines = new List<string>();

            foreach (int seed in new[] { 0, 1, 12345, 2147483647, -7, 987654321 })
            {
                int s = seed;
                lines.Add(JsonOut.Compact(w =>
                {
                    var rng = new Random(s);
                    w.WriteStartObject();
                    w.Int("seed", s);
                    w.WritePropertyName("doubles");
                    w.WriteStartArray();
                    for (int i = 0; i < 24; i++)
                        w.WriteNumberValue(rng.NextDouble());
                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("playfield_diagonal_fast", System.Text.Json.JsonSerializer.Serialize((double)OsuPlayfield.BASE_SIZE.LengthFast)),
                ("playfield_diagonal", System.Text.Json.JsonSerializer.Serialize((double)OsuPlayfield.BASE_SIZE.Length)),
            };

            JsonOut.WriteFile(outPath, header, "random", lines);
            Console.WriteLine($"mod-probe: {lines.Count} seeds -> {outPath}");
        }
    }
}
