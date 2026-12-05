using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using HarmonyLib;
using osu.Framework.Audio;
using osu.Framework.Audio.Sample;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Input.Bindings;
using osu.Framework.Input.Events;
using osu.Framework.Platform;
using osu.Game.Input.Bindings;

namespace LazerOracle
{
    /// <summary>
    /// The ordered event trace of a scripted <c>ui-tree</c> run (contract check 3, docs/LAZER-PORT.md): every sample lazer plays, every input event
    /// that reached a drawable, every key binding action lazer resolved, every screen push and exit, every overlay that showed or hid, and a few
    /// named probes (hold progress, pause button selection).
    ///
    /// The trace only observes: a handful of framework methods are wrapped with a prefix or postfix (Lib.Harmony) that copies what it sees into a list,
    /// reads no clock of its own, takes no lock that the game takes and changes no argument and no result, so the game runs the same code in the same order
    /// with or without it. Times are the host's stepped game clock, ms since the target was loaded and settled (the same <c>time</c> as the snapshots).
    /// Everything that happens before that moment (the load of the target runs in wall time) is not recorded.
    /// </summary>
    public static class UiTrace
    {
        public static volatile bool Enabled;

        /// <summary>Game time in ms since t=0 of the target.</summary>
        public static Func<double> Now = () => 0;

        /// <summary>The drawable whose tree the snapshots dump: paths in the trace are relative to it, as in the snapshots.</summary>
        public static Func<Drawable?> DumpRoot = () => null;

        /// <summary>Which store served a sample (a name for the store object).</summary>
        public static Func<object, string> StoreLabel = _ => "other";

        /// <summary>The game's global sample store, for the volume everything under it is multiplied with.</summary>
        public static Func<double> GlobalSampleVolume = () => 1;

        /// <summary>Set when a hook failed: the run is then not trusted and fails at the end.</summary>
        public static string? HookError;

        private sealed class Entry
        {
            public double T;
            public string Prefix = "";   // the JSON object without its closing brace
            public bool? Handled;        // written as the last field when known
            public bool Keep = true;
            public string Render() => Prefix + (Handled != null ? ",\"handled\":" + (Handled.Value ? "true" : "false") : "") + "}";
        }

        private static readonly List<Entry> entries = new List<Entry>();
        private static readonly object gate = new object();

        public static int Count { get { lock (gate) return entries.Count(e => e.Keep); } }

        public static List<string> Lines()
        {
            lock (gate)
                return entries.Where(e => e.Keep).Select(e => e.Render()).ToList();
        }

        private static Entry? add(string kind, Action<Utf8JsonWriter> fields)
        {
            if (!Enabled) return null;

            double t = Now();
            string json = JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteNumber("t", t);
                w.WriteString("kind", kind);
                fields(w);
                w.WriteEndObject();
            });

