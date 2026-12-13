using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Allocation;
using osu.Framework.Configuration;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Cursor;
using osu.Framework.Graphics.Shapes;
using osu.Framework.Input;
using osu.Framework.Input.Handlers;
using osu.Framework.Input.StateChanges;
using osu.Framework.Platform;
using osu.Framework.Timing;
using osu.Game;
using osu.Game.Configuration;
using osu.Game.Database;
using osu.Game.Graphics.Containers;
using osu.Game.Input.Bindings;
using osu.Game.Overlays;
using osu.Game.Overlays.Volume;
using osu.Game.Tests.Visual;
using osuTK;
using osuTK.Input;

namespace LazerOracle
{
    /// <summary>
    /// <c>overlays-volume</c>, <c>overlays-wheel</c>, <c>overlays-tooltip</c>: hosts one lazer overlay rig in a headless
    /// <see cref="OsuGameBase"/> (as <c>ui-tree</c> does) under a manual clock stepped 4 ms per host frame, drives it with
    /// the fixed schedule below (volume <see cref="VolumeOverlay.Adjust"/> calls, wheel scrolls through
    /// <see cref="ScrollAdjustsVolume"/>, or the pointer resting on a tooltip target), and writes the drawable tree
    /// (the <c>ui-tree</c> line shape) plus a <c>probe</c> of the bound volumes at each sample time.
    /// Initial volumes: master 0.8, music 0.6, effect 0.4, hitsound 0.2.
    /// </summary>
    public static partial class OverlaysCommand
    {
        private const double STEP_MS = 4;

        public static void Run(string mode, string outPath)
        {
            if (mode is not ("volume" or "wheel" or "gameplay-wheel" or "gameplay-clicks" or "gameplay-blur" or "audio-gains" or "menu-voice" or "tooltip"))
                throw new ArgumentException($"overlays: unknown mode {mode}.");

            UiTreeCommand.SeedFrameworkRng(20261204);

            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-overlays-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            OverlayGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new OverlayGame(mode);
                using var host = new OverlayHost("lazer-oracle-overlays-" + Guid.NewGuid().ToString("N"));
                host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException($"overlays-{mode} failed: {game.Failure}");

            if (game.Results.Count != game.Samples.Length)
                throw new InvalidOperationException($"overlays-{mode}: the host ended after {game.Results.Count} of {game.Samples.Length} samples");

            var sb = new StringBuilder();
            sb.Append("{\n");
            sb.Append("  \"schema\": 1,\n");
            sb.Append("  \"lazer_version\": ").Append(JsonOut.Str(LoadedMap.LazerVersion)).Append(",\n");
            sb.Append("  \"target\": ").Append(JsonOut.Str("overlays-" + mode)).Append(",\n");
            sb.Append("  \"size\": [1920, 1080],\n");
            sb.Append("  \"step_ms\": 4,\n");
            sb.Append("  \"root\": ").Append(JsonOut.Str(game.RootDescription)).Append(",\n");
            sb.Append("  \"snapshots\": [");
            for (int i = 0; i < game.Results.Count; i++)
                sb.Append(i == 0 ? "\n    " : ",\n    ").Append(game.Results[i]);
            sb.Append("\n  ]\n}\n");

            string text = sb.ToString();
            using (JsonDocument.Parse(text)) { }
            string? dir = Path.GetDirectoryName(absOut);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.WriteAllText(absOut, text, new UTF8Encoding(false));
        }

        private sealed class OverlayHost : HeadlessGameHost
        {
            public OverlayHost(string name) : base(name, new HostOptions(), realtime: false) { }

            protected override void SetupConfig(IDictionary<FrameworkSetting, object> defaultOverrides)
            {
                defaultOverrides[FrameworkSetting.WindowedSize] = new Size(1920, 1080);
                base.SetupConfig(defaultOverrides);
            }
        }

        /// <summary>A container that loads a <see cref="ScriptHandler"/> as an input handler, as the framework fixtures' root does.</summary>
        private sealed partial class ScriptInputManager : CustomInputManager
        {
            public readonly ScriptHandler Handler = new ScriptHandler();

