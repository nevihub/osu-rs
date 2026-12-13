using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Graphics.Rendering.Dummy;
using osu.Framework.Platform;
using osu.Framework.Threading;

namespace LazerOracle
{
    internal static class FrameSyncCommand
    {
        // Supply only the monitor input. The real GameHost sets its own limiters
        // and schedules the change to the framework's no-GPU renderer.
        public static void Run(string output)
        {
            using var host = new HeadlessGameHost();
            // Only CurrentDisplayMode is read. Do not run the SDL constructor
            // (it creates a native window and queries the real display).
            const BindingFlags instance = BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Public;
            var windowType = typeof(GameHost).Assembly.GetType("osu.Framework.Platform.SDL3.SDL3DesktopWindow", true)!;
            var window = System.Runtime.CompilerServices.RuntimeHelpers.GetUninitializedObject(windowType);
            GC.SuppressFinalize(window);
            var display = new Bindable<DisplayMode>();
            windowType.BaseType!.GetField("currentDisplayMode", instance)!.SetValue(window, display);
            var renderer = new DummyRenderer();
            var draw = new DrawThread(() => { }, host);
            var update = new UpdateThread(() => { }, draw);
            var sync = new Bindable<FrameSync>();
            var execution = new Bindable<ExecutionMode>();
            var type = typeof(GameHost);
            void property(string key, object? value) => type.GetProperty(key, instance)!.SetValue(host, value);
            void field(string key, object value) => type.GetField(key, instance)!.SetValue(host, value);
            property("DrawThread", draw);
            property("UpdateThread", update);
            property("Renderer", renderer);
            field("threadRunner", new ThreadRunner(new InputThread()));
            field("executionMode", execution);
            field("frameSyncMode", sync);
            var apply = type.GetMethod("updateFrameSyncMode", instance)!;
            var vsync = typeof(DummyRenderer).GetProperty("VerticalSync", instance)!;
            var rows = new List<object>();
            property("Window", window);
            try
            {
                foreach (var hz in new[] { 0f, 59.94f, 60f, 120f, 144f, 240f, 280f, 360f })
                {
                    display.Value = new DisplayMode(null, new Size(1920, 1080), 32, hz, 0);
                    foreach (var mode in Enum.GetValues<ExecutionMode>())
                    foreach (var limit in Enum.GetValues<FrameSync>())
                    {
                        execution.Value = mode;
                        sync.Value = limit;
                        apply.Invoke(host, null);
                        draw.Scheduler.Update();
                        rows.Add(new
                        {
                            refresh_hz = (double)display.Value.RefreshRate,
                            execution = mode.ToString(), frame_sync = limit.ToString(),
                            draw_hz = host.MaximumDrawHz, update_hz = host.MaximumUpdateHz,
                            vsync = (bool)vsync.GetValue(renderer)!
                        });
                    }
                }
            }
            finally
            {
                property("Window", null);
            }

            File.WriteAllText(output, JsonSerializer.Serialize(new { schema = 1, lazer_version = LoadedMap.LazerVersion, rows },
                new JsonSerializerOptions { WriteIndented = true }) + "\n");
        }
    }
}
