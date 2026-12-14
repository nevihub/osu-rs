using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Platform;

namespace LazerOracle
{
    // display-settings: framework/lazer display and audio-device setting logic driven headless on fixed
    // fake inputs (no SDL window is created: the window objects are uninitialised and only their pure
    // bindable/window-state bookkeeping runs; for the resolution lists the real LayoutSettings is hosted
    // in a headless game host behind a fake IWindow).
    internal static class DisplaySettingsCommand
    {
        private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;

        public static void Run(string output)
        {
            Environment.SetEnvironmentVariable("SDL_VIDEO_DRIVER", "dummy");
            string? sdlInit = null;
            try
            {
                // SDL.SDL3 lives in the SDL3-CS assembly; find SDL_Init on whichever type exposes it.
                Type? initType = Assembly.Load("SDL3-CS").GetType("SDL.SDL3");
                if (initType == null) sdlInit = "SDL_Init type not found";
                else
                {
                    var m = initType.GetMethod("SDL_Init", BindingFlags.Public | BindingFlags.Static)!;
                    var r = m.Invoke(null, new object[] { 0x20u }); // SDL_INIT_VIDEO
                    sdlInit = $"SDL_Init(VIDEO) -> {r}";
                }
            }
            catch (Exception e)
            {
                sdlInit = $"SDL_Init threw {e.GetType().Name}: {e.InnerException?.Message ?? e.Message}";
            }

            var windowModes = WindowModesProbe();
            var exclusive = ExclusiveProbe();
            var layout = LayoutProbe();
            var audioDevices = AudioDevicesProbe();

            File.WriteAllText(output, JsonSerializer.Serialize(new
            {
                schema = 1,
                lazer_version = LoadedMap.LazerVersion,
                sdl_init = sdlInit,
                window_modes = windowModes,
                exclusive_best_mode = exclusive,
                layout_settings = layout,
                audio_devices = audioDevices,
            }, new JsonSerializerOptions { WriteIndented = true }) + "\n");
        }

        private static object UninitialisedWindow(string typeName)
        {
            var t = typeof(GameHost).Assembly.GetType(typeName, true)!;
            var w = RuntimeHelpers.GetUninitializedObject(t);
            GC.SuppressFinalize(w);
            return w;
        }

        private static void SetField(object obj, string name, object? value)
        {
            var f = obj.GetType().GetField(name, Instance) ?? obj.GetType().BaseType!.GetField(name, Instance);
            // walk hierarchy
            for (var t = obj.GetType(); t != null && f == null; t = t.BaseType) f = t.GetField(name, Instance);
            if (f == null) throw new InvalidOperationException($"no field {name} on {obj.GetType()}");
            f.SetValue(obj, value);
        }

        private static object? GetField(object obj, string name)
        {
            for (var t = obj.GetType(); t != null; t = t.BaseType)
            {
                var f = t.GetField(name, Instance);
                if (f != null) return f.GetValue(obj);
            }
            throw new InvalidOperationException($"no field {name} on {obj.GetType()}");
        }

        private static FrameworkConfigManager TempConfig(WindowMode? presetMode)
        {
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-display-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            var config = new FrameworkConfigManager(new NativeStorage(dir));
            if (presetMode.HasValue)
                config.GetBindable<WindowMode>(FrameworkSetting.WindowMode).Value = presetMode.Value;
            return config;
        }

