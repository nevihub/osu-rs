using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Extensions;
using osu.Framework.Extensions.EnumExtensions;
using osu.Framework.Graphics.Video;
using osu.Framework.Input.Handlers.Mouse;
using osu.Framework.Input.Handlers.Pen;
using osu.Framework.Input.StateChanges;
using osu.Framework.Input.StateChanges.Events;
using osu.Framework.Input.States;
using osu.Framework.Platform;
using osuTK;
using osu.Game.Configuration;
using osu.Game.Input;
using osu.Game.Localisation;
using osu.Game.Overlays.Mods.Input;

namespace LazerOracle
{
    /// <summary>
    /// <c>settings-a -o out.json</c>: the first half of the Settings overlay rows, as lazer's own config managers hold them
    /// (a fresh <see cref="OsuConfigManager"/> and <see cref="FrameworkConfigManager"/> over an empty temp storage, so every
    /// value is the default lazer sets in <c>InitialiseDefaults</c>). One line per control: the caption lazer's section shows,
    /// the control kind (checkbox, slider, dropdown or size), the default, the range and precision for a slider, and for a
    /// dropdown every option with the text lazer's dropdown shows for it (<see cref="ExtensionMethods.GetLocalisableDescription{T}"/>:
    /// the localisable description, else the <c>Description</c> attribute, else the enum name). High precision mouse and cursor
    /// sensitivity are the framework mouse handler's own bindables, the ones lazer's MouseSettings binds. Hardware acceleration
    /// is the VideoSettings check box: on unless the decoder bindable's default is <see cref="HardwareVideoDecoder.None"/>.
    /// The ids are osu-rs's settings-model keys, so its test can join on them.
    /// </summary>
    public static class SettingsACommand
    {
        // Exposes the real MouseHandler move methods (MouseHandler.cs:203-212) without a window:
        // HandleMouseMove enqueues an unscaled MousePositionAbsoluteInput, HandleMouseMoveRelative
        // enqueues MousePositionRelativeInput with Delta = delta * (float)Sensitivity.Value.
        // Initialize(GameHost) is NOT called (it needs an ISDLWindow, see cursor_sensitivity below).
        private sealed class MouseProbe : MouseHandler
        {
            private readonly List<IInput> pending = new List<IInput>();

            public IInput Absolute(Vector2 position)
            {
                HandleMouseMove(position);
                return DrainSingle();
            }

            public IInput Relative(Vector2 delta)
            {
                HandleMouseMoveRelative(delta);
                return DrainSingle();
            }

            private IInput DrainSingle()
            {
                pending.Clear();
                CollectPendingInputs(pending);
                return pending.Single();
            }

            public List<IInput> DrainAll()
            {
                var drained = new List<IInput>();
                CollectPendingInputs(drained);
                return drained;
            }
        }

        // A fake ISDLWindow (internal, ISDLWindow.cs:13) made by DispatchProxy over the framework's own interface type:
        // it only stores the bindables/properties MouseHandler touches and records UpdateMousePosition calls instead of
        // moving any OS cursor. No SDL window is created.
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

            public void RaiseExited() => (GetEvent("Exited") as Action)?.Invoke();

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

        // A headless host that never runs: only its Window (set on the backing field, as SetupRendererAndWindow would)
        // is read, by the real MouseHandler.Initialize.
        private sealed class FakeHost : HeadlessGameHost
        {
            private readonly IWindow fakeWindow;

            public FakeHost(IWindow window)
                : base("lazer-oracle-fakewindow-" + Guid.NewGuid().ToString("N"), null, false)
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

        // Applies one real IInput to a real InputState and writes the step outcome.
        private static void ApplyStep(Utf8JsonWriter w, int index, string kind, IInput input, InputState state, Recorder recorder, double sensitivity, bool useRelativeMode, Vector2? rawDelta = null)
        {
            int before = recorder.Events.Count;
            input.Apply(state, recorder);
            bool raised = recorder.Events.Count > before;

            w.WriteStartObject();
            w.WriteNumber("step", index);
            w.WriteString("kind", kind);
            w.Double("sensitivity", sensitivity);
            w.WriteBoolean("use_relative_mode", useRelativeMode);
            if (rawDelta is Vector2 delta)
                WriteVec(w, "raw_delta", delta);

            switch (input)
            {
                case MousePositionAbsoluteInput a:
                    WriteVec(w, "input", a.Position);
                    break;
                case MousePositionRelativeInput r:
                    WriteVec(w, "input_delta", r.Delta);
                    break;
            }

            w.WriteBoolean("event_raised", raised);

            if (raised)
                WriteVec(w, "last_position", recorder.Events[recorder.Events.Count - 1].LastPosition);

            WriteVec(w, "pos", state.Mouse.Position);
            w.WriteBoolean("is_position_valid", state.Mouse.IsPositionValid);
            w.WriteEndObject();
        }

