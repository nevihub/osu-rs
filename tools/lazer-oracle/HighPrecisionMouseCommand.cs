using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Input;
using osu.Framework.Input.Handlers.Mouse;
using osu.Framework.Input.StateChanges;
using osu.Framework.Input.StateChanges.Events;
using osu.Framework.Input.States;
using osu.Framework.Platform;
using osu.Game.Beatmaps;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>high-precision-mouse -o out.json</c>: lazers real framework <see cref="MouseHandler"/> (initialised against a
    /// fake ISDLWindow, as in SettingsACommand) driven through the High precision mouse toggle: with
    /// <c>UseRelativeMode</c> on, raw relative deltas arrive scaled by the sensitivity (at 1.00x too) and the cursor
    /// accumulates them, leaving the window unconfined drops relative mode and hands the scaled outside position to
    /// the host cursor; with it off, the window leaves relative mode, mouse auto-capture takes over and absolute
    /// reports move the cursor unscaled. Drained inputs are applied to a real InputState; UserInputManager's
    /// confinement clamp is not exercised (no SDL window exists, raises simulate SDL delivery).
    /// </summary>
    public static class HighPrecisionMouseCommand
    {
        private sealed class MouseProbe : MouseHandler
        {
            public List<IInput> DrainAll()
            {
                var drained = new List<IInput>();
                CollectPendingInputs(drained);
                return drained;
            }
        }

        // A fake ISDLWindow (internal interface) by DispatchProxy: stores the bindables/properties MouseHandler
        // touches and records UpdateMousePosition calls instead of moving any OS cursor.
        private class FakeWindowProxy : DispatchProxy
        {
            public readonly Bindable<bool> IsActiveBindable = new Bindable<bool>(true);
            public readonly Bindable<bool> CursorInWindowBindable = new Bindable<bool>(false);
            public readonly Bindable<CursorState> CursorStateBindable = new Bindable<CursorState>(CursorState.Hidden);
            public bool RelativeMouseModeValue;
            public bool MouseAutoCaptureValue;
            public readonly List<Vector2> Warps = new List<Vector2>();

            private readonly Dictionary<string, Delegate> eventHandlers = new Dictionary<string, Delegate>();

            private Delegate? GetEvent(string name) => eventHandlers.TryGetValue(name, out var d) ? d : null;

            public void RaiseMouseMove(Vector2 position) => (GetEvent("MouseMove") as Action<Vector2>)?.Invoke(position);

            public void RaiseMouseMoveRelative(Vector2 delta) => (GetEvent("MouseMoveRelative") as Action<Vector2>)?.Invoke(delta);

            protected override object? Invoke(MethodInfo? targetMethod, object?[]? args)
            {
                string name = targetMethod!.Name;

                if (name.StartsWith("add_", StringComparison.Ordinal))
                {
                    string ev = name.Substring(4);
                    eventHandlers[ev] = Delegate.Combine(GetEvent(ev), (Delegate)args![0]!);
                    return null;
                }

                if (name.StartsWith("remove_", StringComparison.Ordinal))
                {
                    string ev = name.Substring(7);
                    var remaining = Delegate.Remove(GetEvent(ev), (Delegate)args![0]!);
                    if (remaining == null) eventHandlers.Remove(ev);
                    else eventHandlers[ev] = remaining;
                    return null;
                }

                switch (name)
                {
                    case "get_IsActive": return IsActiveBindable;
                    case "get_CursorInWindow": return CursorInWindowBindable;
                    case "get_CursorStateBindable": return CursorStateBindable;
                    case "get_CursorState": return CursorStateBindable.Value;
                    case "set_CursorState": CursorStateBindable.Value = (CursorState)args![0]!; return null;
                    case "get_RelativeMouseMode": return RelativeMouseModeValue;
                    case "set_RelativeMouseMode": RelativeMouseModeValue = (bool)args![0]!; return null;
                    case "set_MouseAutoCapture": MouseAutoCaptureValue = (bool)args![0]!; return null;
                    case "UpdateMousePosition": Warps.Add((Vector2)args![0]!); return null;
                    case "get_Size":
                    case "get_ClientSize": return new System.Drawing.Size(800, 600);
                    case "get_CapsLockPressed":
                    case "get_KeyboardAttached": return false;
                }

                Type r = targetMethod.ReturnType;
                if (r == typeof(void)) return null;
                if (r == typeof(string)) return "";
                if (r.IsValueType) return Activator.CreateInstance(r);
                if (r.IsGenericType && r.GetGenericTypeDefinition() == typeof(IEnumerable<>))
                {
                    Type elem = r.GetGenericArguments()[0];
                    return Activator.CreateInstance(typeof(List<>).MakeGenericType(elem));
                }
                if (r.Name.StartsWith("Bindable", StringComparison.Ordinal))
                {
                    try { return Activator.CreateInstance(r); } catch { return null; }
                }
                return null;
            }
        }

        private static IWindow CreateFakeWindow(out FakeWindowProxy proxy)
        {
            Type sdlWindow = typeof(MouseHandler).Assembly.GetType("osu.Framework.Platform.ISDLWindow")
                             ?? throw new InvalidOperationException("ISDLWindow type not found in the framework assembly");
            var create = typeof(DispatchProxy).GetMethods(BindingFlags.Public | BindingFlags.Static)
                .Single(m => m.Name == nameof(DispatchProxy.Create) && m.IsGenericMethodDefinition && m.GetGenericArguments().Length == 2);
            object obj = create.MakeGenericMethod(sdlWindow, typeof(FakeWindowProxy)).Invoke(null, null)
                             ?? throw new InvalidOperationException("DispatchProxy.Create returned null");
            proxy = (FakeWindowProxy)obj;
            return (IWindow)obj;
        }

        private sealed class FakeHost : HeadlessGameHost
        {
            private readonly IWindow fakeWindow;

            public FakeHost(IWindow window)
                : base("lazer-oracle-high-precision-" + Guid.NewGuid().ToString("N"), null, false)
            {
                fakeWindow = window;
            }

            protected override IWindow CreateWindow(GraphicsSurfaceType preferredSurface) => fakeWindow;

            public void AttachWindow()
            {
                var field = typeof(GameHost).GetField("<Window>k__BackingField", BindingFlags.Instance | BindingFlags.NonPublic)
                            ?? throw new InvalidOperationException("GameHost.Window backing field not found");
                field.SetValue(this, fakeWindow);
            }
        }

        private sealed class Recorder : IInputStateChangeHandler
        {
            public readonly List<MousePositionChangeEvent> Events = new List<MousePositionChangeEvent>();

            public void HandleInputStateChange(InputStateChangeEvent inputStateChange)
            {
                if (inputStateChange is MousePositionChangeEvent e)
                    Events.Add(e);
            }
        }

        private static void WriteVec(Utf8JsonWriter w, string prefix, Vector2 v)
        {
            w.WriteNumber(prefix + "_x", (double)v.X);
            w.WriteNumber(prefix + "_y", (double)v.Y);
        }

        public static void Run(string outPath)
        {
            IWindow fakeWindow = CreateFakeWindow(out var fake);
            using var host = new FakeHost(fakeWindow);
            host.AttachWindow();

            using var mouse = new MouseProbe();
            var state = new InputState();
            var recorder = new Recorder();

            var handlerField = typeof(MouseHandler);
            object? HandlerField(string name) => handlerField.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic)?.GetValue(mouse);

            int step = 0;
            int warpCursor = 0;
            var stepLines = new List<string>();

            void Snapshot(string action, List<(IInput Input, bool Raised)>? applied = null, bool? initializeResult = null, Vector2? rawDelta = null)
            {
                stepLines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteNumber("step", step++);
                    w.WriteString("action", action);
                    if (initializeResult != null)
                        w.WriteBoolean("initialize_returned", initializeResult.Value);
                    if (rawDelta is Vector2 delta)
                        WriteVec(w, "raw_delta", delta);
                    w.Double("sensitivity", mouse.Sensitivity.Value);
                    w.WriteBoolean("use_relative_mode", mouse.UseRelativeMode.Value);
                    w.WriteBoolean("enabled", mouse.Enabled.Value);
                    w.WriteBoolean("window_relative_mouse_mode", fake.RelativeMouseModeValue);
                    w.WriteBoolean("window_mouse_auto_capture", fake.MouseAutoCaptureValue);
                    w.WriteBoolean("cursor_in_window", fake.CursorInWindowBindable.Value);
                    w.WriteBoolean("window_is_active", fake.IsActiveBindable.Value);
                    w.WriteString("cursor_state", fake.CursorStateBindable.Value.ToString());
                    w.WriteBoolean("handler_absolute_position_received", (bool)HandlerField("absolutePositionReceived")!);
                    w.WriteStartArray("host_cursor_warps_since_previous_step");
                    for (; warpCursor < fake.Warps.Count; warpCursor++)
                    {
                        w.WriteStartObject();
                        WriteVec(w, "warp", fake.Warps[warpCursor]);
                        w.WriteEndObject();
                    }
                    w.WriteEndArray();
                    w.WriteNumber("host_cursor_warps_total", fake.Warps.Count);
                    if (applied != null)
                    {
                        w.WriteStartArray("inputs");
                        foreach ((var input, bool raised) in applied)
                        {
                            w.WriteStartObject();
                            switch (input)
                            {
                                case MousePositionAbsoluteInput a:
                                    w.WriteString("kind", "absolute");
                                    WriteVec(w, "input", a.Position);
                                    break;
                                case MousePositionRelativeInput r:
                                    w.WriteString("kind", "relative");
                                    WriteVec(w, "input_delta", r.Delta);
                                    break;
                                default:
                                    w.WriteString("kind", input.GetType().Name);
                                    break;
                            }
                            w.WriteBoolean("event_raised", raised);
                            w.WriteEndObject();
                        }
                        w.WriteEndArray();
                    }
                    WriteVec(w, "pos", state.Mouse.Position);
                    w.WriteBoolean("is_position_valid", state.Mouse.IsPositionValid);
                    w.WriteEndObject();
                }));
            }

            List<(IInput, bool)> DrainAndApply()
            {
                var result = new List<(IInput, bool)>();
                foreach (var input in mouse.DrainAll())
                {
                    int before = recorder.Events.Count;
                    input.Apply(state, recorder);
                    result.Add((input, recorder.Events.Count > before));
                }
                return result;
            }

            Snapshot("setup_fake_window_before_initialize");
            bool initialized = mouse.Initialize(host);
            Snapshot("initialize", initializeResult: initialized);

            // Absolute seed while the cursor is not yet captured: relative mode cannot engage yet.
            fake.RaiseMouseMove(new Vector2(400, 300));
            Snapshot("mouse_move_absolute_seed", DrainAndApply());

            fake.CursorInWindowBindable.Value = true;
            Snapshot("cursor_enters_window");
            mouse.FeedbackMousePositionChange(new Vector2(400, 300), true);
            Snapshot("feedback_seed_inside_relative_on");

            // High precision on: raw deltas accumulate scaled - at 1.00x, 2.00x and 0.50x.
            var d = new Vector2(10, -5);
            fake.RaiseMouseMoveRelative(d);
            Snapshot("relative_at_sensitivity_1", DrainAndApply(), rawDelta: d);

            mouse.Sensitivity.Value = 2.0;
            Snapshot("set_sensitivity_2");
            fake.RaiseMouseMoveRelative(d);
            Snapshot("relative_at_sensitivity_2_scaled", DrainAndApply(), rawDelta: d);

            mouse.Sensitivity.Value = 0.5;
            Snapshot("set_sensitivity_0.5");
            fake.RaiseMouseMoveRelative(d);
            Snapshot("relative_at_sensitivity_0.5_scaled", DrainAndApply(), rawDelta: d);

            // Unconfined exit: the scaled candidate leaves the window, feedback drops relative mode and
            // hands the outside position to the host cursor.
            var exitDelta = new Vector2(800, 0);
            fake.RaiseMouseMoveRelative(exitDelta);
            Snapshot("relative_exit_candidate_outside", DrainAndApply(), rawDelta: exitDelta);
            mouse.FeedbackMousePositionChange(state.Mouse.Position, true);
            Snapshot("feedback_exit_drops_relative_and_warps_host_cursor");

            fake.RaiseMouseMove(new Vector2(900, 300));
            Snapshot("absolute_outside_unscaled", DrainAndApply());
            mouse.FeedbackMousePositionChange(new Vector2(900, 300), true);
            Snapshot("feedback_outside");

            fake.CursorInWindowBindable.Value = false;
            Snapshot("cursor_leaves_window");
            fake.CursorInWindowBindable.Value = true;
            Snapshot("cursor_reenters_window");
            fake.RaiseMouseMove(new Vector2(400, 300));
            Snapshot("absolute_reseed_inside", DrainAndApply());
            mouse.FeedbackMousePositionChange(new Vector2(400, 300), true);
            Snapshot("feedback_reentry_relative_on");

            var small = new Vector2(5, 5);
            fake.RaiseMouseMoveRelative(small);
            Snapshot("relative_after_reentry", DrainAndApply(), rawDelta: small);

            // High precision off, live: relative mode drops, auto-capture takes over, absolute reports
            // move the cursor exactly (no scaling at sensitivity 0.5 either).
            mouse.UseRelativeMode.Value = false;
            Snapshot("set_use_relative_mode_false_live");
            fake.RaiseMouseMove(new Vector2(100, 100));
            Snapshot("absolute_while_relative_off_1", DrainAndApply());
            fake.RaiseMouseMove(new Vector2(160, 140));
            Snapshot("absolute_while_relative_off_2", DrainAndApply());

            // Back on: relative mode re-engages; at sensitivity 1.00x deltas still travel the relative path.
            mouse.UseRelativeMode.Value = true;
            Snapshot("set_use_relative_mode_true_live");
            mouse.FeedbackMousePositionChange(new Vector2(160, 140), true);
            Snapshot("feedback_after_toggle_on");
            mouse.Sensitivity.Value = 1.0;
            Snapshot("set_sensitivity_1_live");
            var oneX = new Vector2(7, -3);
            fake.RaiseMouseMoveRelative(oneX);
            Snapshot("relative_at_sensitivity_1_after_toggle", DrainAndApply(), rawDelta: oneX);
            fake.RaiseMouseMoveRelative(new Vector2(0, 0));
            Snapshot("relative_zero_delta", DrainAndApply(), rawDelta: new Vector2(0, 0));

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("source", JsonOut.Str("real MouseHandler.Initialize/HandleMouseMove/HandleMouseMoveRelative/FeedbackMousePositionChange (osu.Framework MouseHandler.cs) on a DispatchProxy fake ISDLWindow (800x600, active, cursor Hidden); drained MousePositionAbsoluteInput/MousePositionRelativeInput applied to a real InputState; fake UpdateMousePosition calls recorded as host-cursor warps, no OS cursor moves")),
                ("limits", JsonOut.Str("no SDL window is created; fake raises simulate SDL delivery (UserInputManager confinement clamping is not exercised - with the cursor confined the handler only refuses the exit)")),
                ("width", "800"),
                ("height", "600"),
            };

            JsonOut.WriteFile(outPath, header, "steps", stepLines);
            Console.WriteLine($"high-precision-mouse: {step} steps -> {outPath}");
        }
    }
}
