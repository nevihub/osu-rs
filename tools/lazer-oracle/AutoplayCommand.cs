using System;
using System.Collections.Generic;
using osu.Game.Replays;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Replays;
using osu.Game.Rulesets.Replays;

namespace LazerOracle
{
    /// <summary>
    /// <c>autoplay</c>: the frames of lazer's own auto player (OsuAutoGenerator) for the playable beatmap.
    /// Format: reference/golden/SCHEMA.md.
    /// </summary>
    public static class AutoplayCommand
    {
        public static void Run(string mapPath, string? modsArgument, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, modsArgument);
            OsuBeatmap beatmap = map.GetPlayable();

            Replay replay = new OsuAutoGenerator(beatmap, map.Mods).Generate();

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
            };

            var lines = new List<string>(replay.Frames.Count);

            for (int i = 0; i < replay.Frames.Count; i++)
            {
                ReplayFrame raw = replay.Frames[i];

                if (raw is not OsuReplayFrame frame)
                    throw new InvalidOperationException($"frame {i}: lazer type {raw.GetType()} where an OsuReplayFrame was expected");

                bool left = false, right = false;

                foreach (OsuAction action in frame.Actions)
                {
                    switch (action)
                    {
                        case OsuAction.LeftButton:
                            left = true;
                            break;

                        case OsuAction.RightButton:
                            right = true;
                            break;

                        default:
                            throw new InvalidOperationException($"frame {i}: action {action} has no field in SCHEMA.md");
                    }
                }

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Double("time", frame.Time);
                    w.Float("x", frame.Position.X);
                    w.Float("y", frame.Position.Y);
                    w.WriteBoolean("left", left);
                    w.WriteBoolean("right", right);
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "frames", lines);
            Console.WriteLine($"autoplay: {lines.Count} frames, mods [{string.Join("+", map.ModCodes)}] -> {outPath}");
        }
    }
}