        // Active hidden unconfined exit/re-entry through the real MouseHandler.Initialize (MouseHandler.cs:74-138) and
        // FeedbackMousePositionChange (140-177), on a DispatchProxy fake ISDLWindow (see FakeWindowProxy): the handler
        // subscribes to the fake's MouseMove/MouseMoveRelative events exactly as Initialize wires SDL events, and the
        // fake's UpdateMousePosition calls are recorded as host-cursor handoffs (no OS cursor is ever moved, no SDL
        // window is created). Window size 800x600, IsActive=true, CursorState=Hidden (not Confined, not Default).
        private static void WriteWindowExitReentry(Utf8JsonWriter w)
        {
            IWindow fakeWindow = CreateFakeWindow(out var fake);
            using var host = new FakeHost(fakeWindow);
            host.AttachWindow();

            using var mouse = new MouseProbe();
            var state = new InputState();
            var recorder = new Recorder();

            var handlerField = typeof(MouseHandler);

            object? HandlerField(string name) =>
                handlerField.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic)?.GetValue(mouse);

            int step = 0;
            int warpCursor = 0;

            void Snapshot(string action, List<(IInput Input, bool Raised)>? applied = null, bool? initializeResult = null, Vector2? rawDelta = null)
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
                w.WriteBoolean("handler_pending_update_relative_mode", (bool)HandlerField("pendingUpdateRelativeMode")!);
                w.WriteBoolean("handler_previous_position_outside_window", (bool)HandlerField("previousPositionOutsideWindow")!);
                var last = (Vector2?)HandlerField("lastPosition");
                w.WriteBoolean("handler_has_last_position", last != null);
                if (last != null)
                    WriteVec(w, "handler_last_position", last.Value);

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

            w.WriteStartObject("window_exit_reentry");
            w.WriteBoolean("exercised", true);
            w.WriteNumber("width", fakeWindow.Size.Width);
            w.WriteNumber("height", fakeWindow.Size.Height);
            w.WriteString("source", "real MouseHandler.Initialize (MouseHandler.cs:74-138) and FeedbackMousePositionChange (140-177) on a DispatchProxy fake ISDLWindow (internal interface reached by reflection); the real handler subscribes to the fake's MouseMove/MouseMoveRelative/Exited events in Initialize, drained inputs are applied to a real InputState, and the fake records UpdateMousePosition (transferLastPositionToHostCursor handoffs) without moving any OS cursor");
            w.WriteString("limits", "no SDL window is created and no physical Windows capture is claimed; fake MouseMove/MouseMoveRelative raises simulate SDL delivery (absolute while relative mode is off, relative deltas only while it is on); UserInputManager clamping and SDL's own RelativeMouseMode delivery are not exercised");
            w.WriteStartArray("steps");

            Snapshot("setup_fake_window_before_initialize");

            bool initialized = mouse.Initialize(host);
            Snapshot("initialize", initializeResult: initialized);

            fake.RaiseMouseMove(new Vector2(400, 300));
            Snapshot("mouse_move_absolute_inside", DrainAndApply());

            fake.CursorInWindowBindable.Value = true;
            Snapshot("cursor_enters_window");

            mouse.FeedbackMousePositionChange(new Vector2(400, 300), true);
            Snapshot("feedback_inside_self");

            mouse.Sensitivity.Value = 2.0;
            Snapshot("set_sensitivity_2");

            var scaledMove = new Vector2(5, -10);
            fake.RaiseMouseMoveRelative(scaledMove);
            Snapshot("mouse_move_relative_scaled", DrainAndApply(), rawDelta: scaledMove);