        private static object WindowModesProbe()
        {
            var rows = new List<object>();
            string? error = null;
            try
            {
                // Supported modes and defaults off uninitialised window objects (getters read only RuntimeInfo).
                object desktop = UninitialisedWindow("osu.Framework.Platform.SDL3.SDL3DesktopWindow");
                object mobile = UninitialisedWindow("osu.Framework.Platform.SDL3.SDL3MobileWindow");
                object sdl2Desktop = UninitialisedWindow("osu.Framework.Platform.SDL2.SDL2DesktopWindow");
                var supportedDesktop = ((IWindow)desktop).SupportedWindowModes.Select(m => m.ToString()).ToList();
                var supportedMobile = ((IWindow)mobile).SupportedWindowModes.Select(m => m.ToString()).ToList();
                var supportedSdl2 = ((IWindow)sdl2Desktop).SupportedWindowModes.Select(m => m.ToString()).ToList();
                var defaultDesktop = ((IWindow)desktop).DefaultWindowMode.ToString();
                var defaultMobile = ((IWindow)mobile).DefaultWindowMode.ToString();

                // setupWindowing on an uninitialised desktop window with its bindable fields constructed,
                // against a temp framework config. WindowState's setter only records pendingWindowState,
                // so the WindowMode -> WindowState handler runs without any SDL window.
                var setup = SetupProbeWindow(WindowMode.Windowed);
                TrySetup(setup.Item1, WindowMode.Windowed);
                rows.Add(new
                {
                    step = "setup_windowed",
                    window_mode_after_setup = setup.Item2.Value.ToString(),
                    pending_state_after_setup = GetField(setup.Item1, "pendingWindowState")?.ToString(),
                });

                var win = (IWindow)setup.Item1;
                var modeBindable = win.WindowMode;
                foreach (bool maximised in new[] { false, true })
                {
                    foreach (var mode in new[] { WindowMode.Windowed, WindowMode.Borderless, WindowMode.Fullscreen })
                    {
                        SetField(setup.Item1, "windowMaximised", maximised);
                        SetField(setup.Item1, "pendingWindowState", null);
                        SetField(setup.Item1, "windowState", WindowState.Normal);
                        modeBindable.Value = mode;
                        rows.Add(new
                        {
                            step = "pick",
                            maximised_before = maximised,
                            picked = mode.ToString(),
                            window_mode = modeBindable.Value.ToString(),
                            pending_window_state = GetField(setup.Item1, "pendingWindowState")?.ToString() ?? "(none: unchanged)",
                        });
                    }
                }

                // Unsupported configured mode falls back to the window's default during setup.
                var bad = SetupProbeWindow((WindowMode)99);
                TrySetup(bad.Item1, (WindowMode)99);
                rows.Add(new
                {
                    step = "setup_unsupported_99",
                    window_mode_after_setup = bad.Item2.Value.ToString(),
                    pending_state_after_setup = GetField(bad.Item1, "pendingWindowState")?.ToString(),
                });

                // CycleMode order from Windowed.
                var cyc = SetupProbeWindow(WindowMode.Windowed);
                TrySetup(cyc.Item1, WindowMode.Windowed);
                var cycWin = (IWindow)cyc.Item1;
                var cycle = new List<object>();
                for (int i = 0; i < 4; i++)
                {
                    SetField(cyc.Item1, "pendingWindowState", null);
                    SetField(cyc.Item1, "windowState", WindowState.Normal);
                    SetField(cyc.Item1, "windowMaximised", false);
                    cycWin.CycleMode();
                    cycle.Add(new
                    {
                        window_mode = cycWin.WindowMode.Value.ToString(),
                        pending_window_state = GetField(cyc.Item1, "pendingWindowState")?.ToString() ?? "(none: unchanged)",
                    });
                }
                rows.Add(new { step = "cycle_from_windowed", cycle });

                return new
                {
                    supported_desktop_sdl3 = supportedDesktop,
                    supported_mobile_sdl3 = supportedMobile,
                    supported_desktop_sdl2 = supportedSdl2,
                    default_desktop = defaultDesktop,
                    default_mobile = defaultMobile,
                    rows,
                };
            }
            catch (Exception e)
            {
                error = $"{e.GetType().Name}: {e.InnerException?.Message ?? e.Message} | {(e.InnerException ?? e).StackTrace}";
                return new { error, rows };
            }
        }

