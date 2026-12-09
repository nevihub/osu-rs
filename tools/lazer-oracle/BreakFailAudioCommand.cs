using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using ManagedBass.Fx;
using osu.Framework.Audio;
using osu.Framework.Bindables;
using osu.Framework.Graphics;
using osu.Framework.Platform;
using osu.Framework.Utils;
using osu.Game.Audio.Effects;
using osu.Game.Configuration;
using osu.Game.Rulesets.Osu.UI;
using osu.Game.Screens.Play;

namespace LazerOracle
{
    /// <summary>
    /// <c>break-fail-audio</c>: what lazer does to the sound when a play fails, pauses and is held to retry, read from
    /// lazer's own objects and easing/interpolation code (no host, no wall time): <c>FailAnimationContainer</c>'s
    /// duration, its track frequency and volume bindables, <c>AudioFilter</c>'s initial cutoffs and Q, the
    /// <c>GameplayMenuOverlay</c> transition duration, <c>HotkeyRetryOverlay</c>'s final fill alpha and the default
    /// <c>UIHoldActivationDelay</c>. The series are <see cref="Interpolation.ValueAt(double,double,double,double,double,Easing)"/>
    /// (and the <c>int</c> overload) evaluated exactly as the transforms in <c>FailAnimationContainer.Start</c>,
    /// <c>GameplayMenuOverlay.startPauseLoop/stopPauseLoop</c> and <c>HoldToConfirmContainer.BeginConfirm/AbortConfirm</c>
    /// evaluate them: the tape frequency 1 to 0 linear and the low-pass cutoff OutCubic over the fail duration, the
    /// pause loop's volume InQuint in and OutQuad out over the transition, and the hold progress Out over the hold
    /// delay, held 200 ms after a release then drained InSine over 200 ms (<c>fadeout_delay</c>).
    /// The sample names and play times are not in this file: they are in the hosted traces
    /// (<c>ui/events/esc-fail.json</c>'s <c>Gameplay/Argon/failsound</c>, <c>ui/events/esc-pause.json</c>'s
    /// <c>Gameplay/pause-loop</c>), which the tests read beside this probe.
    /// </summary>
    public static class BreakFailAudioCommand
    {
        private const BindingFlags anyInstance = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
        private const BindingFlags anyStatic = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Static;

        public static void Run(string mapPath, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, null);
            var ruleset = new DrawableOsuRuleset(map.Ruleset, map.GetPlayable(), map.Mods);
            var fail = new FailAnimationContainer(ruleset);

            double duration = (float)typeof(FailAnimationContainer).GetField("duration", anyStatic)!.GetRawConstantValue()!;
            double trackFreqInitial = ((BindableDouble)typeof(FailAnimationContainer).GetField("trackFreq", anyInstance)!.GetValue(fail)!).Value;
            double failVolume = ((BindableDouble)typeof(FailAnimationContainer).GetField("volumeAdjustment", anyInstance)!.GetValue(fail)!).Value;

            // AudioFilter's initial cutoffs and Q, from an uninitialised instance (getInitialCutoff reads only its argument).
            object filterObj = RuntimeHelpers.GetUninitializedObject(typeof(AudioFilter));
            var getInitial = typeof(AudioFilter).GetMethod("getInitialCutoff", anyInstance)!;
            int lowInitial = (int)getInitial.Invoke(filterObj, new object[] { BQFType.LowPass })!;
            int highInitial = (int)getInitial.Invoke(filterObj, new object[] { BQFType.HighPass })!;

            // The BQF parameters a constructed filter carries: fQ is set in the constructor, and a low-pass at its
            // initial cutoff detaches without touching the (null) mixer.
            var realFilter = new AudioFilter(null!, BQFType.LowPass);
            object bqf = typeof(AudioFilter).GetField("filter", anyInstance)!.GetValue(realFilter)!;
            double filterQ = (float)bqf.GetType().GetField("fQ")!.GetValue(bqf)!;

            double transition = (int)typeof(GameplayMenuOverlay).GetField("TRANSITION_DURATION", anyStatic)!.GetRawConstantValue()!;
            double fadeoutDelay = (int)typeof(osu.Game.Graphics.Containers.HoldToConfirmContainer).GetField("fadeout_delay", anyStatic)!.GetRawConstantValue()!;
            double dangerousHold = (double)typeof(osu.Game.Graphics.Containers.HoldToConfirmContainer).GetField("DANGEROUS_HOLD_ACTIVATION_DELAY", anyStatic)!.GetRawConstantValue()!;

            var retry = new HotkeyRetryOverlay();
            double finalFillAlpha = (float)typeof(osu.Game.Overlays.HoldToConfirmOverlay).GetField("finalFillAlpha", anyInstance)!.GetValue(retry)!;

            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-break-fail-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            double holdDelay;
            try
            {
                var config = new OsuConfigManager(new NativeStorage(dir));
                holdDelay = config.Get<double>(OsuSetting.UIHoldActivationDelay);
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch (IOException) { }
            }

            const int highTarget = 300; // FailAnimationContainer.Start: failHighPassFilter.CutoffTo(300)
            const int lowTarget = 300; // FailAnimationContainer.Start: failLowPassFilter.CutoffTo(300, duration, Easing.OutCubic)
            const double releaseHold = 200; // HoldToConfirmContainer.AbortConfirm: Delay(200)