            mouse.FeedbackMousePositionChange(new Vector2(410, 280), true);
            Snapshot("feedback_after_relative");

            // Exit while relative and unconfined: the first outside feedback position drops relative mode and hands
            // the stored (outside) position to the host cursor (MouseHandler.cs:167-173).
            var exitMove = new Vector2(200, 0);
            fake.RaiseMouseMoveRelative(exitMove);
            Snapshot("mouse_move_relative_outside", DrainAndApply(), rawDelta: exitMove);
            mouse.FeedbackMousePositionChange(state.Mouse.Position, true);
            Snapshot("feedback_exit_outside_unconfined");

            fake.CursorInWindowBindable.Value = false;
            Snapshot("cursor_leaves_window");

            fake.RaiseMouseMove(new Vector2(820, 300));
            Snapshot("mouse_move_absolute_outside_unscaled", DrainAndApply());

            mouse.FeedbackMousePositionChange(new Vector2(820, 300), true);
            Snapshot("feedback_outside_relative_off");

            fake.CursorInWindowBindable.Value = true;
            Snapshot("cursor_reenters_window");

            fake.RaiseMouseMove(new Vector2(400, 300));
            Snapshot("mouse_move_absolute_reseed_inside", DrainAndApply());

            mouse.FeedbackMousePositionChange(new Vector2(400, 300), true);
            Snapshot("feedback_reseed_reenables_relative");

            fake.RaiseMouseMoveRelative(scaledMove);
            Snapshot("next_scaled_relative_after_reentry", DrainAndApply(), rawDelta: scaledMove);

            mouse.FeedbackMousePositionChange(new Vector2(410, 280), true);
            Snapshot("feedback_after_reentry_relative");

            // Feedback from another handler (isSelfFeedback=false) warps the host cursor first (MouseHandler.cs:145-148).
            mouse.FeedbackMousePositionChange(new Vector2(410, 280), false);
            Snapshot("feedback_other_handler_position");

            // Live CursorState gating: losing Hidden drops relative mode and transfers the last position.
            fake.CursorStateBindable.Value = CursorState.Default;
            Snapshot("set_cursor_state_default_live");

            fake.CursorStateBindable.Value = CursorState.Hidden;
            Snapshot("set_cursor_state_hidden_live");

            mouse.FeedbackMousePositionChange(new Vector2(410, 280), true);
            Snapshot("feedback_before_use_relative_toggle");

            // Live UseRelativeMode gating (MouseHandler.cs:100-104): MouseAutoCapture=true and relative mode drops.
            mouse.UseRelativeMode.Value = false;
            Snapshot("set_use_relative_mode_false_live");

            fake.RaiseMouseMove(new Vector2(200, 200));
            Snapshot("mouse_move_absolute_while_relative_off", DrainAndApply());

            mouse.UseRelativeMode.Value = true;
            Snapshot("set_use_relative_mode_true_live");

            var resumedMove = new Vector2(1, 2);
            fake.RaiseMouseMoveRelative(resumedMove);
            Snapshot("scaled_relative_after_use_relative_true", DrainAndApply(), rawDelta: resumedMove);

            mouse.FeedbackMousePositionChange(new Vector2(202, 204), true);
            Snapshot("feedback_final");

            fake.RaiseExited();
            Snapshot("window_exited_while_relative");

            w.WriteEndArray();
            w.WriteEndObject();
        }