        private static (object, Bindable<WindowMode>) SetupProbeWindow(WindowMode preset)
        {
            var window = UninitialisedWindow("osu.Framework.Platform.SDL3.SDL3DesktopWindow");
            // Construct the readonly bindable fields setupWindowing touches, by their declared types.
            foreach (string name in new[]
                     {
                         "minimiseOnFocusLoss", "sizeFullscreen", "sizeWindowed", "windowPositionX", "windowPositionY",
                         "windowDisplayIndexBindable", "currentDisplayMode", "<WindowMode>k__BackingField", "<CurrentDisplayBindable>k__BackingField",
                         "commandScheduler", "EventScheduler",
                     })
            {
                FieldInfo? f = null;
                for (var t = window.GetType(); t != null && f == null; t = t.BaseType) f = t.GetField(name, Instance);
                if (f == null) throw new InvalidOperationException($"no field {name}");
                object? DefaultOf(Type t) => t.IsValueType ? Activator.CreateInstance(t) : null;
                object? value = f.FieldType.Name switch
                {
                    "BindableBool" => Activator.CreateInstance(f.FieldType, new object[] { false }),
                    "BindableDouble" => Activator.CreateInstance(f.FieldType, new object[] { 0.5 }),
                    "BindableSize" => Activator.CreateInstance(f.FieldType, new object[] { new System.Drawing.Size(1366, 768) }),
                    _ when f.FieldType.IsGenericType && f.FieldType.GetGenericTypeDefinition() == typeof(Bindable<>) =>
                        Activator.CreateInstance(f.FieldType, new object[] { DefaultOf(f.FieldType.GetGenericArguments()[0]) }),
                    _ => Activator.CreateInstance(f.FieldType),
                };
                f.SetValue(window, value);
            }
            return (window, ((IWindow)window).WindowMode);
        }

        private static void TrySetup(object window, WindowMode preset)
        {
            using var config = TempConfig(preset);
            MethodInfo? setup = null;
            for (var t = window.GetType(); t != null && setup == null; t = t.BaseType) setup = t.GetMethod("setupWindowing", Instance);
            setup!.Invoke(window, new object[] { config });
        }

        private static MethodInfo FindMethod(Type type, string name, BindingFlags flags)
        {
            for (var t = type; t != null; t = t.BaseType)
            {
                var m = t.GetMethod(name, flags);
                if (m != null) return m;
            }
            throw new InvalidOperationException($"no method {name} on {type}");
        }

        private static object? FieldValue(object obj, string name) => GetField(obj, name);

        private static string SizeStr(object sizeValue)
        {
            var t = sizeValue.GetType();
            return $"{t.GetProperty("Width")!.GetValue(sizeValue)}x{t.GetProperty("Height")!.GetValue(sizeValue)}";
        }

        private static object BindableValue(object? bindable)
        {
            if (bindable == null) return "(null bindable)";
            var v = bindable.GetType().GetProperty("Value")!.GetValue(bindable);
            if (v is System.Drawing.Size sz) return $"{sz.Width}x{sz.Height}";
            return v?.ToString() ?? "(null)";
        }