            protected override void LoadComplete()
            {
                base.LoadComplete();
                AddHandler(Handler);
            }
        }

        private sealed class ScriptHandler : InputHandler
        {
            public override bool IsActive => true;

            public void Enqueue(IInput input) => PendingInputs.Enqueue(input);
        }

        /// <summary>The tooltip target: a plain box-sized container with text, at UI (200,150) 300x200.</summary>
        private sealed partial class TooltipTarget : Container, IHasTooltip
        {
            public osu.Framework.Localisation.LocalisableString TooltipText => "Oracle tooltip text";

            public override bool HandlePositionalInput => true;
        }

        private sealed partial class OverlayGame : OsuGameBase
        {
            private readonly string mode;
            public string? Failure;
            public string RootDescription = "";
            public readonly List<string> Results = new List<string>();
            public double[] Samples = Array.Empty<double>();

            private Container? rig;
            private ScriptInputManager? inputManager;
            private VolumeOverlay? volume;
            private Drawable? dumpRoot;
            private ManualClock? manual;
            private FramedClock? framed;

            private int phase; // 0 build (LoadComplete), 1 wait for load, 2 stepping
            private double time;
            private bool firstFrame = true;
            private int sampleIndex;
            private int actionIndex;
            private int adjustIndex;

            private sealed class SchedAction
            {
                public double T;
                public GlobalAction Action;
                public float Amount = 1;
                public bool Precise;
                public IInput[]? Inputs;
            }

            private readonly List<SchedAction> schedule = new List<SchedAction>();

            public OverlayGame(string mode)
            {
                this.mode = mode;
            }

            protected override Container CreateScalingContainer() => new ScalingContainer(ScalingMode.Everything);