        private static string CursorSensitivitySamples() => JsonOut.Compact(w =>
        {
            w.WriteStartObject();
            w.WriteString("source", "real MouseHandler.HandleMouseMoveRelative/HandleMouseMove (MouseHandler.cs:203-212) via a MouseProbe subclass with no window and no Initialize, drained with CollectPendingInputs and applied to a real osu.Framework InputState; scaling is delta * (float)Sensitivity.Value");

            // Bindable ranges, from live handler instances (no Initialize needed for the property initializers).
            {
                using var mouse = new MouseHandler();
                using var pen = new PenHandler();
                w.WriteStartObject("bindable");
                w.Double("default", mouse.Sensitivity.Default);
                w.Double("min", mouse.Sensitivity.MinValue);
                w.Double("max", mouse.Sensitivity.MaxValue);
                w.Double("precision", mouse.Sensitivity.Precision);
                w.WriteBoolean("use_relative_mode_default", mouse.UseRelativeMode.Default);
                w.WriteStartObject("pen_sensitivity");
                w.Double("default", pen.Sensitivity.Default);
                w.Double("min", pen.Sensitivity.MinValue);
                w.Double("max", pen.Sensitivity.MaxValue);
                w.Double("precision", pen.Sensitivity.Precision);
                w.WriteEndObject();
                w.WriteEndObject();
            }

            // Live precision/clamp behaviour of the real BindableDouble.
            {
                using var probe = new MouseHandler();
                w.WriteStartArray("precision_probes");
                foreach (double requested in new[] { 0.05, 0.1, 1.005, 1.015, 1.234, 9.999, 10.0, 10.5 })
                {
                    probe.Sensitivity.Value = requested;
                    w.WriteStartObject();
                    w.Double("requested", requested);
                    w.Double("value", probe.Sensitivity.Value);
                    w.WriteEndObject();
                }
                w.WriteEndArray();
            }

            Vector2[] trajectoryDeltas = { new Vector2(7, -13), new Vector2(-3, 5), new Vector2(0.25f, -0.5f), new Vector2(0, 0), new Vector2(100, 40.5f), new Vector2(-2.5f, 2.5f) };

            // Relative trajectories at 1.00x, 1.01x and 2.00x, each seeded with a real absolute report.
            w.WriteStartArray("trajectories");
            foreach ((string name, double requested) in new[] { ("relative_1.00", 1.0), ("relative_1.01", 1.01), ("relative_2.00", 2.0) })
            {
                using var mouse = new MouseProbe();
                mouse.Sensitivity.Value = requested;
                var state = new InputState();
                var recorder = new Recorder();

                w.WriteStartObject();
                w.WriteString("name", name);
                w.Double("sensitivity_requested", requested);
                w.Double("sensitivity", mouse.Sensitivity.Value);
                w.WriteStartObject("initial_state");
                WriteVec(w, "pos", state.Mouse.Position);
                w.WriteBoolean("is_position_valid", state.Mouse.IsPositionValid);
                w.WriteEndObject();
                w.WriteStartArray("steps");

                int step = 0;
                ApplyStep(w, step++, "absolute", mouse.Absolute(new Vector2(500, 500)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                foreach (var d in trajectoryDeltas)
                    ApplyStep(w, step++, "relative", mouse.Relative(d), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value, rawDelta: d);

                w.WriteEndArray();
                w.WriteEndObject();
            }
            w.WriteEndArray();

            // Live changes mid-trajectory: sensitivity edits, a precision-clamped edit, UseRelativeMode toggles, and Reset().
            {
                using var mouse = new MouseProbe();
                var state = new InputState();
                var recorder = new Recorder();

                w.WriteStartObject("live_change");
                w.WriteStartArray("steps");
                int step = 0;

                void ActionStep(string kind)
                {
                    w.WriteStartObject();
                    w.WriteNumber("step", step++);
                    w.WriteString("kind", kind);
                    w.Double("sensitivity", mouse.Sensitivity.Value);
                    w.WriteBoolean("use_relative_mode", mouse.UseRelativeMode.Value);
                    w.WriteBoolean("enabled", mouse.Enabled.Value);
                    WriteVec(w, "pos", state.Mouse.Position);
                    w.WriteEndObject();
                }

                ApplyStep(w, step++, "absolute", mouse.Absolute(new Vector2(500, 500)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(10, 0)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                mouse.Sensitivity.Value = 1.01;
                ActionStep("set_sensitivity_1.01");
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(10, 0)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(7, -13)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                mouse.Sensitivity.Value = 1.005;
                ActionStep("set_sensitivity_1.005_precision");
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(10, 10)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                mouse.UseRelativeMode.Value = false;
                ActionStep("set_use_relative_mode_false");
                // HandleMouseMoveRelative itself does not consult UseRelativeMode (MouseHandler.cs:209-212);
                // the toggle gates SDL delivery through RelativeMouseMode (exercised by WriteWindowExitReentry).
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(10, 0)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                mouse.UseRelativeMode.Value = true;
                mouse.Sensitivity.Value = 2.0;
                ActionStep("set_use_relative_mode_true_and_sensitivity_2.00");
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(-4, 6)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                mouse.Reset();
                ActionStep("reset");
                ApplyStep(w, step++, "relative", mouse.Relative(new Vector2(10, 0)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);

                w.WriteEndArray();
                w.WriteEndObject();
            }

            // Absolute reports: MouseHandler absolute input is never scaled, including outside any window.
            {
                using var mouse = new MouseProbe();
                mouse.Sensitivity.Value = 2.0;
                var state = new InputState();
                var recorder = new Recorder();

                w.WriteStartObject("absolute");
                w.Double("sensitivity", mouse.Sensitivity.Value);
                w.WriteStartObject("initial_state");
                WriteVec(w, "pos", state.Mouse.Position);
                w.WriteBoolean("is_position_valid", state.Mouse.IsPositionValid);
                w.WriteEndObject();
                w.WriteStartArray("steps");
                int step = 0;
                ApplyStep(w, step++, "relative_before_any_absolute", mouse.Relative(new Vector2(5, 5)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                ApplyStep(w, step++, "absolute", mouse.Absolute(new Vector2(-50, 2000)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                ApplyStep(w, step++, "absolute_repeat_same", mouse.Absolute(new Vector2(-50, 2000)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                ApplyStep(w, step++, "absolute", mouse.Absolute(new Vector2(500, 500)), state, recorder, mouse.Sensitivity.Value, mouse.UseRelativeMode.Value);
                w.WriteEndArray();
                w.WriteEndObject();
            }

            // True pen absolute reports at the InputState level. PenHandler.handlePenMove/applySensitivity are NOT
            // exercised: PenHandler.Initialize requires an SDL3Window (PenHandler.cs:36-39, internal type).
            {
                var state = new InputState();
                var recorder = new Recorder();

                w.WriteStartObject("pen_absolute");
                w.WriteString("source", "real MousePositionAbsoluteInputFromPen.Apply (MousePositionAbsoluteInput.cs:24-36) to a real InputState; the PenHandler sensitivity formula (PenHandler.cs:134-160) is source-only here");
                w.WriteStartArray("steps");
                int step = 0;

                void PenStep(Vector2 position)
                {
                    var input = new MousePositionAbsoluteInputFromPen { DeviceType = TabletPenDeviceType.Indirect, Position = position };
                    int before = recorder.Events.Count;
                    input.Apply(state, recorder);
                    w.WriteStartObject();
                    w.WriteNumber("step", step++);
                    w.WriteString("kind", "pen_absolute");
                    w.WriteString("device_type", input.DeviceType.ToString());
                    WriteVec(w, "input", input.Position);
                    w.WriteBoolean("event_raised", recorder.Events.Count > before);
                    WriteVec(w, "pos", state.Mouse.Position);
                    w.WriteBoolean("is_position_valid", state.Mouse.IsPositionValid);
                    w.WriteEndObject();
                }

                PenStep(new Vector2(300, 200));
                PenStep(new Vector2(300, 200));
                PenStep(new Vector2(-20, 5000));
                PenStep(new Vector2(640, 360));
                w.WriteEndArray();
                w.WriteEndObject();
            }

            WriteWindowExitReentry(w);

            w.WriteEndObject();
        });

        public static void Run(string outPath)
        {
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-settings-a-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                var storage = new NativeStorage(dir);
                var osu = new OsuConfigManager(storage);
                var framework = new FrameworkConfigManager(storage);
                var mouse = new MouseHandler();

                var lines = new List<string>();

                string Bool(string id, string lazer, string caption, bool def) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "checkbox");
                    w.WriteBoolean("default", def);
                    w.WriteEndObject();
                });

                string Slider(string id, string lazer, string caption, string kind, double def, double min, double max, double precision) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "slider");
                    w.WriteString("number_kind", kind);
                    w.Double("default", def);
                    w.Double("min", min);
                    w.Double("max", max);
                    w.Double("precision", precision);
                    w.WriteEndObject();
                });

                string Dropdown<T>(string id, string lazer, string caption, T def) where T : struct, Enum => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "dropdown");
                    w.WriteString("default", def.ToString());
                    w.WriteStartArray("options");
                    foreach (var v in EnumExtensions.GetValuesInOrder<T>())
                    {
                        w.WriteStartObject();
                        w.WriteString("value", v.ToString());
                        w.WriteString("text", v.GetLocalisableDescription().ToString());
                        w.WriteEndObject();
                    }
                    w.WriteEndArray();
                    w.WriteEndObject();
                });

                string Size(string id, string lazer, string caption, System.Drawing.Size def) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "size");
                    w.WriteStartArray("default");
                    w.WriteNumberValue(def.Width);
                    w.WriteNumberValue(def.Height);
                    w.WriteEndArray();
                    w.WriteEndObject();
                });