        // The exclusive-mode pick: framework SDL3Window.getBestFullscreenDisplayMode (the private method
        // UpdateWindowStateAndSize calls for WindowState.Fullscreen) against the SDL dummy driver's own
        // display (SDL_Init(SDL_INIT_VIDEO) with SDL_VIDEO_DRIVER=dummy; no window is created).
        private static object ExclusiveProbe()
        {
            try
            {
                var windowType = typeof(GameHost).Assembly.GetType("osu.Framework.Platform.SDL3.SDL3Window", true)!;
                var getDisplays = FindMethod(windowType, "getSDLDisplays", BindingFlags.NonPublic | BindingFlags.Static);
                var displaysObj = (System.Collections.IEnumerable)getDisplays.Invoke(null, null)!;
                var displays = new List<object>();
                object? firstDisplay = null;
                foreach (var d in displaysObj)
                {
                    firstDisplay ??= d;
                    var modes = new List<object>();
                    foreach (var m in (System.Collections.IEnumerable)d.GetType().GetProperty("DisplayModes")!.GetValue(d)!)
                    {
                        var mt = m.GetType();
                        object MF(string n) => mt.GetField(n)!.GetValue(m)!;
                        modes.Add(new
                        {
                            size = SizeStr(MF("Size")),
                            bits_per_pixel = MF("BitsPerPixel"),
                            refresh_rate = MF("RefreshRate"),
                            format = MF("Format"),
                        });
                    }
                    displays.Add(new
                    {
                        index = d.GetType().GetProperty("Index")!.GetValue(d),
                        name = d.GetType().GetProperty("Name")!.GetValue(d),
                        bounds = RectStr(d.GetType().GetProperty("Bounds")!.GetValue(d)!),
                        usable_bounds = RectStr(d.GetType().GetProperty("UsableBounds")!.GetValue(d)!),
                        modes,
                    });
                }

                var (window, _) = SetupProbeWindow(WindowMode.Windowed);
                TrySetup(window, WindowMode.Windowed);
                var sizeFullscreen = (object)GetField(window, "sizeFullscreen")!;
                var getBest = FindMethod(windowType, "getBestFullscreenDisplayMode", Instance);
                // requestedMode: the framework's current display mode starts at the display's first mode.
                var requested = ((System.Collections.IEnumerable)firstDisplay!.GetType().GetProperty("DisplayModes")!.GetValue(firstDisplay)!).Cast<object>().First();

                var rows = new List<object>();
                foreach (string target in new[] { "9999x9999", "1920x1080", "800x600", "1024x768", "640x480", "2560x1440", "1366x768" })
                {
                    string[] wh = target.Split('x');
                    var sz = new System.Drawing.Size(int.Parse(wh[0]), int.Parse(wh[1]));
                    sizeFullscreen.GetType().GetProperty("Value")!.SetValue(sizeFullscreen, sz);
                    try
                    {
                        var mode = getBest.Invoke(window, new object?[] { firstDisplay, requested })!;
                        var mt = mode.GetType();
                        object F(params string[] names)
                        {
                            foreach (string n in names)
                            {
                                var f = mt.GetField(n);
                                if (f != null) return f.GetValue(mode)!;
                                var p = mt.GetProperty(n);
                                if (p != null) return p.GetValue(mode)!;
                            }
                            throw new InvalidOperationException("no member " + string.Join("/", names) + " on " + mt.FullName + ": " + string.Join(",", mt.GetMembers().Select(m => m.Name)));
                        }
                        rows.Add(new
                        {
                            target,
                            picked = $"{F("w")}x{F("h")}",
                            refresh_rate = F("refresh_rate"),
                            pixelformat = F("pixelformat", "format").ToString(),
                            pixel_density = F("pixel_density"),
                        });
                    }
                    catch (Exception e)
                    {
                        rows.Add(new { target, error = $"{(e.InnerException ?? e).GetType().Name}: {(e.InnerException ?? e).Message} | {(e.InnerException ?? e).StackTrace}" });
                    }
                }
                return new { sdl_dummy_displays = displays, rows };
            }
            catch (Exception e)
            {
                return new { error = $"{(e.InnerException ?? e).GetType().Name}: {(e.InnerException ?? e).Message} | {(e.InnerException ?? e).StackTrace}" };
            }
        }

        private static string RectStr(object r)
        {
            var t = r.GetType();
            return $"{t.GetProperty("X")!.GetValue(r)},{t.GetProperty("Y")!.GetValue(r)},{t.GetProperty("Width")!.GetValue(r)}x{t.GetProperty("Height")!.GetValue(r)}";
        }

        private static DisplayMode FMode(string size, int bpp, float hz, int index)
        {
            string[] wh = size.Split('x');
            return new DisplayMode("RGB32", new System.Drawing.Size(int.Parse(wh[0]), int.Parse(wh[1])), bpp, hz, index);
        }

        private static Display FakeDisplay(int index, string name, string bounds, string usable, params (string, int, float)[] modes)
        {
            System.Drawing.Rectangle Rect(string s)
            {
                var p = s.Split(',');
                var wh = p[2].Split('x');
                return new System.Drawing.Rectangle(int.Parse(p[0]), int.Parse(p[1]), int.Parse(wh[0]), int.Parse(wh[1]));
            }
            return new Display(index, name, Rect(bounds), Rect(usable), modes.Select(m => FMode(m.Item1, m.Item2, m.Item3, index)).ToArray());
        }