            protected override void LoadComplete()
            {
                base.LoadComplete();

                SkinManager.CurrentSkinInfo.Value = osu.Game.Skinning.ArgonSkin.CreateInfo().ToLiveUnmanaged();

                Audio.Volume.Value = 0.8;
                Audio.VolumeTrack.Value = 0.6;
                Audio.VolumeSample.Value = 0.4;
                LocalConfig.SetValue(OsuSetting.HitsoundVolume, 0.2);

                manual = new ManualClock { CurrentTime = 0, Rate = 1, IsRunning = true };
                framed = new FramedClock(manual);

                switch (mode)
                {
                    case "volume":
                    {
                        volume = new VolumeOverlay();
                        // an input manager with the pointer parked away from the overlay (at the default 0,0 it would hover
                        // the overlay's left edge and it would never pop out)
                        inputManager = new ScriptInputManager { RelativeSizeAxes = Axes.Both };
                        inputManager.Add(volume);
                        rig = inputManager;
                        dumpRoot = volume;
                        Samples = new double[] { 0, 100, 200, 300, 400, 500, 600, 800, 1000, 1200, 1500, 2000, 2196, 2200, 2300, 2500, 3000 };
                        schedule.Add(new SchedAction { T = 100, Action = GlobalAction.IncreaseVolume });
                        schedule.Add(new SchedAction { T = 200, Action = GlobalAction.IncreaseVolume });
                        schedule.Add(new SchedAction { T = 400, Action = GlobalAction.NextVolumeMeter });
                        schedule.Add(new SchedAction { T = 500, Action = GlobalAction.DecreaseVolume });
                        schedule.Add(new SchedAction { T = 520, Action = GlobalAction.DecreaseVolume });
                        schedule.Add(new SchedAction { T = 700, Action = GlobalAction.PreviousVolumeMeter });
                        schedule.Add(new SchedAction { T = 800, Action = GlobalAction.IncreaseVolume });
                        schedule.Add(new SchedAction { T = 1000, Action = GlobalAction.ToggleMute });
                        schedule.Add(new SchedAction { T = 1200, Action = GlobalAction.ToggleMute });
                        RootDescription = "VolumeOverlay (master 0.8, music 0.6, effect 0.4, hitsound 0.2) driven by Adjust calls: show, increase, next meter, decrease x2, previous meter, increase, mute, unmute";
                        break;
                    }

                    case "menu-voice":
                        buildVoices();
                        break;
                    case "audio-gains":
                        buildGains();
                        break;
                    case "gameplay-blur":
                        buildGameplayBlur();
                        break;
                    case "gameplay-clicks":
                        buildGameplayClicks();
                        break;
                    case "gameplay-wheel":
                        buildGameplayWheel();
                        break;

                    case "wheel":
                    {
                        volume = new VolumeOverlay();
                        inputManager = new ScriptInputManager { RelativeSizeAxes = Axes.Both };
                        var provider = new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[] { (typeof(VolumeOverlay), volume) },
                            Children = new Drawable[]
                            {
                                volume,
                                new ScrollAdjustsVolume(false) { Child = new Box { RelativeSizeAxes = Axes.Both } },
                            },
                        };
                        inputManager.Add(provider);
                        rig = inputManager;
                        dumpRoot = volume;
                        Samples = new double[] { 0, 100, 200, 300, 500, 700, 900, 1000, 1100, 1500, 2000, 2100, 2500 };
                        addScroll(100, 1, false);
                        addScroll(200, 1, false);
                        addScroll(500, -1, false);
                        addScroll(900, 0.5f, true);
                        addScroll(1000, 0.5f, true);
                        RootDescription = "VolumeOverlay (master 0.8, music 0.6, effect 0.4, hitsound 0.2) behind a ScrollAdjustsVolume covering the screen; wheel scrolls at the centre";
                        break;
                    }

                    case "tooltip":
                    {
                        inputManager = new ScriptInputManager { RelativeSizeAxes = Axes.Both };
                        var tooltips = new osu.Game.Graphics.Cursor.OsuTooltipContainer(null!) { RelativeSizeAxes = Axes.Both };
                        tooltips.Add(new TooltipTarget { Position = new Vector2(200, 150), Size = new Vector2(300, 200) });
                        inputManager.Add(tooltips);
                        rig = inputManager;
                        dumpRoot = tooltips;
                        Samples = new double[] { 0, 100, 200, 228, 300, 400, 600, 1000, 1200, 1400, 1600, 2000 };
                        // the target's centre in window pixels: UI (350,250) at the 1.40625 scale of 1920x1080
                        schedule.Add(new SchedAction
                        {
                            T = 8,
                            Inputs = new IInput[] { new MousePositionAbsoluteInput { Position = new Vector2(492.1875f, 351.5625f) } },
                        });
                        schedule.Add(new SchedAction
                        {
                            T = 1100,
                            Inputs = new IInput[] { new MousePositionAbsoluteInput { Position = new Vector2(1500, 900) } },
                        });
                        RootDescription = "OsuTooltipContainer (no cursor) over one 300x200 target at UI (200,150) with text 'Oracle tooltip text'; the pointer rests on it from 8 ms and leaves at 1100 ms";
                        break;
                    }
                }

                rig!.Clock = framed;
                Add(rig);
                phase = 1;
            }

            private void addScroll(double t, float dy, bool precise)
            {
                schedule.Add(new SchedAction
                {
                    T = t,
                    Inputs = new IInput[] { new MouseScrollRelativeInput { Delta = new Vector2(0, dy), IsPrecise = precise } },
                });
            }

            protected override void Update()
            {
                base.Update();

                if (Failure != null)
                    return;

                try
                {
                    step();
                }
                catch (Exception e)
                {
                    Failure = e.ToString();
                    Host.Exit();
                }
            }

            private void step()
            {
                if (phase == 1)
                {
                    if (rig!.LoadState < LoadState.Loaded)
                        return;

                    phase = 2;
                    time = 0;
                    firstFrame = true;
                    if (inputManager != null)
                        inputManager.Handler.Enqueue(new MousePositionAbsoluteInput { Position = new Vector2(1700, 100) });
                }

                if (phase != 2)
                    return;

                if (!firstFrame)
                    time += STEP_MS;

                firstFrame = false;
                manual!.CurrentTime = time;
                if (mode == "gameplay-wheel")
                    feedGameplayWheel();
                if (mode == "gameplay-clicks")
                    feedGameplayClicks();

                // Input entries are enqueued now (processed in this frame's subtree update). Adjust entries are fired in
                // UpdateAfterChildren instead: in the real game Adjust arrives through input propagation, after the
                // frame's framed clock was processed, so its transforms start at this frame's time (firing here, from
                // Game.Update, would read the previous frame's framed time and start everything one step early).
                while (actionIndex < schedule.Count && schedule[actionIndex].Inputs != null && schedule[actionIndex].T <= time + 1e-6)
                {
                    foreach (var input in schedule[actionIndex++].Inputs!)
                        inputManager!.Handler.Enqueue(input);
                }
            }

