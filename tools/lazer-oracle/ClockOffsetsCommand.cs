using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Timing;
using osu.Game.Beatmaps;
using osu.Game.Screens.Play;

namespace LazerOracle
{
    // A clock with the same chain as a play. Set only its inputs, no DB, device or game host.
    public static class ClockOffsetsCommand
    {
        public static void Run(string outPath)
        {
            const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
            var rows = new List<object>();
            var platforms = new[]
            {
                ("non-windows", 0d),
                ("windows", FramedBeatmapClock.WINDOWS_BASE_AUDIO_OFFSET),
                ("windows-experimental", FramedBeatmapClock.WINDOWS_BASE_AUDIO_OFFSET + FramedBeatmapClock.WINDOWS_EXPERIMENTAL_AUDIO_OFFSET)
            };

            foreach (var (name, platform) in platforms)
            foreach (double rate in new[] { 0.5, 1, 1.5 })
            foreach (double global in new[] { -500, -7, 0, 6, 500 })
            {
                var source = new StopwatchClock { Rate = rate };
                using var clock = new FramedBeatmapClock(applyOffsets: true, requireDecoupling: false, source);
                T get<T>(string field) => (T)(typeof(FramedBeatmapClock).GetField(field, flags)?.GetValue(clock)
                                             ?? throw new InvalidOperationException($"Missing {field}"));

                var platformClock = get<OffsetCorrectionClock>("platformOffsetClock");
                platformClock.Offset = platform;
                if (name == "non-windows" && !OperatingSystem.IsWindows())
                {
                    // The Windows branch reads an audio device setting. On Linux and macOS the
                    // real platform selection needs no device. Start non-zero to catch a no-op.
                    platformClock.Offset = 123;
                    typeof(FramedBeatmapClock).GetMethod("updatePlatformOffset", flags)!.Invoke(clock, null);
                    if (platformClock.Offset != 0)
                        throw new InvalidOperationException("Unexpected native platform offset.");
                }
                // LoadComplete binds the set's OnlineOffset with reversed sign.
                get<OffsetCorrectionClock>("onlineOffsetClock").Offset = -4;
                get<OffsetCorrectionClock>("userGlobalOffsetClock").Offset = global;
                var final = get<FramedOffsetClock>("userBeatmapOffsetClock");
                final.Offset = 12;
                final.ProcessFrame();
                rows.Add(new
                {
                    platform = name, platform_ms = platformClock.Offset, rate = clock.Rate,
                    global_ms = global, online_ms = 4, beatmap_ms = final.Offset,
                    total_ms = clock.TotalAppliedOffset
                });
            }

            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(outPath))!);
            File.WriteAllText(outPath, JsonSerializer.Serialize(new { schema = 1, lazer_version = LoadedMap.LazerVersion, rows }, new JsonSerializerOptions { WriteIndented = true }) + "\n");
        }
    }
}