        // Flush every drawable scheduler in the subtree: standalone drawables lazily create a Scheduler
        // with a null clock (time 0), so AddOnce work runs on Update().
        private static void FlushSchedulers(object drawable)
        {
            for (int round = 0; round < 4; round++)
            {
                FlushOnce(drawable);
            }
        }

        private static void FlushOnce(object drawable)
        {
            try
            {
                object? scheduler = null;
                for (var t = drawable.GetType(); t != null && scheduler == null; t = t.BaseType)
                {
                    var p = t.GetProperty("Scheduler", Instance);
                    if (p != null) scheduler = p.GetValue(drawable);
                }
                scheduler?.GetType().GetMethod("Update", BindingFlags.Public | BindingFlags.Instance)?.Invoke(scheduler, null);
            }
            catch { }
            foreach (object child in ChildrenOf(drawable)) FlushOnce(child);
        }

        private static List<object> ChildrenOf(object drawable)
        {
            var result = new List<object>();
            for (var t = drawable.GetType(); t != null; t = t.BaseType)
            {
                var f = t.GetField("children", BindingFlags.NonPublic | BindingFlags.Instance);
                if (f != null && f.GetValue(drawable) is System.Collections.IEnumerable list)
                {
                    foreach (var c in list) if (c != null) result.Add(c);
                    break;
                }
            }
            return result;
        }

