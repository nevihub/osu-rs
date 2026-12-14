using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using osu.Framework.Extensions;
using osu.Game.Beatmaps;
using osu.Game.Beatmaps.Formats;
using osu.Game.IO;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Osu;
using osu.Game.Screens.Select;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>converted-filter &lt;maps folder&gt; -o out.json</c>: lazer's song-select matching
    /// (<see cref="BeatmapCarouselFilterMatching.CheckCriteriaMatch"/>) over every <c>.osu</c> file in the folder
    /// (decoded with lazer's own <see cref="Decoder"/>, so each entry's ruleset is the one lazer reads from the file),
    /// plus one synthetic entry per non-osu! ruleset. For every selected ruleset (osu!, taiko, catch, mania) and both
    /// values of <c>AllowConvertedBeatmaps</c> (the "Show converted beatmaps" setting), the visible entry ids are written,
    /// in entry order. The criteria carry no search text and no ranges, so matching reduces to
    /// <c>BeatmapInfoExtensions.AllowGameplayWithRuleset</c>. No entry is hidden.
    /// </summary>
    public static class ConvertedBeatmapsCommand
    {
        private sealed record Entry(string Id, string Kind, BeatmapInfo Info);

        public static void Run(string mapsDir, string outPath)
        {
            var entries = new List<Entry>();

            var files = Directory.GetFiles(mapsDir, "*.osu")
                                 .OrderBy(p => Path.GetFileName(p), StringComparer.Ordinal)
                                 .ToList();
            foreach (string path in files)
            {
                string md5;
                Beatmap beatmap;
                using (FileStream stream = File.OpenRead(path))
                {
                    md5 = stream.ComputeMD5Hash();
                    stream.Seek(0, SeekOrigin.Begin);
                    using (var reader = new LineBufferedReader(stream))
                        beatmap = Decoder.GetDecoder<Beatmap>(reader).Decode(reader);
                }

                beatmap.BeatmapInfo.MD5Hash = md5;
                entries.Add(new Entry(Path.GetFileName(path), "file", beatmap.BeatmapInfo));
            }

            // One synthetic entry per other ruleset: only its ruleset identity feeds the match.
            foreach ((string shortName, string name, int onlineId) in new[] { ("taiko", "Taiko", 1), ("catch", "Catch", 2), ("mania", "Mania", 3) })
            {
                var info = new BeatmapInfo
                {
                    Ruleset = new RulesetInfo(shortName, name, string.Empty, onlineId),
                    DifficultyName = "synthetic:" + shortName,
                    MD5Hash = string.Empty,
                    Metadata = new BeatmapMetadata { Title = "synthetic:" + shortName },
                    Difficulty = new BeatmapDifficulty(),
                };
                entries.Add(new Entry("synthetic:" + shortName, "synthetic", info));
            }

            var selected = new[]
            {
                new OsuRuleset().RulesetInfo,
                new RulesetInfo("taiko", "Taiko", string.Empty, 1),
                new RulesetInfo("catch", "Catch", string.Empty, 2),
                new RulesetInfo("mania", "Mania", string.Empty, 3),
            };

            var lines = new List<string>();
            foreach (var ruleset in selected)
            foreach (bool allow in new[] { false, true })
            {
                var criteria = new FilterCriteria { Ruleset = ruleset, AllowConvertedBeatmaps = allow };
                var visible = entries.Where(e => BeatmapCarouselFilterMatching.CheckCriteriaMatch(e.Info, criteria)).Select(e => e.Id).ToList();

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("selected_ruleset", ruleset.ShortName);
                    w.WriteNumber("selected_online_id", ruleset.OnlineID);
                    w.WriteBoolean("allow_converted_beatmaps", allow);
                    w.WriteStartArray("visible");
                    foreach (string id in visible)
                        w.WriteStringValue(id);
                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            string entriesJson = JsonOut.Compact(w =>
            {
                w.WriteStartArray();
                foreach (var e in entries)
                {
                    w.WriteStartObject();
                    w.WriteString("id", e.Id);
                    w.WriteString("kind", e.Kind);
                    w.WriteString("ruleset", e.Info.Ruleset.ShortName);
                    w.WriteNumber("online_id", e.Info.Ruleset.OnlineID);
                    w.WriteString("difficulty_name", e.Info.DifficultyName ?? string.Empty);
                    w.WriteString("md5", e.Info.MD5Hash ?? string.Empty);
                    w.WriteEndObject();
                }
                w.WriteEndArray();
            });

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("source", JsonOut.Str("real BeatmapCarouselFilterMatching.CheckCriteriaMatch (BeatmapCarouselFilterMatching.cs:54) over BeatmapInfos decoded by lazer's Decoder from the maps folder (ruleset as decoded) plus synthetic taiko/catch/mania entries; criteria carry only Ruleset and AllowConvertedBeatmaps")),
                ("entries", entriesJson),
            };

            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"converted-filter: {entries.Count} entries, {lines.Count} cases -> {outPath}");
        }
    }
}
