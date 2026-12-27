// Feed simulated devices to the real input managers before the game and playfield update.
// No window, desktop event injection, replay handler, account, or score submission.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Framework.Allocation;
using osu.Framework.Graphics;
using osu.Framework.Input.Handlers;
using osu.Framework.Input.StateChanges;
using osu.Framework.Platform;
using osu.Framework.Screens;
using osu.Game;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Objects.Drawables;
using osu.Game.Rulesets.Osu.UI;
using osu.Game.Scoring;
using osu.Game.Screens;
using osu.Game.Screens.Play;
using osu.Game.Screens.Ranking;
using osuTK;
using osuTK.Input;

namespace LazerOracle;

public static partial class JudgeCommand
{
    private sealed record Report(double time, string kind, float x = 0, float y = 0);
    private sealed record Script(double step, double end, Report[] reports);

    // lazer: osu.Framework/Testing/Input/ManualInputManager.cs ManualInputHandler.
    private sealed class ScriptedDevice : InputHandler
    {
        public override bool Initialize(GameHost host) => true;
        public override bool IsActive => true;
        public void Push(IInput input) => PendingInputs.Enqueue(input);
    }

    // The base Player has no submission or spectator code. Force gameplay to continue after a miss.
    private partial class LivePlayer : Player
    {
        public LivePlayer() : base(new PlayerConfiguration { AllowPause = false, ShowResults = false, AllowSkipping = false }) { }
        public DrawableOsuRuleset Rules => (DrawableOsuRuleset)DrawableRuleset;
        public GameplayClockContainer GameplayClock => GameplayClockContainer;
        protected override bool PauseOnFocusLost => false;
        protected override bool CheckModsAllowFailure() => false;
        protected override ResultsScreen CreateResults(ScoreInfo score) => throw new InvalidOperationException("Unexpected results screen");
    }

    private partial class LiveGame : OsuGameBase
    {
        public readonly ScriptedDevice Keyboard = new();
        public readonly ScriptedDevice Mouse = new();
        public readonly List<object> Steps = new();
        public bool Finished;
        private readonly LoadedMap map;
        private readonly SteppedHost host;
        private readonly Script script;
        private readonly List<SteppedTrack> tracks = new();
        private readonly List<object> results = new();
        private readonly LivePlayer player = new();
        private Func<int[]>? tracked;
        private double? previous;
        private int sent;
        private readonly long start = Environment.TickCount64;

        public LiveGame(LoadedMap map, SteppedHost host, Script script)
        {
            this.map = map;
            this.host = host;
            this.script = script;
        }

        protected override void LoadComplete()
        {
            base.LoadComplete();
            map.Working.TrackFactory = length =>
            {
                var track = new SteppedTrack(Clock, length);
                tracks.Add(track);
                return track;
            };
            map.Working.LoadTrack();
            Beatmap.Value = map.Working;
            Ruleset.Value = map.Ruleset.RulesetInfo;
            SelectedMods.Value = map.Mods;
            var stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
            Add(stack);
            player.OnLoadComplete += _ =>
            {
                JudgeGame.removeRealTimeFromGameplayClock(player.GameplayClock, host.StepSource);
                var lookup = buildLookup((OsuBeatmap)player.GameplayState.Beatmap);
                tracked = () => player.Rules.Playfield.AllHitObjects.OfType<DrawableSlider>()
                    .Where(s => s.SliderInputManager.Tracking).Select(s => lookup[s.HitObject].index).Order().ToArray();
                player.GameplayState.ScoreProcessor.NewJudgement += r =>
                {
                    var (index, nested) = lookup[r.HitObject];
                    results.Add(new { index, nested, grade = r.Type.ToString(), offset = r.TimeOffset,
                                      clock = player.Rules.FrameStableClock.CurrentTime });
                };
            };
            var configs = (RulesetConfigCache)Dependencies.Get<IRulesetConfigCache>();
            if (configs.IsLoaded)
                stack.Push(player);
            else
                configs.OnLoadComplete += _ => stack.Push(player);
        }

