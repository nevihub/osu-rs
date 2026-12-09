using System;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;
using osu.Game.Localisation;
using osu.Game.Screens.Play.Leaderboards;
using osu.Game.Screens.Select;

namespace LazerOracle
{
    /// <summary>
    /// <c>song-select-probe</c>: pure answers of lazer's song select code that the tree dumps do
    /// not isolate: <c>Panel.PulsatingBox.getFlashInterval</c> for depth layers and time
    /// signatures, the <c>personal_best_height</c> constant of <c>BeatmapLeaderboardWedge</c>,
    /// <c>SongSelect.SELECTION_DEBOUNCE</c>, the leaderboard scope enum with its localised
    /// names (the order the scope dropdown lists them), and the song select strings the footer
    /// random button and the no-results placeholder show. <c>getFlashInterval</c> reads only
    /// <c>DepthLayer</c>, so it is invoked on an uninitialised <c>PulsatingBox</c> with that
    /// field set: no host, no wall time, byte-identical on every run.
    /// </summary>
    public static class SongSelectProbeCommand
    {
        public static void Run(string outPath)
        {
            var lines = new List<string>();

            var getFlashInterval = typeof(Panel.PulsatingBox).GetMethod("getFlashInterval", BindingFlags.Instance | BindingFlags.NonPublic)
                                   ?? throw new InvalidOperationException("Panel.PulsatingBox.getFlashInterval not found");
            var depthLayer = typeof(Panel.PulsatingBox).GetField("DepthLayer", BindingFlags.Instance | BindingFlags.Public)
                             ?? throw new InvalidOperationException("Panel.PulsatingBox.DepthLayer not found");

            foreach (int depth in new[] { 0, 1, 2, 3, 4 })
            {
                object box = RuntimeHelpers.GetUninitializedObject(typeof(Panel.PulsatingBox));
                depthLayer.SetValue(box, depth);
                foreach (int beatsPerBar in new[] { 1, 2, 3, 4, 5, 6, 7, 8, 9, 12 })
                {
                    long interval = (long)getFlashInterval.Invoke(box, new object[] { beatsPerBar })!;
                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("name", "pulse_flash_interval");
                        w.WriteNumber("depth_layer", depth);
                        w.WriteNumber("beats_per_bar", beatsPerBar);
                        w.WriteNumber("interval", interval);
                        w.WriteEndObject();
                    }));
                }
            }

            float personalBestHeight = (float)(typeof(BeatmapLeaderboardWedge)
                                               .GetField("personal_best_height", BindingFlags.Static | BindingFlags.NonPublic)!
                                               .GetRawConstantValue()!);
            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "personal_best_height");
                w.Float("value", personalBestHeight);
                w.WriteEndObject();
            }));

            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "selection_debounce_ms");
                w.WriteNumber("value", SongSelect.SELECTION_DEBOUNCE);
                w.WriteEndObject();
            }));

            foreach (BeatmapLeaderboardScope scope in Enum.GetValues<BeatmapLeaderboardScope>())
            {
                string text = scope switch
                {
                    BeatmapLeaderboardScope.Local => BeatmapLeaderboardWedgeStrings.Local.ToString(),
                    BeatmapLeaderboardScope.Global => BeatmapLeaderboardWedgeStrings.Global.ToString(),
                    BeatmapLeaderboardScope.Country => BeatmapLeaderboardWedgeStrings.Country.ToString(),
                    BeatmapLeaderboardScope.Friend => BeatmapLeaderboardWedgeStrings.Friend.ToString(),
                    BeatmapLeaderboardScope.Team => BeatmapLeaderboardWedgeStrings.Team.ToString(),
                    _ => throw new InvalidOperationException($"unknown scope {scope}"),
                };
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "leaderboard_scope");
                    w.WriteNumber("index", (int)scope);
                    w.WriteString("enum_name", scope.ToString());
                    w.WriteString("text", text);
                    w.WriteEndObject();
                }));
            }

            foreach (var (key, value) in new (string, string)[]
                     {
                         ("random", SongSelectStrings.Random.ToString()),
                         ("rewind", SongSelectStrings.Rewind.ToString()),
                         ("no_matching_beatmaps", SongSelectStrings.NoMatchingBeatmaps.ToString()),
                         ("no_matching_beatmaps_description", SongSelectStrings.NoMatchingBeatmapsDescription.ToString()),
                         ("personal_best", BeatmapLeaderboardWedgeStrings.PersonalBest.ToString()),
                         ("scope", BeatmapLeaderboardWedgeStrings.Scope.ToString()),
                     })
            {
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "string");
                    w.WriteString("key", key);
                    w.WriteString("text", value);
                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
            };

            JsonOut.WriteFile(outPath, header, "probes", lines);
            Console.WriteLine($"song-select-probe: {lines.Count} probes -> {outPath}");
        }
    }
}