        // The real LayoutSettings (load + LoadComplete by reflection, standalone: no host run loop, no
        // window) behind an uninitialised SDL3DesktopWindow carrying two fake displays. Its scheduled
        // display-change handler recomputes the resolution lists; picks go through its own bindables.
        private static object LayoutProbe()
        {
            try
            {
                var displayA = FakeDisplay(0, "Fake A", "0,0,1920x1080", "0,0,1920x1040",
                    ("1920x1080", 32, 60f), ("1920x1080", 32, 165f), ("1280x720", 32, 240f), ("800x600", 32, 60f),
                    ("640x480", 32, 60f), ("1920x600", 32, 60f), ("1080x1920", 32, 60f), ("1366x768", 32, 60f),
                    ("1024x768", 32, 75f), ("720x1280", 32, 60f));
                var displayB = FakeDisplay(1, "Fake B", "1920,0,1366x768", "1920,0,1366x728",
                    ("1366x768", 32, 60f), ("1024x768", 32, 60f), ("800x600", 32, 60f), ("640x480", 32, 60f));

                // Fake window: uninitialised SDL3DesktopWindow with its bindable/state fields constructed.
                var (window, _) = SetupProbeWindow(WindowMode.Windowed);
                var windowType = window.GetType();
                void InitField(string name, Func<Type, object?> make)
                {
                    FieldInfo? f = null;
                    for (var t = windowType; t != null && f == null; t = t.BaseType) f = t.GetField(name, Instance);
                    if (f == null) throw new InvalidOperationException($"no field {name}");
                    f.SetValue(window, make(f.FieldType));
                }
                InitField("isActive", t => Activator.CreateInstance(t, new object[] { true }));
                InitField("cursorInWindow", t => Activator.CreateInstance(t, new object[] { false }));
                InitField("<SafeAreaPadding>k__BackingField", t =>
                {
                    Type? arg = null;
                    for (var bt = t; bt != null && arg == null; bt = bt.BaseType)
                        if (bt.IsGenericType) arg = bt.GetGenericArguments()[0];
                    return Activator.CreateInstance(t, new object[] { Activator.CreateInstance(arg!) });
                });
                InitField("BorderSize", t =>
                {
                    var marginType = t.GetGenericArguments()[0];
                    var margin = Activator.CreateInstance(marginType)!;
                    marginType.GetField("Top")!.SetValue(margin, 28f);
                    return Activator.CreateInstance(t, margin);
                });
                InitField("<Displays>k__BackingField", t =>
                {
                    var create = typeof(System.Collections.Immutable.ImmutableArray).GetMethods().First(m => m.Name == "CreateRange" && m.IsGenericMethod);
                    return create.MakeGenericMethod(typeof(Display)).Invoke(null, new object[] { new[] { displayA, displayB } });
                });
                SetField(window, "<CurrentDisplayBindable>k__BackingField", new Bindable<Display>(displayA));
                SetField(window, "windowState", WindowState.Normal);
                SetField(window, "pendingWindowState", null);

                // Fake host: uninitialised HeadlessGameHost whose Window is the fake window object.
                var hostType = typeof(GameHost).Assembly.GetType("osu.Framework.Platform.HeadlessGameHost", true)!;
                var host = RuntimeHelpers.GetUninitializedObject(hostType);
                GC.SuppressFinalize(host);
                SetField(host, "<Window>k__BackingField", window);

                string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-layout-" + Guid.NewGuid().ToString("N"));
                Directory.CreateDirectory(dir);
                var storage = new NativeStorage(dir);
                using var frameworkConfig = new FrameworkConfigManager(storage);
                using var osuConfig = new osu.Game.Configuration.OsuConfigManager(storage);

                var layoutType = typeof(GameHost).Assembly.GetType("osu.Game.Overlays.Settings.Sections.Graphics.LayoutSettings")
                    ?? typeof(osu.Game.OsuGame).Assembly.GetType("osu.Game.Overlays.Settings.Sections.Graphics.LayoutSettings", true)!;
                var layout = Activator.CreateInstance(layoutType, true)!;
                SetField(layout, "<host>k__BackingField", host);

                // layout.load(config, osuConfig, host) then LoadComplete(), by reflection.
                FindMethod(layoutType, "load", Instance).Invoke(layout, new object?[] { frameworkConfig, osuConfig, host });
                // Standalone only: LoadComplete's scaling-visibility transform applies synchronously without
                // a clock and would set Height on the AutoSizeAxes=Y container; in the game it is deferred.
                {
                    var scalingSettings = GetField(layout, "scalingSettings")!;
                    scalingSettings.GetType().GetProperty("AutoSizeAxes")!.SetValue(scalingSettings, osu.Framework.Graphics.Axes.None);
                }
                var loadComplete = layoutType.GetMethod("LoadComplete", Instance | BindingFlags.NonPublic);
                // LoadComplete is protected override on LayoutSettings; GetMethod(NonPublic) on the type finds it.
                loadComplete ??= FindMethod(layoutType, "LoadComplete", Instance);
                loadComplete.Invoke(layout, null);
                FlushSchedulers(layout);

                return LayoutSteps(layout, window, displayA, displayB, frameworkConfig);
            }
            catch (Exception e)
            {
                var ex = e.InnerException ?? e;
                return new { error = $"{ex.GetType().Name}: {ex.Message}", stack = ex.StackTrace };
            }
        }