        public void BeforeFrame(double step)
        {
            if (Environment.TickCount64 - start > 60000)
                throw new TimeoutException("Live input did not reach the end of the script");
            foreach (var track in tracks) track.StepNow();
            if (previous is not double at) return;
            while (sent < script.reports.Length && script.reports[sent].time <= at + step)
            {
                var e = script.reports[sent++];
                if (e.time <= at) throw new InvalidOperationException($"Late report at {e.time} after {at}");
                switch (e.kind)
                {
                    case "move":
                        var position = player.Rules.Playfield.GamefieldToScreenSpace(new Vector2(e.x, e.y));
                        Mouse.Push(new MousePositionAbsoluteInput { Position = position });
                        break;
                    case "Z_down": case "Z_up": case "X_down": case "X_up":
                        Keyboard.Push(new KeyboardKeyInput(e.kind[0] == 'Z' ? Key.Z : Key.X, e.kind.EndsWith("_down", StringComparison.Ordinal)));
                        break;
                    case "MouseLeft_down": case "MouseLeft_up": case "MouseRight_down": case "MouseRight_up":
                        Mouse.Push(new MouseButtonInput(e.kind.StartsWith("MouseLeft", StringComparison.Ordinal) ? MouseButton.Left : MouseButton.Right,
                            e.kind.EndsWith("_down", StringComparison.Ordinal)));
                        break;
                    default: throw new InvalidDataException($"Unknown gameplay report {e.kind}");
                }
            }
        }

        public void AfterFrame()
        {
            if (tracked == null || !player.IsCurrentScreen() || Finished) return;
            var rules = player.Rules;
            var time = rules.FrameStableClock.CurrentTime;
            // Let the manual track take over from the lead-in's decoupled clock. The
            // interpolator settles during this silent gap before any scripted input.
            if (time < script.reports[0].time - 50) return;
            if (previous is double prev && Math.Abs((time - prev) - script.step) > 0.001)
                throw new InvalidOperationException($"Unexpected gameplay interval {prev:R} to {time:R} (target {script.step:R})");
            previous = time;
            var input = rules.KeyBindingInputManager;
            if (input.ReplayInputHandler != null) throw new InvalidOperationException("Replay playback is active");
            var cursor = rules.Playfield.ScreenSpaceToGamefield(input.CurrentState.Mouse.Position);
            int buttons = (input.PressedActions.Contains(OsuAction.LeftButton) ? 1 : 0)
                          | (input.PressedActions.Contains(OsuAction.RightButton) ? 2 : 0);
            Steps.Add(new { time, sent, x = cursor.X, y = cursor.Y, buttons, tracked = tracked(), results = results.ToArray() });
            results.Clear();
            if (time < script.end) return;
            if (sent != script.reports.Length) throw new InvalidOperationException("Unsent reports at end");
            Finished = true;
            Host.Exit();
        }
    }

    public static void RunLive(string mapPath, string scriptPath, string? mods, string outPath)
    {
        var script = JsonSerializer.Deserialize<Script>(File.ReadAllText(scriptPath))
                     ?? throw new InvalidDataException("Missing live input script");
        if (script.step is < 0.25 or > 16 || script.end is < 100 or > 60000 || script.reports is not { Length: > 0 }
            || script.reports[0].time < 850 || script.reports[^1].time >= script.end
            || !script.reports.Select(e => e.time).SequenceEqual(script.reports.Select(e => e.time).Order()))
            throw new InvalidDataException("Expected ordered reports between 850 ms and the end of a short fixed-step play");
        if (mods is not (null or "NM" or "ST")) throw new ArgumentException("Live input supports NM and ST only");
        var map = LoadedMap.Load(mapPath, mods == "NM" ? null : mods);
        var cwd = Environment.CurrentDirectory;
        string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-live-" + Guid.NewGuid().ToString("N"));
        var output = Path.GetFullPath(outPath);
        if (File.Exists(output)) throw new IOException("Choose a fresh live input capture path");
        Directory.CreateDirectory(scratch);
        try
        {
            Environment.CurrentDirectory = scratch;
            using var host = new SteppedHost("lazer-oracle-live-" + Guid.NewGuid().ToString("N"), script.step);
            var game = new LiveGame(map, host, script);
            // lazer: WindowsGameHost.CreateAvailableInputHandlers installs keyboard before pointer.
            host.ScriptedHandlers = new InputHandler[] { game.Keyboard, game.Mouse };
            host.OnStep = game.BeforeFrame;
            host.AfterFrame = game.AfterFrame;
            host.Run(game);
            if (!game.Finished || game.Steps.Count == 0) throw new InvalidOperationException("No complete live capture");
            File.WriteAllText(output, JsonSerializer.Serialize(new
            {
                schema = 1, lazer_version = LoadedMap.LazerVersion, map_md5 = map.Md5,
                script, mods = mods ?? "NM", steps = game.Steps
            }));
            Console.WriteLine($"live-input: {game.Steps.Count} updates from {script.reports.Length} reports");
        }
        finally
        {
            Environment.CurrentDirectory = cwd;
            try { Directory.Delete(scratch, true); } catch (IOException) { }
        }
    }
}
