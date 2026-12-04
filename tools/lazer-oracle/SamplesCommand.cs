using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using osu.Game.Audio;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Objects.Drawables;
using osu.Game.Rulesets.Objects.Legacy;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Objects;
using osu.Game.Rulesets.Osu.Objects.Drawables;

namespace LazerOracle
{
    /// <summary>
    /// <c>samples</c>: which sounds lazer plays for every hit object and nested object of the playable beatmap.
    /// Format: reference/golden/SCHEMA.md ("samples"). The samples and their lookup names are read from lazer's
    /// own objects. The "plays" words say when the sound plays; lazer keeps that in its drawables (not in the
    /// objects), so those words are ported from the source and labelled STRONG in the README.
    /// </summary>
    public static class SamplesCommand
    {
        // "plays" vocabulary (see README, "samples": every word is STRONG, read in the drawables).
        private const string playsClick = "on_hit_at_click";
        private const string playsNever = "never_direct";
        private const string playsTick = "on_tick_hit";
        private const string playsRepeat = "on_repeat_hit";
        private const string playsSliderEnd = "at_slider_end_if_tail_hit";
        private const string playsSliding = "loop_while_tracking";
        private const string playsSpinnerEnd = "on_spinner_hit_at_end";
        private const string playsSpinning = "loop_while_spinning";
        private const string playsSpinBonus = "on_spin_completed";
        private const string playsSpinMax = "on_extra_spin_after_bonus_ticks";

        public static void Run(string mapPath, string? modsArgument, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, modsArgument);
            OsuBeatmap beatmap = map.GetPlayable();

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("format_version", beatmap.BeatmapVersion.ToString(System.Globalization.CultureInfo.InvariantCulture)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
                // lazer: DrawableHitObject.MINIMUM_SAMPLE_VOLUME: every sound the drawables own is played at max(volume, this).
                ("minimum_volume", DrawableHitObject.MINIMUM_SAMPLE_VOLUME.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            };

            var lines = new List<string>(beatmap.HitObjects.Count);

            for (int i = 0; i < beatmap.HitObjects.Count; i++)
            {
                int index = i;
                OsuHitObject obj = beatmap.HitObjects[i];
                lines.Add(JsonOut.Compact(w => writeObject(w, index, obj)));
            }

            JsonOut.WriteFile(outPath, header, "objects", lines);
            Console.WriteLine($"samples: {lines.Count} objects, mods [{string.Join("+", map.ModCodes)}] -> {outPath}");
        }

        private static void writeObject(Utf8JsonWriter w, int index, OsuHitObject obj)
        {
            w.WriteStartObject();
            w.Int("index", index);

            switch (obj)
            {
                case Slider slider:
                    w.WriteString("kind", "slider");
                    writeTimes(w, obj);
                    // The slider's own Samples are never played; the sliding, tick and tail sounds come from them.
                    writeGroup(w, "samples", "plays", slider.Samples, playsNever);

                    w.WriteStartArray("node_samples");

                    foreach (var node in slider.NodeSamples)
                        writeSampleArray(w, node);

                    w.WriteEndArray();

                    w.WritePropertyName("tail");
                    writeObjectGroup(w, slider.TailSamples, playsSliderEnd);

                    w.WritePropertyName("sliding");
                    writeObjectGroup(w, slider.CreateSlidingSamples(), playsSliding);

                    w.WriteStartArray("nested");

                    foreach (HitObject nested in slider.NestedHitObjects)
                    {
                        (string kind, string plays) = nested switch
                        {
                            SliderHeadCircle => ("head", playsClick),
                            SliderTick => ("tick", playsTick),
                            SliderRepeat => ("repeat", playsRepeat),
                            // The tail circle has no samples; DrawableSlider plays TailSamples itself (see "tail").
                            SliderTailCircle => ("tail", playsNever),
                            _ => throw new InvalidOperationException($"object {index}: nested lazer type {nested.GetType()} has no kind in SCHEMA.md"),
                        };

                        writeNested(w, kind, nested, plays);
                    }

                    w.WriteEndArray();
                    break;

                case Spinner spinner:
                    w.WriteString("kind", "spinner");
                    writeTimes(w, obj);
                    writeGroup(w, "samples", "plays", spinner.Samples, playsSpinnerEnd);

                    w.WritePropertyName("spinning");
                    writeObjectGroup(w, spinner.CreateSpinningSamples(), playsSpinning);

                    // lazer: DrawableSpinner.LoadSamples: the sound after the last bonus tick.
                    w.WritePropertyName("bonus_max");
                    writeObjectGroup(w, new HitSampleInfo[] { new DrawableSpinner.SpinnerBonusMaxSampleInfo(spinner.CreateHitSampleInfo()) }, playsSpinMax);

                    w.WriteStartArray("nested");

                    foreach (HitObject nested in spinner.NestedHitObjects)
                    {
                        (string kind, string plays) = nested switch
                        {
                            // SpinnerBonusTick derives from SpinnerTick: test it first.
                            SpinnerBonusTick => ("bonus_tick", playsSpinBonus),
                            SpinnerTick => ("tick", playsNever),
                            _ => throw new InvalidOperationException($"object {index}: nested lazer type {nested.GetType()} has no kind in SCHEMA.md"),
                        };

                        writeNested(w, kind, nested, plays);
                    }

                    w.WriteEndArray();
                    break;

                case HitCircle:
                    w.WriteString("kind", "circle");
                    writeTimes(w, obj);
                    writeGroup(w, "samples", "plays", obj.Samples, playsClick);
                    break;

                default:
                    throw new InvalidOperationException($"object {index}: lazer type {obj.GetType()} has no kind in SCHEMA.md");
            }

            w.WriteEndObject();
        }

