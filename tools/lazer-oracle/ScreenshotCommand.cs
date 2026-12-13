using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Threading;
using osu.Framework.Graphics.Rendering.Dummy;
using osu.Framework.Platform;
using osu.Framework.Threading;
using osu.Framework.Timing;
using osu.Game.Configuration;
using osu.Game.Graphics;
using SixLabors.ImageSharp;
using SixLabors.ImageSharp.PixelFormats;

namespace LazerOracle
{
    // ScreenshotManager drives the cursor bindable and writes real files with the framework's one-pixel dummy renderer.
    public static class ScreenshotCommand
    {
        public static void Run(string outPath)
        {
            string dir = Path.Combine(Path.GetTempPath(), "osu-screenshots-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            string cwd = Environment.CurrentDirectory;
            string output = Path.GetFullPath(outPath);
            try
            {
                Environment.CurrentDirectory = dir;
                var storage = new NativeStorage(dir);
                using var config = new OsuConfigManager(storage);
                using var host = new HeadlessGameHost("screenshot-probe", realtime: false);
                var draw = new DrawThread(() => { }, host);
                draw.Scheduler.UpdateClock(new StopwatchClock(true));
                typeof(GameHost).GetProperty(nameof(GameHost.DrawThread))!.SetValue(host, draw);
                typeof(GameHost).GetProperty(nameof(GameHost.Renderer))!.SetValue(host, new DummyRenderer());
                var window = typeof(GameHost).GetProperty(nameof(GameHost.Window))!;
                // GameHost.TakeScreenshotAsync only checks Window for null before queuing
                // Renderer.TakeScreenshot. No SDL constructor or method runs. Detach before disposal.
                var placeholder = RuntimeHelpers.GetUninitializedObject(typeof(GameHost).Assembly.GetType("osu.Framework.Platform.SDL3.SDL3DesktopWindow", true)!);
                GC.SuppressFinalize(placeholder);
                window.SetValue(host, placeholder);
                try
                {
                    using var manager = new ScreenshotManager();
                    const BindingFlags fields = BindingFlags.NonPublic | BindingFlags.Instance;
                    var type = typeof(ScreenshotManager);
                    type.GetProperty("host", fields)!.SetValue(manager, host);
                    type.GetProperty("config", fields)!.SetValue(manager, config);
                    type.GetField("storage", fields)!.SetValue(manager, storage);
                    type.GetField("captureMenuCursor", fields)!.SetValue(manager, config.GetBindable<bool>(OsuSetting.ScreenshotCaptureMenuCursor));
                    type.GetField("screenshotFormat", fields)!.SetValue(manager, config.GetBindable<ScreenshotFormat>(OsuSetting.ScreenshotFormat));

                    var changes = new List<bool>();
                    manager.CursorVisibility.ValueChanged += e => changes.Add(e.NewValue);
                    var rows = new List<object>();
                    foreach (var format in new[] { ScreenshotFormat.Jpg, ScreenshotFormat.Png })
                    foreach (bool show in new[] { false, true })
                    {
                        config.SetValue(OsuSetting.ScreenshotFormat, format);
                        config.SetValue(OsuSetting.ScreenshotCaptureMenuCursor, show);
                        changes.Clear();
                        changes.Add(manager.CursorVisibility.Value);
                        var shot = manager.TakeScreenshotAsync(copyToClipboard: false, showNotification: false);
                        var timer = Stopwatch.StartNew();
                        while (!shot.IsCompleted)
                        {
                            if (timer.Elapsed > TimeSpan.FromSeconds(10))
                                throw new TimeoutException("ScreenshotManager did not finish.");
                            draw.Scheduler.Update();
                            Thread.Sleep(1);
                        }
                        string file = shot.GetAwaiter().GetResult() ?? throw new InvalidOperationException("Screenshot was not saved.");
                        string path = storage.GetFullPath(file);
                        using var image = Image.Load<Rgba32>(path);
                        var pixel = image[0, 0];
                        rows.Add(new
                        {
                            format = format.ToString(),
                            show_cursor = show,
                            visibility = changes.ToArray(),
                            extension = Path.GetExtension(file),
                            codec = Image.DetectFormat(path).Name,
                            width = image.Width,
                            height = image.Height,
                            rgba = new int[] { pixel.R, pixel.G, pixel.B, pixel.A },
                        });
                    }
                    var quality = type.GetField("jpeg_quality", BindingFlags.NonPublic | BindingFlags.Static)!.GetRawConstantValue();
                    var result = new { schema = 1, lazer_version = LoadedMap.LazerVersion, jpeg_quality = quality, rows };
                    File.WriteAllText(output, JsonSerializer.Serialize(result, new JsonSerializerOptions { WriteIndented = true }) + "\n");
                }
                finally
                {
                    window.SetValue(host, null);
                }
            }
            finally
            {
                Environment.CurrentDirectory = cwd;
                Directory.Delete(dir, recursive: true);
            }
        }
    }
}
