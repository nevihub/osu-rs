using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using osu.Framework.Bindables;
using osu.Framework.Utils;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Scoring;
using osu.Game.Screens.Play.PlayerSettings;

namespace LazerOracle
{
    /// <summary>
    /// <c>auto-offset</c>: what lazer's "Adjust beatmap offset automatically"
    /// (<c>OsuSetting.AutomaticallyAdjustBeatmapOffset</c>) does with a finished play.
    ///
    /// The maths is lazer's own: the median hit error and unstable rate come from
    /// <see cref="HitEventExtensions.CalculateMedianHitError"/> /
    /// <see cref="HitEventExtensions.CalculateUnstableRate()"/>, the suggested offset from
    /// <c>BeatmapOffsetControl.computeSuggestedOffset</c> (private static, called by reflection,
    /// as in <see cref="ClockOffsetsCommand"/>), and the applied value from a real
    /// <see cref="BindableDouble"/> with <c>BeatmapOffsetControl.Current</c>'s range (-50..50)
    /// and precision (0.1), so the clamping and rounding are the framework's.
    ///
    /// The harness around them mirrors <c>BeatmapOffsetControl.scoreChanged</c> /
    /// <c>applySuggestedOffset</c> (osu.Game/Screens/Play/PlayerSettings/BeatmapOffsetControl.cs):
    /// no median or no unstable rate, or fewer than 50 events that affect unstable rate, leaves the
    /// offset alone and suggests nothing; the auto-apply runs only with the setting on; applying
    /// marks the score applied (<c>lastAppliedScore</c>), so the same score on a later loader is
    /// ignored. The beatmap/mod checks of <c>scoreChanged</c> are the caller's (the cases here are
    /// all of the loaded beatmap with timed-input mods).
    ///
    /// Each case feeds fixed hit events (the Rust test builds the same ones):
    /// <c>tight</c>: <c>mean + ((k % 5) - 2)</c> for k = 0..count-1, result by |offset|
    /// (Great under 25, Ok under 50, else Meh), gameplay rate 1;
    /// <c>spread</c>: offsets -50..0 step 1 (the high-unstable-rate case of lazers
    /// TestSceneBeatmapOffsetControl.TestAutomaticAdjustmentWithUnstableRate), all Great;
    /// <c>untimed</c>: the tight events on objects with <see cref="HitWindows.Empty"/>.
    /// Output per case: the fed count, the offset in force, the setting, the timed-event count,
    /// median, unstable rate, the raw suggested offset (null when the gate fails), the applied
    /// offset, whether it changed by more than the bindable precision's half, and for the
    /// repeat case the offset after the same score is presented again following a manual move.
    /// </summary>
    public static class AutoOffsetCommand
    {
        private static HitResult resultFor(double offset)
            => Math.Abs(offset) < 25 ? HitResult.Great : Math.Abs(offset) < 50 ? HitResult.Ok : HitResult.Meh;

        private static List<HitEvent> tight(double mean, int count, bool timed = true)
        {
            var events = new List<HitEvent>();
            for (int k = 0; k < count; k++)
            {
                double offset = mean + ((k % 5) - 2);
                var obj = new HitObject();
                if (!timed)
                    obj.HitWindows = HitWindows.Empty;
                events.Add(new HitEvent(offset, 1.0, resultFor(offset), obj, null, null));
            }

            return events;
        }

        private static List<HitEvent> spread()
        {
            var events = new List<HitEvent>();
            for (int t = -50; t <= 0; t++)
                events.Add(new HitEvent(t, 1.0, HitResult.Great, new HitObject(), null, null));
            return events;
        }

        public static void Run(string outPath)
        {
            var computeSuggested = typeof(BeatmapOffsetControl).GetMethod("computeSuggestedOffset", BindingFlags.NonPublic | BindingFlags.Static)
                                   ?? throw new InvalidOperationException("BeatmapOffsetControl.computeSuggestedOffset not found");

            double suggested(double median, double unstableRate, double current)
                => (double)computeSuggested.Invoke(null, new object[] { median, unstableRate, current })!;

            // One bindable per case, with Current's own range and precision.
            BindableDouble currentBindable(double value)
            {
                var b = new BindableDouble { MinValue = -50, MaxValue = 50, Precision = 0.1 };
                b.Value = value;
                return b;
            }

            var appliedScores = new HashSet<string>();
            var lines = new List<string>();

            void Case(string name, List<HitEvent> events, double current, bool auto, string? repeatManual = null)
            {
                double? median = events.CalculateMedianHitError();
                double? unstableRate = events.CalculateUnstableRate()?.Result;
                int timed = events.Count(HitEventExtensions.AffectsUnstableRate);

                double? rawSuggested = null;
                double applied = current;
                bool changed = false;
                double? afterRepeat = null;

                bool gatePasses = median.HasValue && unstableRate.HasValue && timed >= 50;
                if (gatePasses && !appliedScores.Contains(name))
                {
                    rawSuggested = suggested(median!.Value, unstableRate!.Value, current);
                    if (auto)
                    {
                        var bindable = currentBindable(current);
                        bindable.Value = rawSuggested.Value;
                        applied = bindable.Value;
                        changed = !Precision.AlmostEquals(applied, current, bindable.Precision / 2);
                        // applySuggestedOffset: lastAppliedScore.Value = lastValidScore
                        appliedScores.Add(name);
                    }
                }

                if (repeatManual != null)
                {
                    // The same score presented again (a later loader) after the player moved the
                    // offset by hand: scoreChanged returns at once (the score is the applied one).
                    double manual = double.Parse(repeatManual, System.Globalization.CultureInfo.InvariantCulture);
                    afterRepeat = appliedScores.Contains(name) ? manual : applied;
                }

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", name);
                    w.Int("events", events.Count);
                    w.Double("current_ms", current);
                    w.WriteBoolean("auto_adjust", auto);
                    w.Int("timed_events", timed);
                    if (median.HasValue) w.Double("median_ms", median.Value); else w.WriteNull("median_ms");
                    if (unstableRate.HasValue) w.Double("unstable_rate", unstableRate.Value); else w.WriteNull("unstable_rate");
                    if (rawSuggested.HasValue) w.Double("suggested_ms", rawSuggested.Value); else w.WriteNull("suggested_ms");
                    w.Double("applied_ms", applied);
                    w.WriteBoolean("changed", changed);
                    if (afterRepeat.HasValue) w.Double("applied_after_repeat_ms", afterRepeat.Value); else w.WriteNull("applied_after_repeat_ms");
                    w.WriteEndObject();
                }));
            }

            Case("tight-negative", tight(-4.5, 200), 0, true);
            Case("tight-late-nonzero", tight(18, 200), -2, true);
            Case("high-ur-spread", spread(), 0, true);
            Case("auto-off", tight(-12, 200), 3, false);
            Case("too-few", tight(10, 49), 5, true);
            Case("untimed", tight(30, 60, timed: false), -7, true);
            Case("clamp-low", tight(80, 200), 10, true);
            Case("already-applied", tight(-9, 200), 0, true, repeatManual: "1.0");

            var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)) };
            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"auto-offset: {lines.Count} cases -> {outPath}");
        }
    }
}