        private static void writeTimes(Utf8JsonWriter w, OsuHitObject obj)
        {
            w.Double("start_time", obj.StartTime);
            w.Double("end_time", obj.GetEndTime());
        }

        private static void writeNested(Utf8JsonWriter w, string kind, HitObject nested, string plays)
        {
            w.WriteStartObject();
            w.WriteString("kind", kind);
            w.Double("time", nested.StartTime);
            writeGroup(w, "samples", "plays", nested.Samples, plays);
            w.WriteEndObject();
        }

        /// <summary>{ "plays": ..., "samples": [...] } as a value (used for named groups).</summary>
        private static void writeObjectGroup(Utf8JsonWriter w, IEnumerable<HitSampleInfo> samples, string plays)
        {
            w.WriteStartObject();
            writeGroup(w, "samples", "plays", samples, plays);
            w.WriteEndObject();
        }

        private static void writeGroup(Utf8JsonWriter w, string samplesName, string playsName, IEnumerable<HitSampleInfo> samples, string plays)
        {
            w.WriteString(playsName, plays);
            w.WritePropertyName(samplesName);
            writeSampleArray(w, samples);
        }

        private static void writeSampleArray(Utf8JsonWriter w, IEnumerable<HitSampleInfo> samples)
        {
            w.WriteStartArray();

            foreach (HitSampleInfo s in samples)
                writeSample(w, s);

            w.WriteEndArray();
        }

        private static void writeSample(Utf8JsonWriter w, HitSampleInfo s)
        {
            var legacy = s as ConvertHitObjectParser.LegacyHitSampleInfo;
            var file = s as ConvertHitObjectParser.FileHitSampleInfo;

            w.WriteStartObject();
            w.WriteString("name", s.Name);
            w.WriteString("bank", s.Bank);

            if (s.Suffix == null)
                w.WriteNull("suffix");
            else
                w.WriteString("suffix", s.Suffix);

            w.Int("volume", s.Volume);

            w.WriteStartArray("lookup");

            foreach (string name in s.LookupNames)
                w.WriteStringValue(name);

            w.WriteEndArray();

            // "file": FileHitSampleInfo (a per-object file name), "legacy": LegacyHitSampleInfo, "plain": HitSampleInfo.
            w.WriteString("class", file != null ? "file" : legacy != null ? "legacy" : "plain");

            if (legacy != null)
            {
                w.Int("custom_bank", legacy.CustomSampleBank);
                w.WriteBoolean("layered", legacy.IsLayered);
                w.WriteBoolean("bank_specified", legacy.BankSpecified);
            }
            else
            {
                w.WriteNull("custom_bank");
                w.WriteNull("layered");
                w.WriteNull("bank_specified");
            }

            w.WriteBoolean("editor_auto_bank", s.EditorAutoBank);
            w.WriteBoolean("use_beatmap_samples", s.UseBeatmapSamples);

            if (file != null)
                w.WriteString("filename", file.Filename);
            else
                w.WriteNull("filename");

            w.WriteEndObject();
        }
    }
}