            var lines = new List<string>();

            void Series(string name, IEnumerable<double> times, Func<double, double> value)
            {
                foreach (double t in times)
                {
                    double v = value(t);
                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("name", name);
                        w.Double("t", t);
                        w.Double("value", v);
                        w.WriteEndObject();
                    }));
                }
            }

            static IEnumerable<double> Every(double from, double to, double step)
            {
                for (double t = from; t <= to + 1e-9; t += step) yield return t;
            }

            // A transform holds its end value after it completes, so the probe times are clamped to the transform's span
            // (Interpolation.ValueAt itself extrapolates).
            Series("fail_frequency", Every(0, duration, 100).Append(duration + 100), t => Interpolation.ValueAt(Math.Min(t, duration), trackFreqInitial, 0.0, 0.0, duration, Easing.None));
            Series("fail_lowpass_cutoff", Every(0, duration, 100).Append(duration + 100), t => Interpolation.ValueAt(Math.Min(t, duration), lowInitial, lowTarget, 0.0, duration, Easing.OutCubic));
            Series("pause_loop_volume_in", Every(0, transition, 25), t => Interpolation.ValueAt(t, 0.0, 1.0, 0.0, transition, Easing.InQuint));
            Series("pause_loop_volume_out", Every(0, transition, 25), t => Interpolation.ValueAt(t, 1.0, 0.0, 0.0, transition, Easing.OutQuad));
            Series("retry_progress", Every(0, holdDelay, 25), t => Interpolation.ValueAt(t, 0.0, 1.0, 0.0, holdDelay, Easing.Out));

            double releasedAt = holdDelay / 2;
            double progressAtRelease = Interpolation.ValueAt(releasedAt, 0.0, 1.0, 0.0, holdDelay, Easing.Out);
            Series("retry_progress_after_release", Every(0, releaseHold + fadeoutDelay, 25), dt =>
                dt <= releaseHold
                    ? progressAtRelease
                    : Interpolation.ValueAt(dt, progressAtRelease, 0.0, releaseHold, releaseHold + fadeoutDelay, Easing.InSine));
            Series("retry_audio_volume_after_release", Every(0, releaseHold + fadeoutDelay, 100), dt =>
                1 - (dt <= releaseHold
                    ? progressAtRelease
                    : Interpolation.ValueAt(dt, progressAtRelease, 0.0, releaseHold, releaseHold + fadeoutDelay, Easing.InSine)) * finalFillAlpha);

            // A re-press during the drain: BeginConfirm restarts from the level reached, over holdDelay * (1 - p).
            double drainAt = releaseHold + fadeoutDelay / 2;
            double drainLevel = Interpolation.ValueAt(drainAt, progressAtRelease, 0.0, releaseHold, releaseHold + fadeoutDelay, Easing.InSine);
            Series("retry_progress_repress", Every(0, holdDelay * (1 - drainLevel), 25), dt =>
                Interpolation.ValueAt(dt, drainLevel, 1.0, 0.0, holdDelay * (1 - drainLevel), Easing.Out));

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("duration_ms", JsonOut.Compact(w => w.WriteNumberValue(duration))),
                ("track_freq_initial", JsonOut.Compact(w => w.WriteNumberValue(trackFreqInitial))),
                ("fail_volume", JsonOut.Compact(w => w.WriteNumberValue(failVolume))),
                ("filter_q", JsonOut.Compact(w => w.WriteNumberValue(filterQ))),
                ("lowpass_initial", JsonOut.Compact(w => w.WriteNumberValue(lowInitial))),
                ("lowpass_target", JsonOut.Compact(w => w.WriteNumberValue(lowTarget))),
                ("highpass_initial", JsonOut.Compact(w => w.WriteNumberValue(highInitial))),
                ("highpass_target", JsonOut.Compact(w => w.WriteNumberValue(highTarget))),
                ("max_lowpass_cutoff", JsonOut.Compact(w => w.WriteNumberValue(AudioFilter.MAX_LOWPASS_CUTOFF))),
                ("transition_ms", JsonOut.Compact(w => w.WriteNumberValue(transition))),
                ("hold_delay_default_ms", JsonOut.Compact(w => w.WriteNumberValue(holdDelay))),
                ("dangerous_hold_ms", JsonOut.Compact(w => w.WriteNumberValue(dangerousHold))),
                ("release_hold_ms", JsonOut.Compact(w => w.WriteNumberValue(releaseHold))),
                ("fadeout_delay_ms", JsonOut.Compact(w => w.WriteNumberValue(fadeoutDelay))),
                ("final_fill_alpha", JsonOut.Compact(w => w.WriteNumberValue(finalFillAlpha))),
                ("released_at_ms", JsonOut.Compact(w => w.WriteNumberValue(releasedAt))),
                ("progress_at_release", JsonOut.Compact(w => w.WriteNumberValue(progressAtRelease))),
                ("repress_level", JsonOut.Compact(w => w.WriteNumberValue(drainLevel))),
            };

            JsonOut.WriteFile(outPath, header, "probes", lines);
            Console.WriteLine($"break-fail-audio: {lines.Count} probes -> {outPath}");
        }
    }
}
