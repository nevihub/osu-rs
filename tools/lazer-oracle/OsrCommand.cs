using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Game.Beatmaps;
using osu.Game.Replays;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Replays;
using osu.Game.Rulesets.Replays;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Scoring.Legacy;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>osr-encode</c>: lazer's own <see cref="LegacyScoreEncoder"/> writes a replay file from a frames file, so the Rust decoder reads
    /// what lazer writes. <see cref="Decode"/> is lazer's own <see cref="LegacyScoreDecoder"/> on such a file (the judge command uses it
    /// for <c>.osr</c> input), and <see cref="HitEventsJson"/> is the list of <c>HitEvent</c>s the real play produced.
    /// </summary>
    public static class OsrCommand
    {
        /// <summary>The date of every replay file the oracle writes (the file must not depend on the wall clock).</summary>
        public static readonly DateTimeOffset FIXED_DATE = new DateTimeOffset(2026, 12, 4, 6, 0, 0, TimeSpan.Zero);

        public static void Encode(string mapPath, string framesPath, string? mods, string outPath)
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(framesPath));
            mods ??= string.Join("+", doc.RootElement.GetProperty("mods").EnumerateArray().Select(m => m.GetString()));
            LoadedMap map = LoadedMap.Load(mapPath, mods);

            var replay = new Replay();
            bool legacyRelax = map.Mods.Any(m => m is osu.Game.Rulesets.Osu.Mods.OsuModRelax);

            foreach (JsonElement f in doc.RootElement.GetProperty("frames").EnumerateArray())
            {
                var actions = new List<OsuAction>();
                if (!legacyRelax && f.GetProperty("left").GetBoolean()) actions.Add(OsuAction.LeftButton);
                if (!legacyRelax && f.GetProperty("right").GetBoolean()) actions.Add(OsuAction.RightButton);
                replay.Frames.Add(new OsuReplayFrame(f.GetProperty("time").GetDouble(), new Vector2(f.GetProperty("x").GetSingle(), f.GetProperty("y").GetSingle()), actions.ToArray()));
            }

            var info = new ScoreInfo(map.Working.BeatmapInfo, map.Ruleset.RulesetInfo)
            {
                Mods = map.Mods,
                Date = FIXED_DATE,
                User = new osu.Game.Online.API.Requests.Responses.APIUser { Username = "oracle", Id = 2 },
                TotalScore = 1000000,
                MaxCombo = 100,
            };
            info.BeatmapInfo!.MD5Hash = map.Md5;
            var score = new Score { Replay = replay, ScoreInfo = info };

            using var ms = new MemoryStream();
            new LegacyScoreEncoder(score, map.GetPlayable()).Encode(ms, leaveOpen: true);
            string abs = Path.GetFullPath(outPath);
            File.WriteAllBytes(abs, ms.ToArray());
            Console.WriteLine($"osr-encode: {replay.Frames.Count} frames, {ms.Length} bytes -> {outPath}");
        }

        /// <summary>lazer's decoder with the one map of the oracle.</summary>
        private sealed class OracleDecoder : LegacyScoreDecoder
        {
            private readonly LoadedMap map;
            public OracleDecoder(LoadedMap map) => this.map = map;
            protected override Ruleset GetRuleset(int rulesetId) => map.Ruleset;
            protected override WorkingBeatmap GetBeatmap(string md5Hash) => map.Working;
        }

        /// <summary>The replay in <paramref name="osrPath"/> as lazer decodes it, and the mod codes it carries.</summary>
        public static (Score score, string mods) Decode(string mapPath, string osrPath)
        {
            // the map first with no mods: the decoder asks for the playable beatmap with the replay's own mods
            LoadedMap plain = LoadedMap.Load(mapPath, null);
            using var stream = File.OpenRead(osrPath);
            Score score = new OracleDecoder(plain).Parse(stream);
            string mods = string.Join("+", score.ScoreInfo.Mods.Select(m => m.Acronym));
            return (score, mods);
        }

        /// <summary>The frames of a decoded replay as a frames file (the shape <c>perturb</c> writes), for the Rust side to read.</summary>
        public static void DecodeToFrames(string mapPath, string osrPath, string outPath)
        {
            var (score, mods) = Decode(mapPath, osrPath);
            var lines = score.Replay.Frames.OfType<OsuReplayFrame>().Select(f => JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.Double("time", f.Time);
                w.Double("x", f.Position.X);
                w.Double("y", f.Position.Y);
                w.WriteBoolean("left", f.Actions.Contains(OsuAction.LeftButton));
                w.WriteBoolean("right", f.Actions.Contains(OsuAction.RightButton));
                w.WriteEndObject();
            })).ToList();
            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("mods", JsonOut.StrArray(mods.Length == 0 ? Array.Empty<string>() : mods.Split('+'))),
                ("username", JsonOut.Str(score.ScoreInfo.User.Username)),
            };
            JsonOut.WriteFile(outPath, header, "frames", lines);
            Console.WriteLine($"osr-decode: {lines.Count} frames, mods {mods} -> {outPath}");
        }

        /// <summary>
        /// One entry per <c>HitEvent</c> of the real play: the judged object, the offset, the rate, the result, the object before it and the
        /// cursor position of a click. Object positions are <c>StackedEndPosition</c>s, the ones the accuracy heatmap reads.
        /// </summary>
        public static List<string> HitEventsJson(IBeatmap playable, IReadOnlyList<HitEvent> events)
        {
            var lookup = new Dictionary<osu.Game.Rulesets.Objects.HitObject, (int index, string? nested)>();

            for (int i = 0; i < playable.HitObjects.Count; i++)
            {
                var o = playable.HitObjects[i];
                lookup[o] = (i, null);

                if (o is osu.Game.Rulesets.Osu.Objects.Slider s)
                {
                    foreach (var n in s.NestedHitObjects)
                    {
                        lookup[n] = (i, n switch
                        {
                            osu.Game.Rulesets.Osu.Objects.SliderHeadCircle => "head",
                            osu.Game.Rulesets.Osu.Objects.SliderTick => "tick",
                            osu.Game.Rulesets.Osu.Objects.SliderRepeat => "repeat",
                            osu.Game.Rulesets.Osu.Objects.SliderTailCircle => "tail",
                            _ => throw new InvalidOperationException($"nested type {n.GetType()} unknown"),
                        });
                    }
                }
                else if (o is osu.Game.Rulesets.Osu.Objects.Spinner sp)
                {
                    foreach (var n in sp.NestedHitObjects)
                        lookup[n] = (i, "spinner_tick");
                }
            }

            static Vector2 end(osu.Game.Rulesets.Objects.HitObject o) => ((osu.Game.Rulesets.Osu.Objects.OsuHitObject)o).StackedEndPosition;

            var lines = new List<string>();

            foreach (var e in events)
            {
                var (index, nested) = lookup[e.HitObject];
                bool timed = e.HitObject is osu.Game.Rulesets.Osu.Objects.HitCircle && e.HitObject is not osu.Game.Rulesets.Osu.Objects.SliderTailCircle;

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Int("index", index);
                    if (nested == null) w.WriteNull("nested"); else w.WriteString("nested", nested);
                    w.Double("time_offset", e.TimeOffset);
                    if (e.GameplayRate is double r) w.Double("gameplay_rate", r); else w.WriteNull("gameplay_rate");
                    w.WriteString("result", e.Result.ToString());
                    w.WriteBoolean("timed", timed);
                    w.WritePropertyName("object_end");
                    w.WriteStartArray(); w.WriteNumberValue(end(e.HitObject).X); w.WriteNumberValue(end(e.HitObject).Y); w.WriteEndArray();
                    w.WritePropertyName("last_object_end");
                    if (e.LastHitObject == null) w.WriteNullValue();
                    else { w.WriteStartArray(); w.WriteNumberValue(end(e.LastHitObject).X); w.WriteNumberValue(end(e.LastHitObject).Y); w.WriteEndArray(); }
                    w.WritePropertyName("position");
                    if (e.Position == null) w.WriteNullValue();
                    else { w.WriteStartArray(); w.WriteNumberValue(e.Position.Value.X); w.WriteNumberValue(e.Position.Value.Y); w.WriteEndArray(); }
                    w.WriteEndObject();
                }));
            }

            return lines;
        }
    }
}
