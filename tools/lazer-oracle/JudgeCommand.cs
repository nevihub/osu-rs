using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Platform;
using osu.Framework.Graphics;
using osu.Framework.Screens;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Replays;
using osu.Game.Rulesets.Judgements;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Replays;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Screens;
using osu.Game.Screens.Play;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>judge</c>: feeds replay frames through lazer's real gameplay (ReplayPlayer in a headless game host)
    /// and writes every judgement lazer produces.
    /// </summary>
    public static class JudgeCommand
    {
        public static void Run(string mapPath, string framesPath, string? modsArgument, string outPath)
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(framesPath));

            // Mods come from the frames file unless given on the command line.
            string? mods = modsArgument ?? string.Join("+", doc.RootElement.GetProperty("mods").EnumerateArray().Select(m => m.GetString()));
            LoadedMap map = LoadedMap.Load(mapPath, mods);

            var replay = new Replay();

            foreach (JsonElement f in doc.RootElement.GetProperty("frames").EnumerateArray())
            {
                var actions = new List<OsuAction>();
                if (f.GetProperty("left").GetBoolean()) actions.Add(OsuAction.LeftButton);
                if (f.GetProperty("right").GetBoolean()) actions.Add(OsuAction.RightButton);

                replay.Frames.Add(new OsuReplayFrame(f.GetProperty("time").GetDouble(),
                    new Vector2(f.GetProperty("x").GetSingle(), f.GetProperty("y").GetSingle()), actions.ToArray()));
            }

            // Run in a scratch folder: the headless host keeps its storage under ./headless relative to the working directory.
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-judge-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);

            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null)
                osu.Framework.Logging.Logger.NewEntry += e => { if (e.Level >= osu.Framework.Logging.LogLevel.Important) Console.Error.WriteLine($"[log] {e.Message} {e.Exception}"); };

            JudgeGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new JudgeGame(map, replay);

                using (var host = new HeadlessGameHost("lazer-oracle-judge", new HostOptions(), realtime: false))
                    host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("judge failed: " + game.Failure);

            if (!game.Completed)
                throw new InvalidOperationException("judge: the replay never reached the end of gameplay");

            write(absOut, map, game);
        }

        private static void write(string outPath, LoadedMap map, JudgeGame game)
        {
            OsuBeatmap playable = (OsuBeatmap)game.PlayableBeatmap!;

            // Resolve a judged object to (top-level index, nested kind) by reference.
            var lookup = new Dictionary<HitObject, (int index, string? nested)>();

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

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
                ("final", JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Int("combo", game.FinalCombo);
                    w.Int("max_combo", game.FinalMaxCombo);
                    w.Double("accuracy", game.FinalAccuracy);
                    w.WriteNumber("total_score", game.FinalTotalScore);
                    w.WriteEndObject();
                })),
            };

            var lines = new List<string>();

            foreach (JudgementResult r in game.Results)
            {
                var (index, nested) = lookup.TryGetValue(r.HitObject, out var v)
                    ? v
                    : throw new InvalidOperationException($"judgement for unknown object {r.HitObject.GetType()} at {r.HitObject.StartTime}");

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Int("index", index);

                    if (nested == null) w.WriteNull("nested"); else w.WriteString("nested", nested);

                    w.Double("time", r.HitObject.StartTime);
                    w.Double("time_offset", r.TimeOffset);
                    w.WriteString("result", r.Type.ToString());
                    w.WriteString("max_result", r.Judgement.MaxResult.ToString());
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "judgements", lines);
            Console.WriteLine($"judge: {lines.Count} judgements, max combo {game.FinalMaxCombo}, accuracy {game.FinalAccuracy} -> {outPath}");
        }

        private partial class JudgeGame : OsuGameBase
        {
            private readonly LoadedMap map;
            private readonly Replay replay;
            private osu.Game.Tests.Visual.TestReplayPlayer? player;
            private OsuScreenStack? stack;
            private double wallStart;
            private long lastLog;

            public readonly List<JudgementResult> Results = new List<JudgementResult>();
            public IBeatmap? PlayableBeatmap;
            public bool Completed;
            public string? Failure;
            public int FinalCombo, FinalMaxCombo;
            public double FinalAccuracy;
            public long FinalTotalScore;

            public JudgeGame(LoadedMap map, Replay replay)
            {
                this.map = map;
                this.replay = replay;
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();

                // The track must follow the host's (fast, fixed-step) clock, or gameplay would run in real time.
                var store = new osu.Game.Tests.Visual.OsuTestScene.ClockBackedTestWorkingBeatmap.TrackVirtualStore(Clock);
                Audio.AddItem(store);
                map.Working.TrackFactory = length => store.GetVirtual(length);
                map.Working.LoadTrack();
                Beatmap.Value = map.Working;
                Ruleset.Value = map.Ruleset.RulesetInfo;
                SelectedMods.Value = map.Mods;

                var score = new Score
                {
                    Replay = replay,
                    ScoreInfo = new ScoreInfo(map.Working.BeatmapInfo, map.Ruleset.RulesetInfo) { Mods = map.Mods },
                };

                Add(stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both });

                player = new osu.Game.Tests.Visual.TestReplayPlayer(score, allowPause: false, showResults: false);
                player.OnLoadComplete += _ =>
                {
                    PlayableBeatmap = player.GameplayState.Beatmap;
                    player.GameplayState.ScoreProcessor.NewJudgement += r => Results.Add(r);
                };

                stack.Push(player);
                wallStart = Environment.TickCount64;
            }

            protected override void Update()
            {
                base.Update();

                if (player == null || Completed || Failure != null)
                    return;

                if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null && Environment.TickCount64 - lastLog > 2000)
                {
                    lastLog = Environment.TickCount64;
                    Console.Error.WriteLine($"[judge] load={player.LoadState} current={player.IsCurrentScreen()} results={Results.Count}" +
                        (player.LoadState >= osu.Framework.Graphics.LoadState.Ready ? $" clock={player.GameplayClockContainer.CurrentTime:F0} running={player.GameplayClockContainer.IsRunning} completed={player.GameplayState.HasCompleted}" : ""));
                }

                if (Environment.TickCount64 - wallStart > (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null ? 25 : 300) * 1000)
                {
                    Failure = "timed out after 5 minutes of wall time";
                    Host.Exit();
                    return;
                }

                if (player.LoadState < osu.Framework.Graphics.LoadState.Ready || !player.IsCurrentScreen())
                    return;

                if (player.GameplayState.HasFailed)
                {
                    Failure = "the player failed the replay (health reached zero); judgements are incomplete";
                    Host.Exit();
                    return;
                }

                if (player.GameplayState.HasCompleted)
                {
                    var sp = player.GameplayState.ScoreProcessor;
                    FinalCombo = sp.Combo.Value;
                    FinalMaxCombo = sp.HighestCombo.Value;
                    FinalAccuracy = sp.Accuracy.Value;
                    FinalTotalScore = sp.TotalScore.Value;
                    Completed = true;
                    Host.Exit();
                }
            }
        }
    }
}