                bool osuBool(OsuSetting s) => osu.GetBindable<bool>(s).Default;
                double osuDouble(OsuSetting s) => osu.GetBindable<double>(s).Default;
                float osuFloat(OsuSetting s) => osu.GetBindable<float>(s).Default;

                // Graphics > Renderer: Show FPS
                lines.Add(Bool("show_fps", "OsuSetting.ShowFpsDisplay", GraphicsSettingsStrings.ShowFPS.ToString(), osuBool(OsuSetting.ShowFpsDisplay)));
                // Gameplay > Beatmap
                lines.Add(Bool("beatmap_skins", "OsuSetting.BeatmapSkins", SkinSettingsStrings.BeatmapSkins.ToString(), osuBool(OsuSetting.BeatmapSkins)));
                lines.Add(Bool("beatmap_colours", "OsuSetting.BeatmapColours", SkinSettingsStrings.BeatmapColours.ToString(), osuBool(OsuSetting.BeatmapColours)));
                lines.Add(Bool("beatmap_hitsounds", "OsuSetting.BeatmapHitsounds", SkinSettingsStrings.BeatmapHitsounds.ToString(), osuBool(OsuSetting.BeatmapHitsounds)));
                // User Interface > Song Select: Background blur (the check box that turns the blur on)
                lines.Add(Bool("song_select_blur", "OsuSetting.SongSelectBackgroundBlur", GameplaySettingsStrings.BackgroundBlur.ToString(), osuBool(OsuSetting.SongSelectBackgroundBlur)));
                // Gameplay > Background: Background blur (the gameplay slider of the same caption)
                {
                    var b = (osu.Framework.Bindables.BindableDouble)osu.GetBindable<double>(OsuSetting.BlurLevel);
                    lines.Add(Slider("blur", "OsuSetting.BlurLevel", GameplaySettingsStrings.BackgroundBlur.ToString(), "double", b.Default, b.MinValue, b.MaxValue, b.Precision));
                }
                // User Interface > Main Menu: Background source
                lines.Add(Dropdown("background_source", "OsuSetting.MenuBackgroundSource", UserInterfaceStrings.BackgroundSource.ToString(), osu.GetBindable<BackgroundSource>(OsuSetting.MenuBackgroundSource).Default));
                // Gameplay > Input: Disable Windows key during gameplay
                lines.Add(Bool("win_key", "OsuSetting.GameplayDisableWinKey", GameplaySettingsStrings.DisableWinKey.ToString(), osuBool(OsuSetting.GameplayDisableWinKey)));
                // Input > Mouse: Disable clicks during gameplay
                lines.Add(Bool("disable_buttons", "OsuSetting.MouseDisableButtons", MouseSettingsStrings.DisableClicksDuringGameplay.ToString(), osuBool(OsuSetting.MouseDisableButtons)));
                // Input > Mouse: Disable mouse wheel adjusting volume during gameplay
                lines.Add(Bool("mouse_disable_wheel", "OsuSetting.MouseDisableWheel", MouseSettingsStrings.DisableMouseWheelVolumeAdjust.ToString(), osuBool(OsuSetting.MouseDisableWheel)));
                // Input > Mouse: High precision mouse (the mouse handler's relative mode)
                lines.Add(Bool("raw_input", "MouseHandler.UseRelativeMode", MouseSettingsStrings.HighPrecisionMouse.ToString(), mouse.UseRelativeMode.Default));
                // Input > Mouse: Cursor sensitivity (the mouse handler's sensitivity; lazer disables the slider while high precision is off)
                lines.Add(Slider("sensitivity", "MouseHandler.Sensitivity", MouseSettingsStrings.CursorSensitivity.ToString(), "double", mouse.Sensitivity.Default, mouse.Sensitivity.MinValue, mouse.Sensitivity.MaxValue, mouse.Sensitivity.Precision));
                // Input > Mouse: Confine mouse cursor to window
                lines.Add(Dropdown("confine_mouse", "OsuSetting.ConfineMouseMode", MouseSettingsStrings.ConfineMouseMode.ToString(), osu.GetBindable<OsuConfineMouseMode>(OsuSetting.ConfineMouseMode).Default));
                // User Interface > General: Rotate cursor when dragging
                lines.Add(Bool("cursor_rotation", "OsuSetting.CursorRotation", UserInterfaceStrings.CursorRotation.ToString(), osuBool(OsuSetting.CursorRotation)));
                // User Interface > General: Menu cursor size
                {
                    var b = (osu.Framework.Bindables.BindableFloat)osu.GetBindable<float>(OsuSetting.MenuCursorSize);
                    lines.Add(Slider("menu_cursor_size", "OsuSetting.MenuCursorSize", UserInterfaceStrings.MenuCursorSize.ToString(), "float", b.Default, b.MinValue, b.MaxValue, b.Precision));
                }
                // User Interface > Song Select: Mod select hotkey style
                lines.Add(Dropdown("hotkey_style", "OsuSetting.ModSelectHotkeyStyle", UserInterfaceStrings.ModSelectHotkeyStyle.ToString(), osu.GetBindable<ModSelectHotkeyStyle>(OsuSetting.ModSelectHotkeyStyle).Default));
                // User Interface > Song Select: Automatically focus search text box in mod select
                lines.Add(Bool("mod_search_active", "OsuSetting.ModSelectTextSearchStartsActive", UserInterfaceStrings.ModSelectTextSearchStartsActive.ToString(), osuBool(OsuSetting.ModSelectTextSearchStartsActive)));
                // Graphics > Renderer: Frame limiter
                lines.Add(Dropdown("frame_limit", "FrameworkSetting.FrameSync", GraphicsSettingsStrings.FrameLimiter.ToString(), framework.GetBindable<FrameSync>(FrameworkSetting.FrameSync).Default));
                // Graphics > Video Playback: Use hardware acceleration (on unless the decoder default is None)
                {
                    var decoder = framework.GetBindable<HardwareVideoDecoder>(FrameworkSetting.HardwareVideoDecoder).Default;
                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("id", "hw_video");
                        w.WriteString("lazer", "FrameworkSetting.HardwareVideoDecoder");
                        w.WriteString("caption", GraphicsSettingsStrings.UseHardwareAcceleration.ToString());
                        w.WriteString("control", "checkbox");
                        w.WriteBoolean("default", decoder != HardwareVideoDecoder.None);
                        w.WriteString("decoder_default", decoder.ToString());
                        w.WriteEndObject();
                    }));
                }
                // Graphics > Layout: Screen mode
                lines.Add(Dropdown("window_mode", "FrameworkSetting.WindowMode", GraphicsSettingsStrings.ScreenMode.ToString(), framework.GetBindable<WindowMode>(FrameworkSetting.WindowMode).Default));
                // Graphics > Layout: Resolution (the windowed size, and the fullscreen size with its 9999 sentinel for "the display's own")
                {
                    var wdb = framework.GetBindable<System.Drawing.Size>(FrameworkSetting.WindowedSize).Default;
                    var fsb = framework.GetBindable<System.Drawing.Size>(FrameworkSetting.SizeFullscreen).Default;
                    lines.Add(Size("resolution_windowed", "FrameworkSetting.WindowedSize", GraphicsSettingsStrings.Resolution.ToString(), wdb));
                    lines.Add(Size("resolution_fullscreen", "FrameworkSetting.SizeFullscreen", GraphicsSettingsStrings.Resolution.ToString(), fsb));
                }

                var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)), ("cursor_sensitivity", CursorSensitivitySamples()) };
                JsonOut.WriteFile(outPath, header, "settings", lines);
                Console.WriteLine($"settings-a: {lines.Count} lines -> {outPath}");
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch { }
            }
        }
    }
}