            protected override void UpdateAfterChildren()
            {
                base.UpdateAfterChildren();

                if (Failure != null || phase != 2 || sampleIndex >= Samples.Length)
                    return;

                while (adjustIndex < schedule.Count && schedule[adjustIndex].Inputs == null && schedule[adjustIndex].T <= time + 1e-6)
                {
                    var a = schedule[adjustIndex++];
                    volume!.Adjust(a.Action, a.Amount, a.Precise);
                }

                if (time + 1e-6 < Samples[sampleIndex])
                    return;

                if (mode == "menu-voice")
                {
                    captureVoices();
                    return;
                }

                if (mode == "audio-gains")
                {
                    captureGains();
                    return;
                }

                if (mode == "gameplay-blur")
                {
                    captureGameplayBlur();
                    return;
                }

                if (mode == "gameplay-clicks")
                {
                    captureGameplayClicks();
                    return;
                }

                if (mode == "gameplay-wheel")
                {
                    var input = wheelCases.FirstOrDefault(w => w.time == time);
                    Results.Add($"{{\"time\":{time:0},\"input\":{JsonSerializer.Serialize(input)},\"probe\":{probe()}}}");
                    if (++sampleIndex >= Samples.Length)
                        Host.Exit();
                    return;
                }

                rebuildTextureNames();
                var lines = new List<string>();
                UiTreeDump.Dump(dumpRoot!, 1000, false, lines);
                Results.Add($"{{\"time\":{JsonSerializer.Serialize(Samples[sampleIndex])},\"probe\":{probe()},\"nodes\":[{string.Join(",", lines)}]}}");
                sampleIndex++;

                if (sampleIndex >= Samples.Length)
                    Host.Exit();
            }

            private string probe()
            {
                var ci = System.Globalization.CultureInfo.InvariantCulture;
                string Num(double v) => v.ToString("R", ci);

                if (mode == "tooltip")
                    return "{\"tooltip\":\"see nodes\"}";

                string hitsound = LocalConfig.Get<double>(OsuSetting.HitsoundVolume).ToString("R", ci);
                return $"{{\"master\":{Num(Audio.Volume.Value)},\"music\":{Num(Audio.VolumeTrack.Value)},\"effect\":{Num(Audio.VolumeSample.Value)},\"hitsound\":{hitsound},\"muted\":{(volume!.IsMuted.Value ? "true" : "false")},\"visible\":{(volume.State.Value == Visibility.Visible ? "true" : "false")}}}";
            }

            /// <summary>The stores that serve sprites: lazer's resources and the skins' own stores (see TextureNames).</summary>
            private void rebuildTextureNames()
            {
                var stores = new List<(string, osu.Framework.Graphics.Textures.TextureStore)>();
                stores.Add(("resources", Textures));

                if (Dependencies.Get<osu.Framework.Graphics.Textures.LargeTextureStore>() is { } large)
                    stores.Add(("resources/large", large));

                var prop = typeof(osu.Game.Skinning.Skin).GetProperty("Textures", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!;

                foreach (var src in SkinManager.AllSources)
                {
                    if (src is osu.Game.Skinning.Skin sk && prop.GetValue(sk) is osu.Framework.Graphics.Textures.TextureStore ts)
                        stores.Add(("skin:" + sk.SkinInfo.Value.Name + (sk == SkinManager.CurrentSkin.Value ? "" : " (fallback)"), ts));
                }

                TextureNames.Rebuild(stores);
            }
        }
    }
}
