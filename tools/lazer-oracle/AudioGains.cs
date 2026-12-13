using System;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Audio;
using osu.Framework.Graphics.Containers;
using osu.Game.Configuration;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Objects;
using osu.Game.Rulesets.Osu.UI;
using osu.Game.Rulesets.UI;

namespace LazerOracle
{
    public static partial class OverlaysCommand
    {
        private sealed partial class OverlayGame
        {
            private sealed record GainSettings(double master, double music, double effect, double hitsound);

            private static readonly GainSettings[] gainCases =
            {
                new(0.60, 0.60, 0.60, 0.60),
                new(1, 1, 1, 1),
                new(0, 1, 1, 1),
                new(0.80, 0.60, 0.40, 0.20),
                new(0.80, 0, 0.40, 0.20),
                new(0.80, 0.60, 0, 0.20),
                new(0.80, 0.60, 0.40, 0),
                new(0.80, 0.60, 0.40, 1),
                new(0.43, 0.58, 0.97, 0.82),
            };

            private DrawableOsuRuleset? gainRuleset;
            private IAdjustableAudioComponent? hitStore;
            private readonly AudioAdjustments hitChannel = new AudioAdjustments();

            private void buildGains()
            {
                // Run the pinned DrawableRuleset<T>.load binding on an empty standard map.
                // No beatmap database, actual device or sample playback is involved.
                gainRuleset = new DrawableOsuRuleset(new OsuRuleset(), new OsuBeatmap());
                var type = typeof(DrawableRuleset<OsuHitObject>);
                const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
                type.GetProperty("config", flags)!.SetValue(gainRuleset, LocalConfig);
                type.GetMethod("load", flags)!.Invoke(gainRuleset, new object?[] { null });

                // Skin.RecycleSamples creates the hitsound store directly under the master.
                // The sample channel also receives the drawable's parent audio adjustments
                // (DrawableAudioWrapper.LoadComplete). Let the framework combine both.
                hitStore = (IAdjustableAudioComponent)Audio.GetSampleStore(applyGlobalAdjustments: false);
                hitChannel.BindAdjustments(hitStore);
                hitChannel.BindAdjustments(gainRuleset.Audio);
                rig = new Container();
                Samples = Enumerable.Range(1, gainCases.Length).Select(i => i * 100.0).ToArray();
                RootDescription = "OsuGameBase track and sample stores, Skin hit store and DrawableOsuRuleset gameplay mixer";
            }

            private void captureGains()
            {
                var s = gainCases[sampleIndex];
                Audio.Volume.Value = s.master;
                Audio.VolumeTrack.Value = s.music;
                Audio.VolumeSample.Value = s.effect;
                LocalConfig.SetValue(OsuSetting.HitsoundVolume, s.hitsound);

                var probe = new
                {
                    track = ((IAdjustableAudioComponent)Audio.Tracks).AggregateVolume.Value,
                    effect = ((IAdjustableAudioComponent)Audio.Samples).AggregateVolume.Value,
                    hit_store = hitStore!.AggregateVolume.Value,
                    gameplay = gainRuleset!.Audio.AggregateVolume.Value,
                    hitsound = hitChannel.AggregateVolume.Value,
                };
                Results.Add(JsonSerializer.Serialize(new { time, input = s, probe }));
                if (++sampleIndex >= Samples.Length)
                {
                    gainRuleset.Dispose();
                    Host.Exit();
                }
            }
        }
    }
}
