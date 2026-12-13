using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Reflection;
using osu.Framework.Allocation;
using osu.Framework.Audio;
using osu.Framework.Graphics;
using osu.Framework.Screens;
using osu.Game;
using osu.Game.Beatmaps;
using osuTK;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The scripted-input and event-trace half of the ui-tree host (the rest of UiGame is in UiTreeCommand.cs).
        private partial class UiGame
        {
            public InputScript? Script;
            public string[] ExtraMaps = Array.Empty<string>();
            public bool TraceOn;
            public int ScriptNext;

            private readonly List<IScreen> pendingScreens = new List<IScreen>();

            private sealed class PollProbe
            {
                public string Name = "";
                public Drawable? Owner;
                public Func<double> Get = () => 0;
                public double Last = double.NaN;
            }

            private readonly List<PollProbe> pollProbesList = new List<PollProbe>();
            private bool probesBuilt;
            private Func<bool>? gameplayPaused;

            /// <summary>Once per update frame, after the clock moved and before the frame's update: the track step, and the scripted input that is due.</summary>
            public void OnHostStep()
            {
                StepTracks();
                if (UiAudioTap.Enabled)
                {
                    UiAudioTap.Step(FreezeHost!.StepSource.CurrentTime, gameplayTime());
                    if (UiAudioTap.UntilGameplay is double until && gameplayTime() is double gp && gp >= until) FreezeHost.Exit();
                }

                if (!TraceOn || Script == null || startHostTime == null || Failure != null)
                    return;

                double t = FreezeHost!.StepSource.CurrentTime - startHostTime.Value;

                while (ScriptNext < Script.Events.Count && Script.Events[ScriptNext].T <= t + 1e-6)
                {
                    try { inject(Script.Events[ScriptNext++]); }
                    catch (Exception e)
                    {
                        Failure = $"input script event {ScriptNext - 1} ({Script.Events[ScriptNext - 1].Raw}): {e.Message}";
                        Host.Exit();
                        return;
                    }
                }
            }

            /// <summary>The nth drawable of that class (or a subclass) that is loaded, alive, present and drawn visibly, in tree order.</summary>
            private Drawable find(string typeName, int nth)
            {
                // under the dumped tree first, then anywhere in the game (the main menu's logo lives beside its screen)
                var near = dumpRoot?.Invoke() ?? root;
                return (near != null ? findUnder(near, typeName, nth) : null)
                       ?? findUnder(this, typeName, nth)
                       ?? throw new InvalidOperationException($"no visible {typeName} number {nth} in the tree");
            }

            private static Drawable? findUnder(Drawable top, string typeName, int nth)
            {
                int n = 0;
                Drawable? hit = null;

                UiTreeDump.Visit(top, d =>
                {
                    if (hit != null || d.LoadState < LoadState.Ready || !d.IsAlive || !d.IsPresent || d.DrawColourInfo.Colour.MaxAlpha <= 0)
                        return;

                    for (Type? t = d.GetType(); t != null; t = t.BaseType)
                    {
                        if (UiTreeDump.TypeName(t) == typeName)
                        {
                            if (n++ == nth) hit = d;
                            return;
                        }
                    }
                });

                return hit;
            }

            private void inject(ScriptEvent ev)
            {
                var handler = FreezeHost!.Input ?? throw new InvalidOperationException("scripted run without an input handler");

                switch (ev.Type)
                {
                    case "move":
                    {
                        Vector2 pos;

                        if (ev.ToType != null)
                        {
                            var d = find(ev.ToType, ev.Nth);
                            pos = d.ToScreenSpace(d.LayoutRectangle.Centre) + new Vector2((float)ev.OffX, (float)ev.OffY);
                        }
                        else
                            pos = new Vector2((float)ev.X!.Value, (float)ev.Y!.Value);

                        foreach (var i in InputScript.InputsOf(ev, pos)) handler.Enqueue(i);
                        UiTrace.Input(ev, "move", x: pos.X, y: pos.Y);
                        break;
                    }

                    case "mouse_down":
                    case "mouse_up":
                    case "click":
                        foreach (var i in InputScript.InputsOf(ev, default)) handler.Enqueue(i);
                        UiTrace.Input(ev, ev.Type, button: InputScript.ButtonOf(ev).ToString());
                        break;

                    case "key_down":
                    case "key_up":
                    case "key":
                        foreach (var i in InputScript.InputsOf(ev, default)) handler.Enqueue(i);
                        UiTrace.Input(ev, ev.Type, key: InputScript.KeyOf(ev).ToString());
                        break;

                    case "scroll":
                        foreach (var i in InputScript.InputsOf(ev, default)) handler.Enqueue(i);
                        UiTrace.Input(ev, "scroll", dx: ev.Dx ?? 0, dy: ev.Dy ?? 0);
                        break;

                    case "sleep":
                        // wall time only: the stepped clock does not move, a background task (the carousel's filter) gets time to finish
                        System.Threading.Thread.Sleep((int)ev.Ms);
                        break;

                    case "seek":
                    {
                        // jump the stepped host clock to the event's host-relative target time: the framed clock
                        // reports the jump as one large (signed) elapsed frame time next frame, as a gameplay seek
                        // does inside a player. Script events after this one fire when the clock reaches their
                        // times again; events already consumed do not fire twice.
                        double absolute = startHostTime!.Value + ev.SeekTo!.Value;
                        FreezeHost!.SeekTo(absolute);
                        UiTrace.Input(ev, "seek", text: ev.SeekTo.Value.ToString("R", CultureInfo.InvariantCulture));
                        break;
                    }

                    case "text":
                    {
                        // text reaches a TextBox through the host's TextInputSource (SDL fills it in a real run)
                        var source = Dependencies.Get<osu.Framework.Input.TextInputSource>();
                        var trigger = typeof(osu.Framework.Input.TextInputSource).GetMethod("TriggerTextInput", BindingFlags.NonPublic | BindingFlags.Instance)
                                      ?? throw new InvalidOperationException("TextInputSource.TriggerTextInput not found");
                        trigger.Invoke(source, new object[] { ev.Text! });
                        UiTrace.Input(ev, "text", text: ev.Text);
                        break;
                    }

                    case "ime_composition":
                    {
                        // composition reaches the focused TextBox the same way (the framework's ManualTextInputSource does exactly this in its test scenes)
                        var source = Dependencies.Get<osu.Framework.Input.TextInputSource>();
                        var trigger = typeof(osu.Framework.Input.TextInputSource).GetMethod("TriggerImeComposition", BindingFlags.NonPublic | BindingFlags.Instance)
                                      ?? throw new InvalidOperationException("TextInputSource.TriggerImeComposition not found");
                        trigger.Invoke(source, new object[] { ev.Text!, ev.SelStart, ev.SelLength });
                        UiTrace.Input(ev, "ime_composition", text: ev.Text);
                        break;
                    }

                    case "ime_result":
                    {
                        var source = Dependencies.Get<osu.Framework.Input.TextInputSource>();
                        var trigger = typeof(osu.Framework.Input.TextInputSource).GetMethod("TriggerImeResult", BindingFlags.NonPublic | BindingFlags.Instance)
                                      ?? throw new InvalidOperationException("TextInputSource.TriggerImeResult not found");
                        trigger.Invoke(source, new object[] { ev.Text! });
                        UiTrace.Input(ev, "ime_result", text: ev.Text);
                        break;
                    }
                }
            }

            /// <summary>Called when the target is loaded and its clock starts: from here on the trace is recorded.</summary>
            private void beginTrace() => UiTrace.Enabled = true;

            private bool screensLoading()
            {
                pendingScreens.RemoveAll(s => !s.ValidForPush || (((Drawable)s).LoadState >= LoadState.Loaded && ((Drawable)s).Parent != null));
                return pendingScreens.Count > 0;
            }

            private readonly Dictionary<object, string> otherStores = new Dictionary<object, string>(ReferenceEqualityComparer.Instance);

            private string storeLabel(object store)
            {
                if (ReferenceEquals(store, Dependencies.Get<AudioManager>().Samples))
                    return "resources";

                const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;

                string? sampleField(osu.Game.Skinning.Skin skin)
                {
                    foreach (string field in new[] { "samples", "hitSamples", "resourceHitSamples" })
                    {
                        var f = typeof(osu.Game.Skinning.Skin).GetField(field, any);
                        if (f != null && ReferenceEquals(f.GetValue(skin), store))
                            return field;
                    }
                    return null;
                }

                // Player inserts the working beatmap's skin above the SkinManager
                // sources. Its hit store can contain exactly the same sample names.
                if (target == "player" && SetFolder != null && Beatmap.Value.Skin is osu.Game.Skinning.Skin mapSkin
                    && sampleField(mapSkin) is string layer)
                    return $"beatmap/{layer}";

                foreach (var src in SkinManager.AllSources)
                {
                    if (src is osu.Game.Skinning.Skin sk && sampleField(sk) is string field)
                        return $"skin:{sk.SkinInfo.Value.Name}{(sk == SkinManager.CurrentSkin.Value ? "" : " (fallback)")}/{field}";
                }

                if (!otherStores.TryGetValue(store, out string? label))
                    otherStores[store] = label = $"other#{otherStores.Count}";

                return label;
            }

            private void setupTrace()
            {
                UiTrace.Now = () => FreezeHost!.StepSource.CurrentTime - (startHostTime ?? FreezeHost.StepSource.CurrentTime);
                UiTrace.DumpRoot = () => dumpRoot?.Invoke() ?? root;
                UiTrace.GlobalSampleVolume = () => Dependencies.Get<AudioManager>().Samples.AggregateVolume.Value;
                UiTrace.StoreLabel = storeLabel;

                // the game's beatmap clock (what beat-synced drawables read: carousel panels, text box carets, the logo) interpolates the track with a real-time
                // stopwatch of its own: replaced by the host's step clock, as the gameplay clock's is (removeRealTimeFromGameplayClock)
                {
                    const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
                    object beatmapClock = typeof(OsuGameBase).GetField("beatmapClock", any)?.GetValue(this) ?? throw new InvalidOperationException("OsuGameBase.beatmapClock not found");
                    object interpolating = typeof(FramedBeatmapClock).GetField("interpolatedTrack", any)?.GetValue(beatmapClock) ?? throw new InvalidOperationException("FramedBeatmapClock.interpolatedTrack not found");
                    typeof(osu.Framework.Timing.InterpolatingFramedClock).GetField("realtimeClock", any)!.SetValue(interpolating, new osu.Framework.Timing.FramedClock(FreezeHost!.StepSource));
                }

                // every beatmap the run selects gets a track that moves with the host's steps (see UiTrace.InstallSteppedTracks)
                UiTrace.InstallSteppedTracks(length =>
                {
                    var t = new SteppedTrack(Clock, length);
                    lock (tracks) tracks.Add(t);
                    return t;
                });

                if (stack != null)
                {
                    stack.ScreenPushed += (last, next) =>
                    {
                        pendingScreens.Add(next);
                        UiTrace.Screen("push", next, last);
                        ((Drawable)next).OnLoadComplete += _ => UiTrace.Screen("entered", next, last);
                    };

                    stack.ScreenExited += (last, next) => UiTrace.Screen("exit", last, next);
                }

                Beatmap.ValueChanged += e =>
                {
                    var m = e.NewValue.BeatmapInfo;
                    UiTrace.State("beatmap", null, $"{m.Metadata.Artist} - {m.Metadata.Title} [{m.DifficultyName}]");
                };
            }

            private void buildProbes()
            {
                probesBuilt = true;

                if (target is "pause" or "pause-menu" && dumpRoot?.Invoke() is osu.Game.Screens.Play.GameplayMenuOverlay overlay)
                {
                    pollProbesList.Add(new PollProbe
                    {
                        Name = "selected_button",
                        Owner = overlay,
                        Get = () =>
                        {
                            var buttons = overlay.Buttons;

                            for (int i = 0; i < buttons.Count; i++)
                                if (buttons[i].State == osu.Game.Graphics.UserInterface.SelectionState.Selected)
                                    return i;

                            return -1;
                        },
                    });
                }

                if (modOverlay != null)
                {
                    // the selected mod set, with the settings that differ from the default (SettingDescription): "DT(Speed change: 1.5x),HD"; the list changes when a panel
                    // is clicked, the text changes when a setting of a selected mod does (ModSettingChangeTracker)
                    var modsOverlay = modOverlay;
                    osu.Game.Configuration.ModSettingChangeTracker? tracker = null;

                    string describe() => string.Join(",", modsOverlay.SelectedMods.Value.Select(m =>
                    {
                        string d = string.Join(";", m.SettingDescription.Select(x => $"{x.setting}={x.value}"));
                        return d.Length > 0 ? $"{m.Acronym}({d})" : m.Acronym;
                    }));

                    modsOverlay.SelectedMods.BindValueChanged(v =>
                    {
                        tracker?.Dispose();
                        tracker = new osu.Game.Configuration.ModSettingChangeTracker(modsOverlay.SelectedMods.Value);
                        tracker.SettingChanged += _ => UiTrace.State("selected_mods", modsOverlay, describe());
                        UiTrace.State("selected_mods", modsOverlay, describe());
                    }, true);
                }

                if (gameplayPaused != null)
                {
                    // 1 while the gameplay clock is stopped: the pause, and the resume once the modsOverlay's Continue has run through its (delayed) resume
                    var paused = gameplayPaused;
                    pollProbesList.Add(new PollProbe { Name = "gameplay_paused", Owner = null, Get = () => paused() ? 1 : 0 });
                }

                if (target.StartsWith("main-menu", StringComparison.Ordinal) && root is osu.Game.Screens.Menu.MainMenu menu)
                {
                    const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
                    var hold = (osu.Game.Screens.Menu.HoldToExitGameOverlay?)typeof(osu.Game.Screens.Menu.MainMenu).GetField("holdToExitGameOverlay", any)!.GetValue(menu);
                    var buttons = (osu.Game.Screens.Menu.ButtonSystem)typeof(osu.Game.Screens.Menu.MainMenu).GetField("Buttons", any)!.GetValue(menu)!;

                    if (hold != null)
                    {
                        // every change of the progress (the hold's own transform moves it each frame): a hold and its cancel show as a rise and a fall
                        hold.Progress.ValueChanged += v => UiTrace.Probe("hold_progress", hold, v.NewValue);
                    }

                    buttons.StateChanged += s => UiTrace.State("button_system", buttons, s.ToString());
                    UiTrace.State("button_system", buttons, buttons.State.ToString());
                }
            }

            private void pollProbes()
            {
                if (!probesBuilt) buildProbes();

                foreach (var p in pollProbesList)
                {
                    double v = p.Get();

                    if (v != p.Last)
                    {
                        p.Last = v;
                        UiTrace.Probe(p.Name, p.Owner, v);
                    }
                }
            }
        }
    }
}
