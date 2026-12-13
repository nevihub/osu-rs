using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Framework.Threading;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Database;
using osu.Game.Overlays;

namespace LazerOracle
{
    /// Exercise the real MusicController on scratch imports. Run its scheduler
    /// without stepping the host so unrelated UI draws cannot consume the seed.
    internal static class MusicNavigationCommand
    {
        public static string Snapshot(MusicController music, Func<WorkingBeatmap> current,
                                      OsuConfigManager config)
        {
            const BindingFlags instance = BindingFlags.NonPublic | BindingFlags.Instance;
            var scheduler = (Scheduler)typeof(Drawable).GetProperty("Scheduler", instance)!.GetValue(music)!;
            var playlist = (IEnumerable<Live<BeatmapSetInfo>>)typeof(MusicController)
                .GetMethod("getBeatmapSets", instance)!.Invoke(music, new object[] { false })!;
            var order = playlist.Select(x => x.Value.Beatmaps.First().MD5Hash).ToArray();
            int index() => Array.IndexOf(order, current().BeatmapInfo.MD5Hash);
            var steps = new List<object>();
            const int seed = 129;
            UiTreeCommand.SeedFrameworkRng(seed);
            var algorithm = config.Get<RandomSelectAlgorithm>(OsuSetting.RandomSelectAlgorithm);
            var initial = index();

            void step(bool previous, double position = 0)
            {
                int before = index();
                // LoadTrack can replace the stepped preview with a stopwatch-backed TrackVirtual.
                // Freeze it before seeking to hit the exact cutoff.
                music.CurrentTrack.Stop();
                music.CurrentTrack.Seek(position);
                double at = music.CurrentTrack.CurrentTime;
                if (at != position)
                    throw new InvalidOperationException($"Track clock at {at} instead of {position}");
                string result = "None";
                if (previous)
                    music.PreviousTrack(r => result = r.ToString());
                else
                    music.NextTrack(() => result = "Next");

                // The public action and the follow-up SeekTo/Restart are scheduled separately.
                scheduler.Update();
                scheduler.Update();
                steps.Add(new
                {
                    previous,
                    at,
                    algorithm = config.Get<RandomSelectAlgorithm>(OsuSetting.RandomSelectAlgorithm).ToString(),
                    allowed = music.AllowTrackControl.Value,
                    before,
                    result,
                    after = index(),
                    // A track change starts a new stopwatch. Only compare the stopped
                    // clock for a seek or an ignored request.
                    time = result is "None" or "Restart" ? (double?)music.CurrentTrack.CurrentTime : null,
                });
            }

            step(true, 5000);
            step(true, 5001);
            step(false);
            step(false);
            step(true, 4999);
            step(false);
            step(true);
            step(true);
            foreach (char c in "+++-++-+--+++-+++++++")
                step(c == '-');
            music.AllowTrackControl.Value = false;
            step(true, 5000);
            step(false, 2000);
            music.AllowTrackControl.Value = true;
            config.SetValue(OsuSetting.RandomSelectAlgorithm, RandomSelectAlgorithm.Random);
            foreach (char c in "--++++-+++++-++-+")
                step(c == '-');
            config.SetValue(OsuSetting.RandomSelectAlgorithm, RandomSelectAlgorithm.RandomPermutation);
            foreach (char c in "+-++++")
                step(c == '-');
            return JsonOut.Str("music_navigation") + ": " + JsonSerializer.Serialize(new
            {
                seed, order, initial, algorithm = algorithm.ToString(), steps
            });
        }
    }
}