        private static object SnapshotOf(object layout, object window, string label)
        {
            List<string> Sizes(string field)
            {
                var list = GetField(layout, field)!;
                var result = new List<string>();
                foreach (var s in (System.Collections.IEnumerable)list) result.Add(SizeStr(s));
                return result;
            }
            object? B(string field) => GetField(layout, field);
            string Val(string field) => BindableValue(B(field))?.ToString() ?? "(null)";
            var modeDropdown = GetField(layout, "windowModeDropdown")!;
            var modeCurrent = modeDropdown.GetType().GetProperty("Current")!.GetValue(modeDropdown)!;
            var winResDropdown = GetField(layout, "resolutionWindowedDropdown")!;
            var winResCurrent = winResDropdown.GetType().GetProperty("Current")!.GetValue(winResDropdown)!;
            var displayDropdown = GetField(layout, "displayDropdown")!;
            var displayCurrent = displayDropdown.GetType().GetProperty("Current")!.GetValue(displayDropdown)!;
            var displayVal = displayCurrent.GetType().GetProperty("Value")!.GetValue(displayCurrent) as Display;
            var note = GetField(layout, "windowModeDropdownNote");
            string? noteText = null;
            if (note != null)
            {
                var nv = note.GetType().GetProperty("Value")!.GetValue(note);
                if (nv != null) noteText = nv.GetType().GetProperty("Text")!.GetValue(nv)?.ToString();
            }
            return new
            {
                step = label,
                window_mode = modeCurrent.GetType().GetProperty("Value")!.GetValue(modeCurrent)?.ToString(),
                fullscreen_list = Sizes("resolutionsFullscreen"),
                windowed_list = Sizes("resolutionsWindowed"),
                size_fullscreen = Val("sizeFullscreen"),
                size_windowed_config = Val("sizeWindowed"),
                windowed_resolution = Val("windowedResolution"),
                windowed_position_x = Val("windowedPositionX"),
                windowed_position_y = Val("windowedPositionY"),
                current_display = displayVal == null ? "(null)" : $"{displayVal.Index}:{displayVal.Name}",
                resolution_fullscreen_shown = Val("resolutionFullscreenCanBeShown"),
                resolution_windowed_shown = Val("resolutionWindowedCanBeShown"),
                display_dropdown_shown = Val("displayDropdownCanBeShown"),
                minimise_shown = Val("minimiseOnFocusLossCanBeShown"),
                windowed_dropdown_current = winResCurrent.GetType().GetProperty("Value")!.GetValue(winResCurrent)?.ToString(),
                pending_window_state = GetField(window, "pendingWindowState")?.ToString() ?? "(none)",
                window_mode_note = noteText,
            };
        }

        private static object LayoutSteps(object layout, object window, Display displayA, Display displayB, FrameworkConfigManager frameworkConfig)
        {
            var rows = new List<object>();
            void Snapshot(string label) => rows.Add(SnapshotOf(layout, window, label));
            void SetFieldValue(string field, object? value)
            {
                var b = GetField(layout, field)!;
                b.GetType().GetProperty("Value")!.SetValue(b, value);
            }
            void SetMode(WindowMode mode)
            {
                var dd = GetField(layout, "windowModeDropdown")!;
                var current = dd.GetType().GetProperty("Current")!.GetValue(dd)!;
                // Reset the fake window's pending state so a Windowed->Normal request is observable.
                SetField(window, "pendingWindowState", null);
                current.GetType().GetProperty("Value")!.SetValue(current, mode);
            }
            void SetCurrentDisplay(Display? d)
            {
                var b = (Bindable<Display>)GetField(window, "<CurrentDisplayBindable>k__BackingField")!;
                b.Value = d;
            }

            Snapshot("load_display_a");

            SetMode(WindowMode.Fullscreen);
            FlushSchedulers(layout);
            Snapshot("mode_fullscreen");

            SetFieldValue("sizeFullscreen", new System.Drawing.Size(1920, 1080));
            FlushSchedulers(layout);
            Snapshot("pick_fullscreen_1920x1080");

            SetFieldValue("sizeFullscreen", new System.Drawing.Size(1600, 900));
            FlushSchedulers(layout);
            Snapshot("pick_fullscreen_unoffered_1600x900");

            SetCurrentDisplay(displayB);
            FlushSchedulers(layout);
            Snapshot("switch_display_b");

            SetMode(WindowMode.Windowed);
            FlushSchedulers(layout);
            Snapshot("mode_windowed_on_b");

            // Windowed pick #1 while the fake window is maximised: the handler un-maximises first.
            SetField(window, "windowState", WindowState.Maximised);
            SetFieldValue("windowedResolution", new System.Drawing.Size(1366, 768));
            FlushSchedulers(layout);
            Snapshot("pick_windowed_1366x768_maximised");

            SetFieldValue("windowedResolution", new System.Drawing.Size(2560, 1440));
            FlushSchedulers(layout);
            Snapshot("pick_windowed_2560x1440_clamped");

