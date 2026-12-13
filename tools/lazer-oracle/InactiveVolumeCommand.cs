using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Graphics.Transforms;
using osu.Framework.Platform;
using osu.Framework.Timing;
using osu.Game;
using osu.Game.Configuration;
using osu.Game.Localisation;

namespace LazerOracle
{
    /// Drives the game's real focus callback with a manual clock, without creating a host or sound device.
    public static class InactiveVolumeCommand
    {
        public static void Run(string outPath)
        {
            string root = Path.Combine(Path.GetTempPath(), "osu-inactive-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            try
            {
                using var config = new OsuConfigManager(new DesktopStorage(root, null));
                var volume = (BindableDouble)config.GetBindable<double>(OsuSetting.VolumeInactive);
                var clock = new ManualFramedClock { Rate = 1, IsRunning = true };
                // Do not dispose the unhosted game: its shutdown requires services from LoadComplete.
                // This one-shot process creates no host, renderer or audio manager.
                var game = new OsuGame { Clock = clock };
                const BindingFlags any = BindingFlags.Instance | BindingFlags.NonPublic;
                typeof(OsuGameBase).GetProperty("LocalConfig", any)!.SetValue(game, config);
                var change = typeof(OsuGame).GetMethod("updateActiveState", any)!;
                var update = typeof(Transformable).GetMethod("UpdateTransforms", any)!;
                var gain = (BindableDouble)typeof(OsuGame).GetField("inactiveVolumeFade", any)!.GetValue(game)!;
                var samples = new List<object>();
                void step(double time, bool? active = null, double? setting = null)
                {
                    clock.ElapsedFrameTime = time - clock.CurrentTime;
                    clock.CurrentTime = time;
                    update.Invoke(game, null);
                    if (setting.HasValue)
                        volume.Value = setting.Value;
                    if (active.HasValue)
                    {
                        change.Invoke(game, new object[] { active.Value });
                        update.Invoke(game, null);
                    }
                    samples.Add(new { time_ms = time, active, volume = volume.Value, master_factor = gain.Value });
                }

                step(0, true);
                step(100);
                step(200);
                step(400);
                step(500, false);
                step(900);
                step(2500);
                step(4500);
                step(4600, true);
                step(4700);
                step(4800, false, 0);
                step(5800);
                step(6200, true);
                step(6300);
                step(6600);
                step(7000, false, 0.60);
                step(9000);
                step(11000);
                var result = new
                {
                    schema = 1, lazer_version = LoadedMap.LazerVersion, caption = AudioSettingsStrings.MasterVolumeInactive.ToString(),
                    default_value = volume.Default, min = volume.MinValue, max = volume.MaxValue, precision = volume.Precision,
                    samples
                };
                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(outPath))!);
                File.WriteAllText(outPath, JsonSerializer.Serialize(result, new JsonSerializerOptions { WriteIndented = true }) + "\n");
            }
            finally
            {
                Directory.Delete(root, true);
            }
        }
    }
}
