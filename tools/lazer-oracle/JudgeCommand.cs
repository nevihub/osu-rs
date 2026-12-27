using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Platform;
using osu.Framework.Allocation;
using osu.Framework.Graphics;
using osu.Framework.Screens;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Replays;
using osu.Game.Rulesets.Judgements;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Replays;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Scoring.Legacy;
using osu.Game.Screens;
using osu.Game.Screens.Play;
using osu.Game.Utils;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>judge</c>: feeds replay frames through lazer's real gameplay (ReplayPlayer in a headless game host)
    /// and writes every judgement lazer produces.
    /// </summary>
    public static partial class JudgeCommand
    {
        /// <summary>One update frame of the judge run, in ms of game time (62.5 fps; a power of two keeps every sum exact, so the pass times do not depend on rounding). ORACLE_STEP_MS overrides it for experiments.</summary>
        public const double DEFAULT_STEP_MS = 16.0;

        internal static Func<bool> WatchReplayCatchUp(osu.Game.Rulesets.UI.DrawableRuleset ruleset)
        {
            const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;

            object? frameStability = null;
            for (Type? t = ruleset.GetType(); t != null && frameStability == null; t = t.BaseType)
                frameStability = t.GetField("frameStabilityContainer", any)?.GetValue(ruleset);

            var frameStabilityState = typeof(osu.Game.Rulesets.UI.FrameStabilityContainer).GetField("state", any);

            if (frameStability == null || frameStabilityState == null)
                throw new InvalidOperationException("FrameStabilityContainer not found: cannot check for catch-up cut-offs");
            object waiting = Enum.Parse(frameStabilityState.FieldType, "RequiresCatchUp");
            return () => waiting.Equals(frameStabilityState.GetValue(frameStability));
        }

        /// <summary>Runs the cut-off catch-up of `ruleset`'s FrameStabilityContainer to its end: each UpdateSubTree goes on from the step
        /// its own loop stopped at. True once `pending` is false.</summary>
        internal static Func<bool> FinishReplayCatchUp(osu.Game.Rulesets.UI.DrawableRuleset ruleset, Func<bool> pending)
        {
            const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;

            osu.Game.Rulesets.UI.FrameStabilityContainer? frameStability = null;
            for (Type? t = ruleset.GetType(); t != null && frameStability == null; t = t.BaseType)
                frameStability = t.GetField("frameStabilityContainer", any)?.GetValue(ruleset) as osu.Game.Rulesets.UI.FrameStabilityContainer;
            if (frameStability == null)
                throw new InvalidOperationException("FrameStabilityContainer not found: cannot finish a cut-off catch-up");
            return () =>
            {
                for (int i = 0; i < 1000 && pending(); i++)
                    frameStability.UpdateSubTree();
                return !pending();
            };
        }

        public static void Run(string mapPath, string framesPath, string? modsArgument, string outPath, bool collectPp = false, bool traceInput = false)
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(framesPath));

            // Mods come from the frames file unless given on the command line.
            string? mods = modsArgument ?? string.Join("+", doc.RootElement.GetProperty("mods").EnumerateArray().Select(m => m.GetString()));
            LoadedMap map = LoadedMap.Load(mapPath, mods);

            Replay makeReplay()
            {
                var replay = new Replay();

                foreach (JsonElement f in doc.RootElement.GetProperty("frames").EnumerateArray())
                {
                    var actions = new List<OsuAction>();
                    // Relax: the replay is a legacy score, whose frames carry no key presses with Relax on (the mod presses by itself)
                    bool legacyRelax = map.Mods.Any(m => m is osu.Game.Rulesets.Osu.Mods.OsuModRelax);
                    if (!legacyRelax && f.GetProperty("left").GetBoolean()) actions.Add(OsuAction.LeftButton);
                    if (!legacyRelax && f.GetProperty("right").GetBoolean()) actions.Add(OsuAction.RightButton);

                    replay.Frames.Add(new OsuReplayFrame(f.GetProperty("time").GetDouble(),
                        new Vector2(f.GetProperty("x").GetSingle(), f.GetProperty("y").GetSingle()), actions.ToArray()));
                }

                return replay;
            }

            // Run in a scratch folder: the headless host keeps its storage under ./headless relative to the working directory.
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-judge-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);

            // A run that cannot finish must leave no file behind, not even an old one.
            if (File.Exists(absOut)) File.Delete(absOut);

            // frames files from `perturb` carry a profile; an autoplay file has none
            string absMap = Path.GetFullPath(mapPath, oldCwd);
            string profile = doc.RootElement.TryGetProperty("profile", out JsonElement pe) ? pe.GetString()! : "auto";

            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null)
                osu.Framework.Logging.Logger.NewEntry += e => { if (e.Level >= osu.Framework.Logging.LogLevel.Important) Console.Error.WriteLine($"[log] {e.Message} {e.Exception}"); };

            JudgeGame game;

            // Lazer cuts its catch-up loop off after 10 ms of real time (see CheckCatchUp). Fewer stalls: no preemption, few GC pauses.
            try
            {
                System.Diagnostics.Process.GetCurrentProcess().PriorityClass = System.Diagnostics.ProcessPriorityClass.High;
                System.Runtime.GCSettings.LatencyMode = System.Runtime.GCLatencyMode.SustainedLowLatency;
            }
            catch (Exception) { }

            double stepMs = double.TryParse(Environment.GetEnvironmentVariable("ORACLE_STEP_MS"), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out double envStep)
                ? envStep
                : DEFAULT_STEP_MS;

            JudgeGame play(LoadedMap m)
            {
                var g = new JudgeGame(m, makeReplay()) { RunTag = m == map ? "final" : "warm-up", CollectPp = collectPp, TraceInput = traceInput };

                using (var host = new SteppedHost("lazer-oracle-judge-" + Guid.NewGuid().ToString("N"), stepMs))
                {
                    host.OnStep = _ => g.StepTracks();
                    host.AfterFrame = g.CheckCatchUp;
                    g.Host_ = host;
                    g.StepMs = stepMs;
                    host.Run(g);
                }

                return g;
            }

            try
            {
                Environment.CurrentDirectory = scratch;

                game = play(map);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("judge failed: " + game.Failure);

            if (game.traceLines != null) File.WriteAllLines(Environment.GetEnvironmentVariable("ORACLE_TRACE")!, game.traceLines);

            if (game.CatchUpCutOffs > 0)
                throw new InvalidOperationException($"judge: {game.CatchUpCutOffs} frame-stability catch-up loops were cut off by lazer's 10 ms real-time limit (PC too busy); the pass times of this run are not reproducible");

            if (!game.Completed)
                throw new InvalidOperationException("judge: the replay never reached the end of gameplay");

            // Guard against a capture fault seen twice (2026-12-11): a judge run with a speed mod
            // (e.g. --mods "DT:SpeedChange=1.25") came out with the play running at rate 1 because
            // the track adjustments never bound. Early in the play the recorded passes must advance
            // by step_ms * rate per host step. Check the last gameplay time of each actual host
            // update. FrameStabilityContainer may split a 24 ms step into unequal passes of
            // 16.667 and 7.333 ms, or into even more passes at replay inputs.
            {
                double rate = ModUtils.CalculateRateWithMods(map.Mods);
                var times = game.HostFrameTimes;
                if (game.Passes?.Times.Count > 110)
                {
                    if (times.Count < 12)
                        throw new InvalidOperationException("judge: too few running host frames to verify play rate");
                    var diffs = new List<double>();
                    for (int i = 10; i < times.Count - 1; i++)
                        diffs.Add(times[i + 1] - times[i]);
                    diffs.Sort();
                    double median = diffs.Count % 2 == 0
                        ? (diffs[diffs.Count / 2 - 1] + diffs[diffs.Count / 2]) / 2
                        : diffs[diffs.Count / 2];
                    double expected = game.StepMs * rate;
                    if (!double.IsFinite(median) || Math.Abs(median - expected) > 0.02 * expected)
                        throw new InvalidOperationException(
                            $"judge: early gameplay advances by a median {median:F3} ms per host step, " +
                            $"but step_ms x rate is {expected:F3} (step {game.StepMs} x rate {rate}); the track adjustments did not bind, refusing to write the capture");
                }
            }

            if (collectPp)
                writePpReplay(absOut, map, game, profile);
            else
                write(absOut, map, game, profile);

            // ORACLE_HIT_EVENTS=<file>: the HitEvents of the play, as lazer's ScoreProcessor made them (see OsrCommand.HitEventsJson)
            string? hitEventsPath = Environment.GetEnvironmentVariable("ORACLE_HIT_EVENTS");
            if (hitEventsPath != null)
            {
                var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)), ("map_md5", JsonOut.Str(map.Md5)), ("mods", JsonOut.StrArray(map.ModCodes)), ("profile", JsonOut.Str(profile)) };
                JsonOut.WriteFile(Path.GetFullPath(hitEventsPath, oldCwd), header, "hit_events", OsrCommand.HitEventsJson((OsuBeatmap)game.PlayableBeatmap!, game.HitEvents!));
            }
        }

        private static void writePpReplay(string outPath, LoadedMap map, JudgeGame game, string profile)
        {
            OsuBeatmap playable = (OsuBeatmap)game.PlayableBeatmap!;
            var lookup = buildLookup(playable);

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
                ("profile", JsonOut.Str(profile)),
                ("step_ms", JsonOut.Compact(w => w.WriteNumberValue(game.StepMs))),
            };
            if (game.PpRecords.Count == 0)
                throw new InvalidOperationException("pp-replay: no pp events were recorded");

            var lines = new List<string>();
            for (int n = 0; n < game.PpRecords.Count; n++)
            {
                PpRecord rec = game.PpRecords[n];
                var (index, nested) = lookup.TryGetValue(rec.HitObject, out var v)
                    ? v
                    : throw new InvalidOperationException($"judgement for unknown object {rec.HitObject.GetType()} at {rec.StartTime}");

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("event", rec.Event);
                    w.Int("index", index);
                    if (nested == null) w.WriteNull("nested"); else w.WriteString("nested", nested);
                    w.Int("pass", rec.Pass);
                    w.Double("time", rec.StartTime);
                    w.Double("end_time", rec.EndTime);
                    w.WriteString("result", rec.ResultType);
                    w.Int("attrib_index", rec.AttribIndex);
                    w.Double("pp", rec.Pp);
                    w.Int("rounded", rec.Rounded);
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "judgements", lines);
        }

        private static Dictionary<HitObject, (int index, string? nested)> buildLookup(OsuBeatmap playable)
        {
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
            return lookup;
        }

        private static void write(string outPath, LoadedMap map, JudgeGame game, string profile)
        {
            OsuBeatmap playable = (OsuBeatmap)game.PlayableBeatmap!;

            // Resolve a judged object to (top-level index, nested kind) by reference.
            var lookup = buildLookup(playable);

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
                ("profile", JsonOut.Str(profile)),
                ("step_ms", JsonOut.Compact(w => w.WriteNumberValue(game.StepMs))),
                ("passes", JsonOut.Compact(w =>
                {
                    w.WriteStartArray();
                    // The run ends a few passes after the last judgement, and how many depends on the host frame at which the end is noticed;
                    // the list stops at the pass that raised the last judgement.
                    foreach (double t in game.Passes!.Times)
                        if (t <= game.LastJudgementPassTime) w.WriteNumberValue(t);
                    w.WriteEndArray();
                })),
                ("final", JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Int("combo", game.FinalCombo);
                    w.Int("max_combo", game.FinalMaxCombo);
                    w.Double("accuracy", game.FinalAccuracy);
                    w.WriteNumber("total_score", game.FinalTotalScore);
                    w.WriteNumber("classic_score", game.FinalClassicScore);
                    w.WriteEndObject();
                })),
                // health after each pass's update (drain, then the judgements of the pass), parallel to `passes`
                ("pass_health", JsonOut.Compact(w =>
                {
                    w.WriteStartArray();
                    for (int i = 0; i < game.Passes!.Times.Count; i++)
                        if (game.Passes.Times[i] <= game.LastJudgementPassTime) w.WriteNumberValue(game.Passes.Healths[i]);
                    w.WriteEndArray();
                })),
                ("score_setup", game.ScoreSetupJson!),
                ("health_setup", game.HealthSetupJson!),
                ("would_fail", game.WouldFailJson!),
            };

            if (game.TraceInput)
            {
                var passes = game.Passes!;
                if (passes.Inputs.Count != passes.Times.Count)
                    throw new InvalidOperationException("judge: missing gameplay input pass");
                header.Add(("input_passes", JsonOut.Compact(w =>
                {
                    w.WriteStartArray();
                    for (int i = 0; i < passes.Times.Count; i++)
                    {
                        if (passes.Times[i] > game.LastJudgementPassTime) continue;
                        var sample = passes.Inputs[i];
                        w.WriteStartArray();
                        w.WriteNumberValue(sample.position.X);
                        w.WriteNumberValue(sample.position.Y);
                        w.WriteNumberValue(sample.buttons);
                        foreach (int index in sample.tracked) w.WriteNumberValue(index);
                        w.WriteEndArray();
                    }
                    w.WriteEndArray();
                })));
            }

            var lines = new List<string>();

            if (game.Records.Count != game.Results.Count)
                throw new InvalidOperationException("judge: a judgement has no score/health record");

            for (int n = 0; n < game.Results.Count; n++)
            {
                JudgementResult r = game.Results[n];
                JudgementRecord rec = game.Records[n];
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
                    // after this judgement was applied; `pass` indexes `passes`, `health_change` is the processor's own (unclamped) increase
                    w.Int("pass", rec.Pass);
                    w.WriteNumber("total_score", rec.TotalScore);
                    // lazer: ScoreInfoExtensions.GetDisplayScore(ScoringMode.Classic) of the same processor, same moment
                    w.WriteNumber("classic_score", rec.ClassicScore);
                    w.Int("combo", rec.Combo);
                    w.Double("health_before", rec.HealthBefore);
                    w.Double("health_change", rec.HealthChange);
                    w.Double("health", rec.Health);
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "judgements", lines);
            if (game.WouldHaveFailedAt != null)
                Console.WriteLine($"judge: note: lazer's health reached zero at {game.WouldHaveFailedAt:F0} ms; failing was switched off, so the play ran to the end");

            Console.WriteLine($"judge: {lines.Count} judgements, max combo {game.FinalMaxCombo}, accuracy {game.FinalAccuracy} -> {outPath}");
        }

        /// <summary>What the processors held right after one judgement was applied.</summary>
        private sealed class JudgementRecord
        {
            public int Pass;
            public long TotalScore, ClassicScore;
            public int Combo;
            public double HealthBefore, HealthChange, Health;
        }

        /// <summary>What lazer's PerformancePointsCounter logic produced on one NewJudgement or JudgementReverted event (snapshotted at event time).</summary>
        private sealed class PpRecord
        {
            public string Event = "";
            public int Pass;
            public HitObject HitObject = null!;
            public double StartTime;
            public double EndTime;
            public string ResultType = "";
            public int AttribIndex;
            public double Pp;
            public int Rounded;
        }

        /// <summary>A clock that moves only when told to.</summary>
        private sealed class StepClock : osu.Framework.Timing.IClock
        {
            private double time;
            public double CurrentTime => time;
            public double Rate => 1;
            public bool IsRunning => true;
            public void Advance(double ms) => time += ms;
        }

        /// <summary>
        /// A headless host whose game clock moves by exactly one fixed step per update frame.
        /// HeadlessGameHost's own clock falls back to real elapsed time whenever one of the host's threads has not run a frame
        /// since the last read, so with the PC busy the step of a frame varies and so do the time offsets of everything that
        /// lazer judges "on the next update" (timeouts, slider ticks and tails). Here the step never varies.
        /// </summary>
        private sealed class SteppedHost : HeadlessGameHost
        {
            private readonly StepClock clock = new StepClock();
            private readonly osu.Framework.Timing.FramedClock framed;
            private readonly double stepMs;

            /// <summary>Called once per update frame, before the frame's clock is processed, with the step in ms.</summary>
            public Action<double>? OnStep;
            public Action? AfterFrame;
            public osu.Framework.Input.Handlers.InputHandler[]? ScriptedHandlers;
            protected override IEnumerable<osu.Framework.Input.Handlers.InputHandler> CreateAvailableInputHandlers()
                => ScriptedHandlers ?? base.CreateAvailableInputHandlers();
            public long Frames;
            public double HostTime => clock.CurrentTime;
            public osu.Framework.Timing.IClock StepSource => clock;

            public SteppedHost(string name, double stepMs)
                : base(name, new HostOptions(), realtime: false)
            {
                this.stepMs = stepMs;
                framed = new osu.Framework.Timing.FramedClock(clock);
            }

            protected override osu.Framework.Timing.IFrameBasedClock SceneGraphClock => framed;

            protected override void SetupForRun()
            {
                base.SetupForRun();

                // DecouplingFramedClock (the gameplay clock before the track starts) reads this internal clock.
                var prop = typeof(osu.Framework.Development.DebugUtils).GetProperty("RealtimeClock", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)
                           ?? throw new InvalidOperationException("osu-framework has no DebugUtils.RealtimeClock any more");
                prop.SetValue(null, clock);
                if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[judge] osu.Game from {typeof(osu.Game.Rulesets.UI.FrameStabilityContainer).Assembly.Location}"); if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[judge] RealtimeClock is now {prop.GetValue(null)?.GetType().Name}");
            }

            protected override void UpdateFrame()
            {
                clock.Advance(stepMs);
                Frames++;
                framed.ProcessFrame();
                OnStep?.Invoke(stepMs);
                base.UpdateFrame();
                AfterFrame?.Invoke();
            }
        }

        /// <summary>
        /// lazer's own test track (it follows a reference clock), moved by us on the update thread right after the host's clock moved.
        /// In lazer's test scenes the audio thread moves it, reading the game clock at whatever moment it happens to run;
        /// that made the gameplay clock differ between runs. The track is not added to an audio store, so nothing else moves it.
        /// </summary>
        private sealed class SteppedTrack : osu.Game.Tests.Visual.OsuTestScene.ClockBackedTestWorkingBeatmap.TrackVirtualManual
        {
            public SteppedTrack(osu.Framework.Timing.IFrameBasedClock reference, double length)
                : base(reference)
            {
                Length = length;
            }

            public void StepNow() => UpdateState();
        }

        /// <summary>
        /// The replay player with failing switched off. Health still runs and every judgement is lazer's; only the
        /// "health is zero, stop the play" step is skipped (Player.CheckModsAllowFailure), so a bad play is judged to the end.
        /// Same effect as the No Fail mod, without putting NF in the score's mods (ORACLE_NF_MOD=1 uses the mod instead).
        /// </summary>
        private partial class JudgePlayer : osu.Game.Tests.Visual.TestReplayPlayer
        {
            public double? FirstFailTime;

            /// <summary>Number of judgements applied before the one that met the fail condition (= its position in the judgement list), and the frame-stable time.</summary>
            public (int judgement, double time)? FirstFail;

            public Func<(int judgement, double time)>? FailProbe;

            public JudgePlayer(Score score)
                : base(score, allowPause: false, showResults: false)
            {
            }

            protected override bool CheckModsAllowFailure()
            {
                if (Environment.GetEnvironmentVariable("ORACLE_NF_MOD") != null)
                    return base.CheckModsAllowFailure();

                // ORACLE_REAL_FAIL=1: the mods' own fail override runs (Easy's extra lives: ModEasyWithExtraLives.PerformFail sets health to
                // maximum and spends a retry). While it says "no failure" the play really goes on and this is not a fail moment. When it
                // finally says "fail" the play would stop there: that is the moment recorded (the first one), and the run is carried on to
                // the end like in the default mode, by answering false.
                if (Environment.GetEnvironmentVariable("ORACLE_REAL_FAIL") != null)
                {
                    bool wouldFail = GameplayState.Mods.OfType<osu.Game.Rulesets.Mods.IApplicableFailOverride>().All(m => m.PerformFail());

                    if (!wouldFail)
                        return false;
                }

                FirstFailTime ??= GameplayClockContainer.CurrentTime;
                FirstFail ??= FailProbe!();
                return false;
            }
        }

        /// <summary>
        /// Sits inside the playfield and notes the time its hit objects see (Time.Current of the frame-stable clock)
        /// at every update pass, including the extra passes the frame-stable container makes at replay frame times.
        /// </summary>
        private partial class PassRecorder : Component
        {
            public readonly List<double> Times = new List<double>();

            /// <summary>The health processor's health at the moment of each pass. This component is the last child of the playfield, so it runs after the
            /// health processor (a frame-stable component, updated first in the pass) and after every judgement of the pass.</summary>
            public readonly List<double> Healths = new List<double>();

            public Func<double>? HealthProbe;
            public readonly List<(Vector2 position, int buttons, int[] tracked)> Inputs = new();
            public Func<(Vector2, int, int[])>? InputProbe;

            protected override void Update()
            {
                base.Update();
                Times.Add(Time.Current);
                Healths.Add(HealthProbe!());
                if (InputProbe != null) Inputs.Add(InputProbe());
            }
        }

        private partial class JudgeGame : OsuGameBase
        {
            private readonly LoadedMap map;
            private readonly Replay replay;
            private JudgePlayer? player;
            private OsuScreenStack? stack;
            private double wallStart;
            private long lastLog;

            private Func<bool>? catchUpPending;
            public int CatchUpCutOffs;
            public string RunTag = "";
            public bool CollectPp;
            public bool TraceInput;

            /// <summary>
            /// FrameStabilityContainer.UpdateSubTree repeats its passes to catch up with the gameplay clock, but stops after 10 ms of
            /// REAL time (max_catchup_milliseconds). On a busy PC that cut-off falls at different passes in different runs, so the
            /// pass times differ. A frame that ends still catching up is such a cut-off; the run is then not reproducible and is
            /// rejected (the caller runs it again).
            /// </summary>
            public void CheckCatchUp()
            {
                if (HostFrameTimes.Count < 111 && Passes?.Times.Count > 0 && player!.GameplayClockContainer.IsRunning)
                    HostFrameTimes.Add(Passes.Times[^1]);
                if (catchUpPending?.Invoke() == true)
                {
                    CatchUpCutOffs++;
                    if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[cutoff] run {RunTag} gameplay time {player?.GameplayClockContainer.CurrentTime:F1}, passes so far {Passes?.Times.Count}");
                }
            }



            public readonly List<double> HostFrameTimes = new();
            public PassRecorder? Passes;
            public double StepMs;
            public double LastJudgementPassTime = double.NegativeInfinity;
            public int LastJudgementPassCount;
            public SteppedTrack? Track;
            public readonly List<SteppedTrack> Tracks = new List<SteppedTrack>();

            /// <summary>lazer may ask the working beatmap for its track more than once; every track made must move.</summary>
            public void StepTracks() { foreach (var t in Tracks) t.StepNow(); }
            public SteppedHost? Host_;
            public List<string>? traceLines = Environment.GetEnvironmentVariable("ORACLE_TRACE") != null ? new List<string>() : null;

            public readonly List<JudgementResult> Results = new List<JudgementResult>();
            public readonly List<JudgementRecord> Records = new List<JudgementRecord>();
            public readonly List<PpRecord> PpRecords = new List<PpRecord>();
            public string? ScoreSetupJson, HealthSetupJson, WouldFailJson;
            public IBeatmap? PlayableBeatmap;
            public IReadOnlyList<HitEvent>? HitEvents;
            public bool Completed;
            public string? Failure;
            public double? WouldHaveFailedAt;
            public int FinalCombo, FinalMaxCombo;
            public double FinalAccuracy;
            public long FinalTotalScore, FinalClassicScore;

            public JudgeGame(LoadedMap map, Replay replay)
            {
                this.map = map;
                this.replay = replay;
            }

            /// <summary>
            /// The gameplay clock smooths the track time with an InterpolatingFramedClock that has its own real-time stopwatch
            /// (osu.Framework InterpolatingFramedClock.realtimeClock). Real elapsed time differs from run to run, so the gameplay
            /// time did too (by up to a few ms). The stopwatch is replaced by the host's fixed-step clock.
            /// </summary>
            internal static void removeRealTimeFromGameplayClock(osu.Game.Screens.Play.GameplayClockContainer container, osu.Framework.Timing.IClock stepSource)
            {
                const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;

                object beatmapClock = typeof(osu.Game.Screens.Play.GameplayClockContainer).GetField("GameplayClock", any)?.GetValue(container)
                                      ?? throw new InvalidOperationException("GameplayClockContainer.GameplayClock not found");
                object interpolating = typeof(osu.Game.Beatmaps.FramedBeatmapClock).GetField("interpolatedTrack", any)?.GetValue(beatmapClock)
                                       ?? throw new InvalidOperationException("FramedBeatmapClock.interpolatedTrack not found");
                var field = typeof(osu.Framework.Timing.InterpolatingFramedClock).GetField("realtimeClock", any)
                            ?? throw new InvalidOperationException("InterpolatingFramedClock.realtimeClock not found");
                field.SetValue(interpolating, new osu.Framework.Timing.FramedClock(stepSource));
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();

                // The track is moved by the host's fixed step (SteppedTrack), on the update thread.
                map.Working.TrackFactory = length => { var t = new SteppedTrack(Clock, length); Tracks.Add(t); Track = t; return t; };
                map.Working.LoadTrack();
                Beatmap.Value = map.Working;
                Ruleset.Value = map.Ruleset.RulesetInfo;
                Mod[] mods = map.Mods;

                if (Environment.GetEnvironmentVariable("ORACLE_NF_MOD") != null)
                    mods = mods.Append(new osu.Game.Rulesets.Osu.Mods.OsuModNoFail()).ToArray();

                SelectedMods.Value = mods;

                var score = new Score
                {
                    Replay = replay,
                    ScoreInfo = new ScoreInfo(map.Working.BeatmapInfo, map.Ruleset.RulesetInfo) { Mods = mods, IsLegacyScore = mods.Any(m => m is osu.Game.Rulesets.Osu.Mods.OsuModRelax) },
                };

                Add(stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both });

                player = new JudgePlayer(score) { FailProbe = () => (Results.Count, player!.DrawableRuleset.FrameStableClock.CurrentTime) };
                player.OnLoadComplete += _ =>
                {
                    PlayableBeatmap = player.GameplayState.Beatmap;
                    if (Host_ != null) removeRealTimeFromGameplayClock(player.GameplayClockContainer, Host_.StepSource);
                    var scoreProcessor = player.GameplayState.ScoreProcessor;
                    var healthProcessor = player.GameplayState.HealthProcessor;
                    var healthIncrease = typeof(HealthProcessor).GetMethod("GetHealthIncreaseFor", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance, new[] { typeof(JudgementResult) })
                                         ?? throw new InvalidOperationException("HealthProcessor.GetHealthIncreaseFor not found");

                    osu.Game.Rulesets.Difficulty.PerformanceCalculator? ppCalc = null;
                    List<osu.Game.Rulesets.Difficulty.TimedDifficultyAttributes>? timedAttribs = null;
                    ScoreInfo? ppScoreInfo = null;
                    (string ev, HitObject hitObject, double startTime, double endTime, string resultType, int pass)? deferredPp = null;

                    // lazer: osu.Game/Screens/Play/HUD/PerformancePointsCounter.cs PerformancePointsCounter.onJudgementChanged
                    void recordPp(string ev, HitObject hitObject, double startTime, double endTime, string resultType, int pass)
                    {
                        if (!CollectPp || ppCalc == null || ppScoreInfo == null)
                            return;

                        if (timedAttribs == null || timedAttribs.Count == 0)
                        {
                            // lazer: PerformancePointsCounter.cs ~65/97: defer until timedAttributes are ready, keeping only the latest judgement.
                            deferredPp = (ev, hitObject, startTime, endTime, resultType, pass);
                            return;
                        }

                        int attribIndex = timedAttribs.BinarySearch(new osu.Game.Rulesets.Difficulty.TimedDifficultyAttributes(endTime, null));
                        if (attribIndex < 0)
                            attribIndex = ~attribIndex - 1;
                        attribIndex = Math.Clamp(attribIndex, 0, timedAttribs.Count - 1);

                        scoreProcessor.PopulateScore(ppScoreInfo);
                        double pp = ppCalc.Calculate(ppScoreInfo, timedAttribs[attribIndex].Attributes).Total;
                        int rounded = (int)Math.Round(pp, MidpointRounding.AwayFromZero);

                        PpRecords.Add(new PpRecord
                        {
                            Event = ev,
                            Pass = pass,
                            HitObject = hitObject,
                            StartTime = startTime,
                            EndTime = endTime,
                            ResultType = resultType,
                            AttribIndex = attribIndex,
                            Pp = pp,
                            Rounded = rounded,
                        });
                    }

                    void onPpJudgement(string ev, JudgementResult r)
                        => recordPp(ev, r.HitObject, r.HitObject.StartTime, r.HitObject.GetEndTime(), r.Type.ToString(), Passes?.Times.Count ?? 0);

                    if (CollectPp)
                    {
                        var clonedMods = player.GameplayState.Mods.Select(m => m.DeepClone()).ToArray();
                        ppCalc = map.Ruleset.CreatePerformanceCalculator();
                        ppScoreInfo = new ScoreInfo(player.GameplayState.Score.ScoreInfo.BeatmapInfo, player.GameplayState.Score.ScoreInfo.Ruleset) { Mods = clonedMods };
                        // lazer's HUD passes a token tied to its disposal, so the calculator's 10 s default timeout does not apply
                        timedAttribs = map.Ruleset.CreateDifficultyCalculator(new GameplayWorkingBeatmap(PlayableBeatmap)).CalculateTimed(clonedMods, new System.Threading.CancellationTokenSource().Token);
                        if (deferredPp is { } pending)
                        {
                            deferredPp = null;
                            recordPp(pending.ev, pending.hitObject, pending.startTime, pending.endTime, pending.resultType, pending.pass);
                        }
                        if (player.GameplayState.LastJudgementResult.Value is { } last)
                            onPpJudgement("new", last);
                    }

                    // Player wires HealthProcessor.ApplyResult before ScoreProcessor.ApplyResult, so both processors have applied the result when this runs.
                    scoreProcessor.NewJudgement += r =>
                    {
                        double frameTime = player.DrawableRuleset.FrameStableClock.CurrentTime;

                        // The pass recorder is the last child of the playfield: it must not have recorded this pass yet, or the per-pass health would miss this judgement.
                        if (Passes != null && Passes.Times.Count > 0 && Passes.Times[^1] == frameTime)
                            throw new InvalidOperationException($"judge: the pass recorder ran before a judgement of the same pass (time {frameTime})");

                        // The same call the health processor made for this result (it is idempotent for one result: the combo state only takes the minimum).
                        double change = (double)healthIncrease.Invoke(healthProcessor, new object[] { r })!;
                        double health = healthProcessor.Health.Value;

                        // ORACLE_REAL_FAIL: an extra life of Easy refills health inside the fail step of this very result, so health reads 1 after a result that drained it to 0.
                        bool lifeSpent = Environment.GetEnvironmentVariable("ORACLE_REAL_FAIL") != null && health == 1 && Math.Clamp(r.HealthAtJudgement + change, 0, 1) <= 1e-7;

                        if (!lifeSpent && Math.Clamp(r.HealthAtJudgement + change, 0, 1) != health)
                            throw new InvalidOperationException($"judge: health {r.HealthAtJudgement} + {change} does not give {health}");

                        onPpJudgement("new", r);

                        Records.Add(new JudgementRecord
                        {
                            Pass = Passes?.Times.Count ?? 0,
                            TotalScore = scoreProcessor.TotalScore.Value,
                            ClassicScore = scoreProcessor.GetDisplayScore(ScoringMode.Classic),
                            Combo = scoreProcessor.Combo.Value,
                            HealthBefore = r.HealthAtJudgement,
                            HealthChange = change,
                            Health = health,
                        });

                        Results.Add(r);
                        LastJudgementPassTime = frameTime;
                        LastJudgementPassCount = (Passes?.Times.Count ?? 0) + 1;
                    };

                    if (CollectPp)
                        scoreProcessor.JudgementReverted += r => onPpJudgement("reverted", r);

                    catchUpPending = WatchReplayCatchUp(player.DrawableRuleset);
                    Passes = new PassRecorder { HealthProbe = () => healthProcessor.Health.Value };
                    if (TraceInput)
                    {
                        // Observe the state after the real input handler and slider updates, never the replay file.
                        var ruleset = player.DrawableRuleset;
                        var field = ruleset.Playfield;
                        var input = ruleset.GetType().GetProperty("KeyBindingInputManager",
                            System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)?.GetValue(ruleset)
                            as OsuInputManager ?? throw new InvalidOperationException("Missing gameplay input manager");
                        var lookup = buildLookup((OsuBeatmap)PlayableBeatmap);
                        // Capture the f32 value before screen scaling. The inverse transform is not exact and
                        // the first layout can change between replay delivery and the playfield's update.
                        var handler = input.ReplayInputHandler ?? throw new InvalidOperationException("Missing replay input handler");
                        var toScreen = field.GamefieldToScreenSpace;
                        Vector2? position = null;
                        handler.GamefieldToScreenSpace = p => { position = p; return toScreen(p); };
                        Passes.InputProbe = () =>
                        {
                            int buttons = (input.PressedActions.Contains(OsuAction.LeftButton) ? 1 : 0)
                                          | (input.PressedActions.Contains(OsuAction.RightButton) ? 2 : 0);
                            var tracked = field.AllHitObjects.OfType<osu.Game.Rulesets.Osu.Objects.Drawables.DrawableSlider>()
                                               .Where(s => s.SliderInputManager.Tracking)
                                               .Select(s => lookup[s.HitObject].index).Order().ToArray();
                            return (position ?? throw new InvalidOperationException("No replay cursor at input pass"), buttons, tracked);
                        };
                    }
                    var addInternal = typeof(osu.Framework.Graphics.Containers.CompositeDrawable).GetMethod("AddInternal", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)
                                      ?? throw new InvalidOperationException("CompositeDrawable.AddInternal not found");
                    addInternal.Invoke(player.DrawableRuleset.Playfield, new object[] { Passes });
                };

                // RulesetConfigCache.LoadComplete fills the config dictionary on the update thread.
                // Starting the async player load earlier can race it and fail in DrawableRulesetDependencies.
                var configs = (osu.Game.Rulesets.RulesetConfigCache)Dependencies.Get<osu.Game.Rulesets.IRulesetConfigCache>();
                if (configs.IsLoaded)
                    stack.Push(player);
                else
                    configs.OnLoadComplete += _ => stack.Push(player);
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
                        $" frames={Host_?.Frames} host={Host_?.HostTime:F0} track={Track?.CurrentTime:F0} trackRunning={Track?.IsRunning} rate={Track?.Rate}" + (player.LoadState >= osu.Framework.Graphics.LoadState.Ready ? $" clock={player.GameplayClockContainer.CurrentTime:F0} running={player.GameplayClockContainer.IsRunning} completed={player.GameplayState.HasCompleted}" : ""));
                }

                if (Environment.TickCount64 - wallStart > (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null ? 120 : 300) * 1000)
                {
                    Failure = "timed out after 5 minutes of wall time";
                    Host.Exit();
                    return;
                }

                // Seen once when three judge runs started together: the player stayed in "Loading" for ever. Fail early so the caller can retry.
                int loadTimeoutMs = CollectPp ? 90 * 1000 : 40 * 1000;
                if (player.LoadState < osu.Framework.Graphics.LoadState.Ready && Environment.TickCount64 - wallStart > loadTimeoutMs)
                {
                    Failure = "the player did not finish loading within 40 s of wall time";
                    Host.Exit();
                    return;
                }

                if (player.LoadState < osu.Framework.Graphics.LoadState.Ready || !player.IsCurrentScreen())
                    return;

                if (traceLines != null && traceLines.Count < 4000)
                    traceLines.Add($"{player.GameplayClockContainer.CurrentTime:R} {Clock.CurrentTime:R} {Results.Count} {player.DrawableRuleset.FrameStableClock.CurrentTime:R}");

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
                    FinalClassicScore = sp.GetDisplayScore(ScoringMode.Classic);
                    HitEvents = sp.HitEvents.ToList();
                    WouldHaveFailedAt = player.FirstFailTime;
                    ScoreSetupJson = Setup.Score(sp);
                    HealthSetupJson = Setup.Health(player.GameplayState.HealthProcessor, PlayableBeatmap!);
                    WouldFailJson = JsonOut.Compact(w =>
                    {
                        if (player.FirstFail == null) { w.WriteNullValue(); return; }
                        w.WriteStartObject();
                        w.Int("judgement", player.FirstFail.Value.judgement);
                        w.Double("time", player.FirstFail.Value.time);
                        w.WriteEndObject();
                    });
                    Completed = true;
                    Host.Exit();
                }
            }

            private class GameplayWorkingBeatmap : WorkingBeatmap
            {
                private readonly IBeatmap gameplayBeatmap;

                public GameplayWorkingBeatmap(IBeatmap gameplayBeatmap)
                    : base(gameplayBeatmap.BeatmapInfo, null)
                {
                    this.gameplayBeatmap = gameplayBeatmap;
                }

                public override IBeatmap GetPlayableBeatmap(osu.Game.Rulesets.IRulesetInfo ruleset, IReadOnlyList<Mod> mods, System.Threading.CancellationToken cancellationToken)
                    => gameplayBeatmap;

                protected override IBeatmap GetBeatmap() => gameplayBeatmap;
                public override osu.Framework.Graphics.Textures.Texture GetBackground() => throw new NotImplementedException();
                protected override osu.Framework.Audio.Track.Track GetBeatmapTrack() => throw new NotImplementedException();
                protected override osu.Game.Skinning.ISkin GetSkin() => throw new NotImplementedException();
                public override System.IO.Stream GetStream(string storagePath) => throw new NotImplementedException();
            }
        }
    }
}
