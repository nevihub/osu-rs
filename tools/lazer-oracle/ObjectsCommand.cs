using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using osu.Game.Beatmaps;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Objects.Types;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Objects;
using osu.Game.Rulesets.Scoring;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>objects</c>: what lazer's playable beatmap holds after conversion, mods, defaults and stacking.
    /// Format: reference/golden/SCHEMA.md. Every value is read from a lazer object; nothing is recomputed here.
    /// </summary>
    public static class ObjectsCommand
    {
        public static void Run(string mapPath, string? modsArgument, string outPath)
        {
            LoadedMap map = LoadedMap.Load(mapPath, modsArgument);
            OsuBeatmap beatmap = map.GetPlayable();
            IBeatmapDifficultyInfo difficulty = beatmap.Difficulty;

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("format_version", beatmap.BeatmapVersion.ToString(System.Globalization.CultureInfo.InvariantCulture)),
                ("mods", JsonOut.StrArray(map.ModCodes.Select(c => c.Split(':')[0]))),
                ("difficulty", JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Float("cs", difficulty.CircleSize);
                    w.Float("ar", difficulty.ApproachRate);
                    w.Float("od", difficulty.OverallDifficulty);
                    w.Float("hp", difficulty.DrainRate);
                    w.Double("slider_multiplier", difficulty.SliderMultiplier);
                    w.Double("slider_tick_rate", difficulty.SliderTickRate);
                    w.WriteEndObject();
                })),
            };

            var lines = new List<string>(beatmap.HitObjects.Count);

            for (int i = 0; i < beatmap.HitObjects.Count; i++)
            {
                int index = i;
                OsuHitObject obj = beatmap.HitObjects[i];
                lines.Add(JsonOut.Compact(w => writeObject(w, index, obj)));
            }

            JsonOut.WriteFile(outPath, header, "objects", lines);
            Console.WriteLine($"objects: {lines.Count} objects, mods [{string.Join("+", map.ModCodes)}] -> {outPath}");
        }

        private static void writeObject(Utf8JsonWriter w, int index, OsuHitObject obj)
        {
            string kind = obj switch
            {
                Slider => "slider",
                Spinner => "spinner",
                HitCircle => "circle",
                _ => throw new InvalidOperationException($"object {index}: lazer type {obj.GetType()} has no kind in SCHEMA.md"),
            };

            w.WriteStartObject();
            w.Int("index", index);
            w.WriteString("kind", kind);
            w.Double("start_time", obj.StartTime);
            w.Double("end_time", obj.GetEndTime());
            w.Float("x", obj.Position.X);
            w.Float("y", obj.Position.Y);
            w.Int("stack_height", obj.StackHeight);
            w.Float("stacked_x", obj.StackedPosition.X);
            w.Float("stacked_y", obj.StackedPosition.Y);
            w.Float("scale", obj.Scale);
            w.Double("radius", obj.Radius);
            w.Double("time_preempt", obj.TimePreempt);
            w.Double("time_fade_in", obj.TimeFadeIn);
            w.WriteBoolean("new_combo", obj.NewCombo);
            w.Int("combo_index", obj.ComboIndex);
            w.Int("combo_index_with_offsets", obj.ComboIndexWithOffsets);
            w.Int("index_in_combo", obj.IndexInCurrentCombo);
            w.WriteBoolean("last_in_combo", obj.LastInCombo);

            w.WritePropertyName("hit_windows");

            switch (obj)
            {
                case Spinner:
                    w.WriteNullValue();
                    break;

                case Slider slider:
                    // A slider's own HitWindows are HitWindows.Empty in lazer; the windows that judge it are the head circle's.
                    writeHitWindows(w, slider.HeadCircle?.HitWindows
                                       ?? throw new InvalidOperationException($"object {index}: slider has no head circle"));
                    break;

                default:
                    writeHitWindows(w, obj.HitWindows);
                    break;
            }

            if (obj is Slider s)
            {
                w.WritePropertyName("slider");
                writeSlider(w, index, s);
            }

            if (obj is Spinner spinner)
            {
                w.WritePropertyName("spinner");
                w.WriteStartObject();
                w.Double("duration", spinner.Duration);
                w.Int("spins_required", spinner.SpinsRequired);
                w.Int("maximum_bonus_spins", spinner.MaximumBonusSpins);
                w.Int("spins_required_for_bonus", spinner.SpinsRequiredForBonus);
                w.WriteEndObject();
            }

            w.WriteEndObject();
        }

        private static void writeHitWindows(Utf8JsonWriter w, HitWindows windows)
        {
            w.WriteStartObject();
            w.Double("great", windows.WindowFor(HitResult.Great));
            w.Double("ok", windows.WindowFor(HitResult.Ok));
            w.Double("meh", windows.WindowFor(HitResult.Meh));
            w.Double("miss", windows.WindowFor(HitResult.Miss));
            w.WriteEndObject();
        }

        private static void writeSlider(Utf8JsonWriter w, int index, Slider slider)
        {
            w.WriteStartObject();
            w.Double("distance", slider.Path.Distance);
            w.Double("velocity", slider.Velocity);
            w.Double("tick_distance", slider.TickDistance);
            w.Int("span_count", slider.SpanCount());
            w.Double("span_duration", slider.SpanDuration);
            w.Float("end_x", slider.EndPosition.X);
            w.Float("end_y", slider.EndPosition.Y);
            w.Float("stacked_end_x", slider.StackedEndPosition.X);
            w.Float("stacked_end_y", slider.StackedEndPosition.Y);

            var path = new List<Vector2>();
            slider.Path.GetPathToProgress(path, 0, 1);

            w.WriteStartArray("path");

            foreach (Vector2 p in path)
            {
                w.WriteStartArray();
                w.FloatValue(p.X);
                w.FloatValue(p.Y);
                w.WriteEndArray();
            }

            w.WriteEndArray();

            w.WriteStartArray("position_at");

            for (int i = 0; i <= 20; i++)
            {
                // p is written into the file, so the reader uses the very same double.
                double progress = i / 20.0;
                Vector2 pos = slider.Path.PositionAt(progress);

                w.WriteStartArray();
                w.WriteNumberValue(progress);
                w.FloatValue(pos.X);
                w.FloatValue(pos.Y);
                w.WriteEndArray();
            }

            w.WriteEndArray();

            w.WriteStartArray("nested");

            foreach (HitObject nested in slider.NestedHitObjects)
            {
                string nestedKind;
                int spanIndex;

                switch (nested)
                {
                    case SliderHeadCircle:
                        nestedKind = "head";
                        // SliderHeadCircle stores no span index. The value written is the one lazer's
                        // SliderEventGenerator puts on the head event this object was made from.
                        spanIndex = headEventSpanIndex(index, slider);
                        break;

                    case SliderTick tick:
                        nestedKind = "tick";
                        spanIndex = tick.SpanIndex;
                        break;

                    case SliderRepeat repeat:
                        nestedKind = "repeat";
                        spanIndex = repeat.RepeatIndex;
                        break;

                    case SliderTailCircle tail:
                        nestedKind = "tail";
                        spanIndex = tail.RepeatIndex;
                        break;

                    default:
                        throw new InvalidOperationException($"object {index}: nested lazer type {nested.GetType()} has no kind in SCHEMA.md");
                }

                var osuNested = (OsuHitObject)nested;

                w.WriteStartObject();
                w.WriteString("kind", nestedKind);
                w.Double("time", nested.StartTime);
                w.Float("x", osuNested.Position.X);
                w.Float("y", osuNested.Position.Y);
                w.Int("span_index", spanIndex);
                w.WriteEndObject();
            }

            w.WriteEndArray();
            w.WriteEndObject();
        }

        private static int headEventSpanIndex(int index, Slider slider)
        {
            // lazer: osu.Game.Rulesets.Osu/Objects/Slider.cs CreateNestedHitObjects — same call, same arguments.
            foreach (SliderEventDescriptor e in SliderEventGenerator.Generate(slider.StartTime, slider.SpanDuration, slider.Velocity, slider.TickDistance, slider.Path.Distance, slider.SpanCount()))
            {
                if (e.Type == SliderEventType.Head)
                    return e.SpanIndex;
            }

            throw new InvalidOperationException($"object {index}: SliderEventGenerator produced no head event");
        }
    }
}