            var e = new Entry { T = t, Prefix = json[..^1] };
            lock (gate) entries.Add(e);
            return e;
        }

        // ---------------------------------------------------------------- what the hosting code records itself

        public static void Input(ScriptEvent ev, string input, double? x = null, double? y = null, string? key = null, string? button = null, double? dx = null, double? dy = null, string? text = null)
        {
            add("input", w =>
            {
                w.WriteString("input", input);
                if (x != null) w.WriteNumber("x", x.Value);
                if (y != null) w.WriteNumber("y", y.Value);
                if (key != null) w.WriteString("key", key);
                if (button != null) w.WriteString("button", button);
                if (dx != null) w.WriteNumber("dx", dx.Value);
                if (dy != null) w.WriteNumber("dy", dy.Value);
                if (text != null) w.WriteString("text", text);
                w.WriteNumber("script_t", ev.T);
            });
        }

        public static void Screen(string change, object? screen, object? from)
        {
            add("screen", w =>
            {
                w.WriteString("change", change);
                w.WriteString("screen", screen == null ? "none" : UiTreeDump.TypeName(screen.GetType()));
                w.WriteString(change == "exit" ? "to" : "from", from == null ? "none" : UiTreeDump.TypeName(from.GetType()));
            });
        }

        public static void Overlay(Drawable d, string state)
        {
            // overlays proper (OverlayContainer: pause, results panels, settings, ...) and every show/hide inside the dumped tree; not the cursor's own fade
            if (!(d is OverlayContainer) && PathOf(d) == null)
                return;

            add("overlay", w =>
            {
                w.WriteString("state", state);
                drawable(w, "drawable", d);
            });
        }

        public static void Probe(string name, Drawable? owner, double value)
        {
            add("probe", w =>
            {
                w.WriteString("name", name);
                if (owner != null) drawable(w, "drawable", owner);
                w.WriteNumber("value", value);
            });
        }

        public static void ProbeText(string name, Drawable? owner, string value)
        {
            add("probe", w =>
            {
                w.WriteString("name", name);
                if (owner != null) drawable(w, "drawable", owner);
                w.WriteString("value", value);
            });
        }

        public static void State(string name, Drawable? owner, string value)
        {
            add("state", w =>
            {
                w.WriteString("name", name);
                if (owner != null) drawable(w, "drawable", owner);
                w.WriteString("value", value);
            });
        }

        // ---------------------------------------------------------------- drawable identity

        private static readonly PropertyInfo internalChildren = typeof(CompositeDrawable).GetProperty("InternalChildren", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance)
                                                                ?? throw new InvalidOperationException("CompositeDrawable.InternalChildren not found");

        /// <summary>The path of a drawable in the dumped tree ("0.3.1", as in the snapshots), or null when it is not under the dump root.</summary>
        public static string? PathOf(Drawable d)
        {
            Drawable? root = DumpRoot();
            if (root == null) return null;

            var parts = new List<int>();

            for (Drawable cur = d; cur != root; )
            {
                var parent = cur.Parent;
                if (parent == null) return null;

                var children = (IReadOnlyList<Drawable>)internalChildren.GetValue(parent)!;
                int idx = -1;

                for (int i = 0; i < children.Count; i++)
                    if (ReferenceEquals(children[i], cur)) { idx = i; break; }

                if (idx < 0) return null;
                parts.Add(idx);
                cur = parent;
            }

            parts.Reverse();
            return "0" + string.Concat(parts.Select(p => "." + p));
        }

        private static void drawable(Utf8JsonWriter w, string property, Drawable? d)
        {
            w.WritePropertyName(property);

            if (d == null)
            {
                w.WriteNullValue();
                return;
            }

            w.WriteStartObject();
            w.WriteString("type", UiTreeDump.TypeName(d.GetType()));
            if (!string.IsNullOrEmpty(d.Name)) w.WriteString("name", d.Name);
            string? path = PathOf(d);
            if (path != null) w.WriteString("path", path);

            w.WritePropertyName("ancestors");
            w.WriteStartArray();
            int n = 0;
            for (var p = d.Parent; p != null && n < 3; p = p.Parent, n++)
                w.WriteStringValue(UiTreeDump.TypeName(p.GetType()));
            w.WriteEndArray();
            w.WriteEndObject();
        }

        // ---------------------------------------------------------------- the hooks

        private static Harmony? harmony;

        public static void Install()
        {
            if (harmony != null) return;
            harmony = new Harmony("lazer-oracle.ui-trace");

            Assembly fw = typeof(GameHost).Assembly;
            const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly;

            // samples: every play of a sample channel, and which store the sample came from
            Type channelBass = fw.GetType("osu.Framework.Audio.Sample.SampleChannelBass") ?? throw new InvalidOperationException("SampleChannelBass not found");
            harmony.Patch(channelBass.GetMethod("Play", any, Type.EmptyTypes) ?? throw new InvalidOperationException("SampleChannelBass.Play not found"),
                prefix: new HarmonyMethod(typeof(UiTrace), nameof(samplePlayPrefix)));

            Type sampleStore = fw.GetType("osu.Framework.Audio.Sample.SampleStore") ?? throw new InvalidOperationException("SampleStore not found");
            harmony.Patch(sampleStore.GetMethod("Get", any, new[] { typeof(string) }) ?? throw new InvalidOperationException("SampleStore.Get not found"),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(sampleStoreGetPostfix)));

            // input events as drawables receive them
            harmony.Patch(typeof(Drawable).GetMethod(nameof(Drawable.TriggerEvent), new[] { typeof(UIEvent) }) ?? throw new InvalidOperationException("Drawable.TriggerEvent not found"),
                prefix: new HarmonyMethod(typeof(UiTrace), nameof(eventPrefix)),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(eventPostfix)));

            // key bindings resolved to actions (lazer's global actions, and the osu! ruleset's own)
            patchActions(typeof(KeyBindingContainer<GlobalAction>));
            patchActions(typeof(KeyBindingContainer<osu.Game.Rulesets.Osu.OsuAction>));

            // debug only (ORACLE_RNG_LOG=<file>): every draw from osu.Framework.Utils.RNG with the calling methods, to find who consumes the seeded stream
            if (Environment.GetEnvironmentVariable("ORACLE_RNG_LOG") is { Length: > 0 } rngLog)
            {
                rngLogPath = rngLog;
                System.IO.File.WriteAllText(rngLogPath, "");
                harmony.Patch(typeof(osu.Game.Graphics.Backgrounds.TrianglesV2).GetMethod("Reset") ?? throw new InvalidOperationException("TrianglesV2.Reset not found"),
                    prefix: new HarmonyMethod(typeof(UiTrace), nameof(trianglesResetPrefix)));
                foreach (var m in typeof(osu.Framework.Utils.RNG).GetMethods(BindingFlags.Public | BindingFlags.Static).Where(m => m.Name is "Next" or "NextDouble"))
                    harmony.Patch(m, prefix: new HarmonyMethod(typeof(UiTrace), nameof(rngPrefix)));
            }

            // overlays and every other VisibilityContainer: state changes
            harmony.Patch(typeof(VisibilityContainer).GetMethod("LoadComplete", any) ?? throw new InvalidOperationException("VisibilityContainer.LoadComplete not found"),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(visibilityLoaded)));
        }

        /// <summary>
        /// A beatmap without an audio file gets a <c>TrackVirtual</c> from <c>WorkingBeatmap.LoadTrack</c>, which runs on a real-time stopwatch:
        /// everything beat-synced (the pulsing panels of the carousel, the caret of a text box, the logo) would follow wall time. The replacement
        /// comes from the host (a track that moves with the host's steps). Needed once the carousel selects a beatmap other than the one the run started with.
        /// </summary>
        public static void InstallSteppedTracks(Func<double, osu.Framework.Audio.Track.Track> replaceVirtual)
        {
            stepped = replaceVirtual;
            harmony!.Patch(typeof(osu.Game.Beatmaps.WorkingBeatmap).GetMethod(nameof(osu.Game.Beatmaps.WorkingBeatmap.LoadTrack)) ?? throw new InvalidOperationException("WorkingBeatmap.LoadTrack not found"),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(loadTrackPostfix)));
        }

        private static Func<double, osu.Framework.Audio.Track.Track>? stepped;
        private static readonly FieldInfo workingTrackField = typeof(osu.Game.Beatmaps.WorkingBeatmap).GetField("track", BindingFlags.NonPublic | BindingFlags.Instance)
                                                              ?? throw new InvalidOperationException("WorkingBeatmap.track not found");

        private static void loadTrackPostfix(osu.Game.Beatmaps.WorkingBeatmap __instance, ref osu.Framework.Audio.Track.Track __result)
        {
            try
            {
                if (__result is osu.Framework.Audio.Track.TrackVirtual v && stepped != null)
                {
                    var replacement = stepped(v.Length);
                    workingTrackField.SetValue(__instance, replacement);
                    __result = replacement;
                }
            }
            catch (Exception e) { fail(e); }
        }

        private static void patchActions(Type container)
        {
            const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly;
            harmony!.Patch(container.GetMethod("PropagatePressed", any) ?? throw new InvalidOperationException($"{container.Name}.PropagatePressed not found"),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(actionPressedPostfix)));
            harmony.Patch(container.GetMethod("PropagateReleased", any) ?? throw new InvalidOperationException($"{container.Name}.PropagateReleased not found"),
                prefix: new HarmonyMethod(typeof(UiTrace), nameof(actionReleasedPrefix)),
                postfix: new HarmonyMethod(typeof(UiTrace), nameof(actionReleasedPostfix)));
        }

        private static void fail(Exception e) => HookError ??= e.ToString();

        // ---- samples

        private static readonly ConditionalWeakTable<Sample, object> sampleStores = new ConditionalWeakTable<Sample, object>();
        private static readonly FieldInfo channelSampleField = Type.GetType("osu.Framework.Audio.Sample.SampleChannelBass, osu.Framework")!.GetField("sample", BindingFlags.NonPublic | BindingFlags.Instance)
                                                               ?? throw new InvalidOperationException("SampleChannelBass.sample not found");

        private static void sampleStoreGetPostfix(object __instance, Sample? __result)
        {
            if (__result == null) return;

            try { sampleStores.AddOrUpdate(__result, __instance); }
            catch (Exception e) { fail(e); }
        }

        private static void samplePlayPrefix(SampleChannel __instance)
        {
            if (!Enabled) return;

            try
            {
                var sample = (Sample)channelSampleField.GetValue(__instance)!;
                string store = sampleStores.TryGetValue(sample, out object? s) ? StoreLabel(s) : "unknown";

                // Aggregate adjustments of a component = its own value combined (volume, frequency: product; balance: sum) with everything it is bound to.
                // A channel is bound to its sample only a moment after Play (the audio thread does it), so the sample's aggregate is read here and the channel's own value applied by hand.
                double volume = __instance.Volume.Value * sample.AggregateVolume.Value;
                double balance = __instance.Balance.Value + sample.AggregateBalance.Value;
                double frequency = __instance.Frequency.Value * sample.AggregateFrequency.Value;

                add("sample", w =>
                {
                    w.WriteString("name", __instance.Name);
                    w.WriteString("store", store);
                    w.WriteNumber("volume", volume);
                    w.WriteNumber("balance", balance);
                    w.WriteNumber("frequency", frequency);
                    w.WriteBoolean("looping", __instance.Looping);
                    w.WriteNumber("global_volume", GlobalSampleVolume());
                });
            }
            catch (Exception e) { fail(e); }
        }

        // ---- input events

        private static (string kind, bool always)? classify(UIEvent e) => e switch
        {
            HoverEvent => ("hover", true),
            HoverLostEvent => ("hover_lost", true),
            MouseDownEvent => ("mouse_down", false),
            MouseUpEvent => ("mouse_up", true),
            ClickEvent => ("click", false),
            DoubleClickEvent => ("double_click", false),
            DragStartEvent => ("drag_start", false),
            DragEndEvent => ("drag_end", true),
            ScrollEvent => ("scroll", false),
            KeyDownEvent => ("key_down", false),
            KeyUpEvent => ("key_up", true),
            FocusEvent => ("focus", true),
            FocusLostEvent => ("focus_lost", true),
            _ => null,
        };

        private sealed class EventState
        {
            public Entry? Entry;
            public bool Always;
            public bool InTree;
        }

        private static void eventPrefix(Drawable __instance, UIEvent e, out EventState? __state)
        {
            __state = null;
            if (!Enabled) return;

            try
            {
                var c = classify(e);
                if (c == null) return;

                var entry = add("event", w =>
                {
                    w.WriteString("event", c.Value.kind);
                    drawable(w, "drawable", __instance);

                    if (e is MouseEvent me)
                    {
                        w.WritePropertyName("pos");
                        w.WriteStartArray();
                        w.WriteNumberValue((double)me.ScreenSpaceMousePosition.X);
                        w.WriteNumberValue((double)me.ScreenSpaceMousePosition.Y);
                        w.WriteEndArray();
                    }

                    switch (e)
                    {
                        case MouseButtonEvent mb:
                            w.WriteString("button", mb.Button.ToString());
                            break;

                        case KeyboardEvent kb:
                            w.WriteString("key", kb.Key.ToString());
                            if (e is KeyDownEvent kd) w.WriteBoolean("repeat", kd.Repeat);
                            break;

                        case ScrollEvent sc:
                            w.WritePropertyName("delta");
                            w.WriteStartArray();
                            w.WriteNumberValue((double)sc.ScrollDelta.X);
                            w.WriteNumberValue((double)sc.ScrollDelta.Y);
                            w.WriteEndArray();
                            w.WriteBoolean("precise", sc.IsPrecise);
                            break;
                    }
                });

                if (entry != null)
                    __state = new EventState { Entry = entry, Always = c.Value.always, InTree = c.Value.always && PathOf(__instance) != null };
            }
            catch (Exception ex) { fail(ex); }
        }

        private static void eventPostfix(bool __result, EventState? __state)
        {
            if (__state?.Entry == null) return;

            __state.Entry.Handled = __result;

            // an event is kept for the drawable that took it. The events whose handler returns nothing (hover, hover lost, mouse up, key up, focus, ...)
            // are also kept for every drawable of the dumped tree that they reach (those are the ones the screen under test owns), but not for the
            // framework's and the game's own containers around it (global action container, tooltip container, touch mapper, ...).
            if (!__result && !(__state.Always && __state.InTree))
                __state.Entry.Keep = false;
        }

        // ---- key binding actions

        private static void actionPressedPostfix(object __instance, object pressed, bool repeat, Drawable __result)
        {
            if (!Enabled) return;

            try
            {
                add("action", w =>
                {
                    w.WriteString("container", pressed.GetType().Name);
                    w.WriteString("action", pressed.ToString());
                    w.WriteString("phase", "pressed");
                    w.WriteBoolean("repeat", repeat);
                    drawable(w, "handled_by", __result);
                });
            }
            catch (Exception e) { fail(e); }
        }

        private static void actionReleasedPrefix(object __instance, object released, out bool __state)
        {
            __state = false;
            if (!Enabled) return;

            try
            {
                var pressedActions = (IEnumerable)__instance.GetType().GetProperty("PressedActions")!.GetValue(__instance)!;

                foreach (object a in pressedActions)
                    if (a.Equals(released)) { __state = true; break; }
            }
            catch (Exception e) { fail(e); }
        }

        private static void actionReleasedPostfix(object __instance, object released, bool __state)
        {
            if (!Enabled || !__state) return;

            try
            {
                add("action", w =>
                {
                    w.WriteString("container", released.GetType().Name);
                    w.WriteString("action", released.ToString());
                    w.WriteString("phase", "released");
                });
            }
            catch (Exception e) { fail(e); }
        }

        // ---- overlays

        private static readonly ConditionalWeakTable<VisibilityContainer, object> watched = new ConditionalWeakTable<VisibilityContainer, object>();

        private static string? rngLogPath;
        private static int rngDraws;

        private static void trianglesResetPrefix(osu.Game.Graphics.Backgrounds.TrianglesV2 __instance)
        {
            var chain = new List<string>();
            for (Drawable? d = __instance; d != null && chain.Count < 7; d = d.Parent) chain.Add(d.GetType().Name);
            System.IO.File.AppendAllText(rngLogPath!, $"RESET\t{rngDraws}\t{Now():F0}\tw={__instance.DrawWidth:F2}\t{string.Join(" < ", chain)}\n");
        }

        private static void rngPrefix()
        {
            var frames = new System.Diagnostics.StackTrace(2, false).GetFrames().Select(f => f.GetMethod()).Where(m => m != null).Take(5)
                .Select(m => $"{m!.DeclaringType?.Name}.{m.Name}");
            System.IO.File.AppendAllText(rngLogPath!, $"{rngDraws++}\t{Now():F0}\t{string.Join(" < ", frames)}\n");
        }

        private static void visibilityLoaded(VisibilityContainer __instance)
        {
            try
            {
                if (watched.TryGetValue(__instance, out _)) return;
                watched.Add(__instance, new object());

                __instance.State.ValueChanged += s =>
                {
                    if (Enabled) Overlay(__instance, s.NewValue == Visibility.Visible ? "visible" : "hidden");
                };

                // a container that is told to show itself before it has loaded (the pause overlay is shown by Player.Pause() before its own load completes)
                // reacts to that state in this very call chain: this is the moment lazer starts to show it
                if (Enabled && __instance.State.Value == Visibility.Visible)
                    Overlay(__instance, "visible");
            }
            catch (Exception e) { fail(e); }
        }
    }
}