            SetCurrentDisplay(displayA);
            FlushSchedulers(layout);
            Snapshot("switch_display_a_windowed_pick_unoffered");

            SetMode(WindowMode.Borderless);
            FlushSchedulers(layout);
            Snapshot("mode_borderless");

            SetCurrentDisplay(null);
            FlushSchedulers(layout);
            Snapshot("display_null");

            return new { rows };
        }

        // AudioDevicesSettings.updateItems (lazer's own list building) standalone, behind an
        // uninitialised AudioManager carrying a fixed device-name list and preferred device.
        // No BASS device is touched: the fields updateItems reads are set directly.
        private static object AudioDevicesProbe()
        {
            try
            {
                var gameAsm = typeof(osu.Game.OsuGame).Assembly;
                var sectionType = gameAsm.GetType("osu.Game.Overlays.Settings.Sections.Audio.AudioDevicesSettings", true)!;
                var dropdownType = sectionType.GetNestedType("AudioDeviceDropdown", BindingFlags.NonPublic)!;
                var audioManagerType = typeof(GameHost).Assembly.GetType("osu.Framework.Audio.AudioManager", true)!;
                var generateText = FindMethod(dropdownType, "GenerateItemText", Instance);

                var cases = new (string label, string?[] names, string preferred)[]
                {
                    ("default_with_devices", new string?[] { "Speakers", "Headphones" }, ""),
                    ("named_pick_present", new string?[] { "Speakers", "Headphones" }, "Headphones"),
                    ("unplugged_preferred_stays_listed", new string?[] { "Speakers" }, "Unplugged DAC"),
                    ("no_devices_default", new string?[] { }, ""),
                    ("no_devices_named_preferred", new string?[] { }, "Unplugged DAC"),
                    ("duplicate_names", new string?[] { "Speakers", "Speakers", "Headphones" }, "Speakers"),
                    ("null_name_filtered", new string?[] { "Speakers", null, "Headphones" }, ""),
                };

                var rows = new List<object>();
                foreach (var (label, names, preferred) in cases)
                {
                    var manager = RuntimeHelpers.GetUninitializedObject(audioManagerType);
                    GC.SuppressFinalize(manager);
                    var immutableListType = typeof(System.Collections.Immutable.ImmutableList).GetTypeInfo();
                    var createRange = typeof(System.Collections.Immutable.ImmutableList).GetMethods().First(m => m.Name == "CreateRange" && m.IsGenericMethod);
                    var namesList = createRange.MakeGenericMethod(typeof(string)).Invoke(null, new object[] { names });
                    SetField(manager, "audioDeviceNames", namesList);
                    var audioDevice = new Bindable<string>(preferred);
                    // AudioDevice is a public readonly Bindable<string> field.
                    audioManagerType.GetField("AudioDevice", Instance)!.SetValue(manager, audioDevice);

                    var section = Activator.CreateInstance(sectionType, true)!;
                    SetField(section, "<audio>k__BackingField", manager);
                    FindMethod(sectionType, "load", Instance).Invoke(section, null);
                    FlushSchedulers(section);

                    var dropdown = GetField(section, "dropdown")!;
                    var items = new List<object>();
                    foreach (var item in (System.Collections.IEnumerable)dropdown.GetType().GetProperty("Items")!.GetValue(dropdown)!)
                    {
                        var text = generateText.Invoke(dropdown, new object?[] { item });
                        items.Add(new { value = item?.ToString(), label = text?.ToString() });
                    }
                    var current = dropdown.GetType().GetProperty("Current")!.GetValue(dropdown)!;
                    rows.Add(new
                    {
                        case_label = label,
                        names_in = names.Select(n => n ?? "(null)").ToList(),
                        preferred_in = preferred,
                        items,
                        current_after_load = current.GetType().GetProperty("Value")!.GetValue(current)?.ToString(),
                    });
                }
                return new { rows };
            }
            catch (Exception e)
            {
                var ex = e.InnerException ?? e;
                return new { error = $"{ex.GetType().Name}: {ex.Message}", stack = ex.StackTrace };
            }
        }
    }
}
