using System;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.CompilerServices;
using osu.Game.Audio.Effects;
using osu.Game.Beatmaps.ControlPoints;
using osu.Game.Beatmaps.Timing;
using osu.Game.Graphics.Containers;
using osu.Game.Overlays;
using osu.Game.Screens.Menu;

namespace LazerOracle
{
    /// <summary>
    /// <c>sound-probe</c>: pure answers behind the menu music and beat sync that no tree dump isolates:
    /// <c>BeatSyncedContainer.MISTIMED_ALLOWANCE</c>, the <c>TimingControlPoint.DEFAULT</c> and
    /// <c>EffectControlPoint.DEFAULT</c> values, <c>ControlPointInfo.TimingPointAt</c>/<c>EffectPointAt</c>
    /// on a fixed set of points (before the first, at each point, after the last, and on an empty info),
    /// the intro screens' themed beatmap hash/file and seeya sample and `IntroCircles.TRACK_START_DELAY`
    /// (read on uninitialised objects: the getters are constants), and the music constants
    /// (`MusicController.DELAY_BEFORE_FADE`, its private restart cutoff, `DuckParameters` defaults,
    /// `AudioFilter.MAX_LOWPASS_CUTOFF`). No host, no wall time: byte-identical on every run.
    /// </summary>
    public static class SoundProbeCommand
    {
        public static void Run(string outPath)
        {
            var lines = new List<string>();

            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "mistimed_allowance");
                w.Double("value", BeatSyncedContainer.MISTIMED_ALLOWANCE);
                w.WriteEndObject();
            }));

            var timingDefault = TimingControlPoint.DEFAULT;
            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "timing_default");
                w.Double("time", timingDefault.Time);
                w.Double("beat_length", timingDefault.BeatLength);
                w.Int("numerator", timingDefault.TimeSignature.Numerator);
                w.WriteBoolean("omit_first_bar_line", timingDefault.OmitFirstBarLine);
                w.Double("default_beat_length", TimingControlPoint.DEFAULT_BEAT_LENGTH);
                w.WriteEndObject();
            }));

            var effectDefault = EffectControlPoint.DEFAULT;
            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "effect_default");
                w.Double("time", effectDefault.Time);
                w.WriteBoolean("kiai", effectDefault.KiaiMode);
                w.Double("scroll_speed", effectDefault.ScrollSpeed);
                w.WriteEndObject();
            }));

            var points = new ControlPointInfo();
            points.Add(1000, new TimingControlPoint { BeatLength = 500, TimeSignature = new TimeSignature(3) });
            points.Add(3000, new TimingControlPoint { BeatLength = 400, TimeSignature = new TimeSignature(4), OmitFirstBarLine = true });
            points.Add(5200, new TimingControlPoint { BeatLength = 30, TimeSignature = new TimeSignature(2) });
            points.Add(0, new EffectControlPoint { KiaiMode = false });
            points.Add(1500, new EffectControlPoint { KiaiMode = true });
            points.Add(2600, new EffectControlPoint { KiaiMode = false });
            points.Add(3400, new EffectControlPoint { KiaiMode = true });
            points.Add(6000, new EffectControlPoint { KiaiMode = false });

            var empty = new ControlPointInfo();
            foreach (double t in new[] { -1000.0, 0, 999, 1000, 1001, 2999, 3000, 5199, 5200, 99999 })
            {
                var timing = points.TimingPointAt(t);
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "timing_at");
                    w.Double("time", t);
                    w.Double("point_time", timing.Time);
                    w.Double("beat_length", timing.BeatLength);
                    w.Int("numerator", timing.TimeSignature.Numerator);
                    w.WriteBoolean("omit_first_bar_line", timing.OmitFirstBarLine);
                    w.WriteEndObject();
                }));
            }

            foreach (double t in new[] { -1000.0, 0, 1499, 1500, 2599, 2600, 3400, 6000, 99999 })
            {
                var effect = points.EffectPointAt(t);
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "effect_at");
                    w.Double("time", t);
                    w.Double("point_time", effect.Time);
                    w.WriteBoolean("kiai", effect.KiaiMode);
                    w.WriteEndObject();
                }));
            }

            foreach (double t in new[] { 0.0, 5000 })
            {
                var timing = empty.TimingPointAt(t);
                var effect = empty.EffectPointAt(t);
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "empty_at");
                    w.Double("time", t);
                    w.Double("timing_time", timing.Time);
                    w.Double("beat_length", timing.BeatLength);
                    w.Int("numerator", timing.TimeSignature.Numerator);
                    w.WriteBoolean("omit_first_bar_line", timing.OmitFirstBarLine);
                    w.Double("effect_time", effect.Time);
                    w.WriteBoolean("kiai", effect.KiaiMode);
                    w.WriteEndObject();
                }));
            }

            foreach ((string label, Type introType) in new[]
                     {
                         ("circles", typeof(IntroCircles)),
                         ("welcome", typeof(IntroWelcome)),
                         ("triangles", typeof(IntroTriangles)),
                     })
            {
                object intro = RuntimeHelpers.GetUninitializedObject(introType);
                const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
                string hash = (string)introType.GetProperty("BeatmapHash", any)!.GetValue(intro)!;
                string file = (string)introType.GetProperty("BeatmapFile", any)!.GetValue(intro)!;
                string seeya = (string)introType.GetProperty("SeeyaSampleName", any)!.GetValue(intro)!;
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "intro");
                    w.WriteString("kind", label);
                    w.WriteString("beatmap_hash", hash);
                    w.WriteString("beatmap_file", file);
                    w.WriteString("seeya_sample", seeya);
                    w.WriteEndObject();
                }));
            }

            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "track_start_delay");
                w.Double("value", (double)typeof(IntroCircles).GetField("TRACK_START_DELAY", BindingFlags.Public | BindingFlags.Static)!.GetRawConstantValue()!);
                w.WriteEndObject();
            }));

            double restartCutoff = (double)typeof(MusicController).GetField("restart_cutoff_point", BindingFlags.NonPublic | BindingFlags.Static)!.GetRawConstantValue()!;
            var duck = new DuckParameters();
            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", "music_constants");
                w.Double("delay_before_fade", MusicController.DELAY_BEFORE_FADE);
                w.Double("restart_cutoff", restartCutoff);
                w.Int("max_lowpass_cutoff", AudioFilter.MAX_LOWPASS_CUTOFF);
                w.Double("duck_duration", duck.DuckDuration);
                w.Double("duck_volume_to", duck.DuckVolumeTo);
                w.Int("duck_cutoff_to", duck.DuckCutoffTo);
                w.WriteString("duck_easing", duck.DuckEasing.ToString());
                w.Double("restore_duration", duck.RestoreDuration);
                w.WriteString("restore_easing", duck.RestoreEasing.ToString());
                w.WriteEndObject();
            }));

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
            };

            JsonOut.WriteFile(outPath, header, "probes", lines);
            Console.WriteLine($"sound-probe: {lines.Count} probes -> {outPath}");
        }
    }
}
