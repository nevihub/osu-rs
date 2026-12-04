using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using osu.Game.Beatmaps;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu.Scoring;
using osu.Game.Rulesets.Scoring;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// What lazer's score and health processors settled on before the first note (their ApplyBeatmap simulation), for the `judge` file.
    /// Private fields are read by reflection; the values are lazer's own.
    /// </summary>
    internal static class Setup
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;

        private static T field<T>(object o, Type declaring, string name)
            => (T)(declaring.GetField(name, any) ?? throw new InvalidOperationException($"{declaring.Name}.{name} not found")).GetValue(o)!;

        public static string Score(ScoreProcessor sp) => JsonOut.Compact(w =>
        {
            w.WriteStartObject();
            w.Double("multiplier", field<double>(sp, typeof(ScoreProcessor), "scoreMultiplier"));
            w.Double("maximum_base_score", field<double>(sp, typeof(ScoreProcessor), "maximumBaseScore"));
            w.Int("maximum_accuracy_judgement_count", field<int>(sp, typeof(ScoreProcessor), "maximumAccuracyJudgementCount"));
            w.Double("maximum_combo_portion", field<double>(sp, typeof(ScoreProcessor), "maximumComboPortion"));
            w.WriteNumber("maximum_total_score", sp.MaximumTotalScore);
            w.Int("maximum_combo", sp.MaximumCombo);
            w.WriteEndObject();
        });

        /// <summary>An OsuHealthProcessor that keeps the health increases its drain-rate search ran over (lazer clears them right after).</summary>
        private sealed class ProbeHealthProcessor : OsuHealthProcessor
        {
            public readonly List<(double time, double amount)> Increases = new List<(double, double)>();

            public ProbeHealthProcessor(double drainStartTime)
                : base(drainStartTime)
            {
            }

            protected override double ComputeDrainRate()
            {
                var list = (IEnumerable)field<object>(this, typeof(DrainingHealthProcessor), "healthIncreases");

                foreach (object item in list)
                {
                    Type t = item.GetType();
                    Increases.Add(((double)t.GetProperty("Time")!.GetValue(item)!, (double)t.GetProperty("Amount")!.GetValue(item)!));
                }

                return base.ComputeDrainRate();
            }
        }

        public static string Health(HealthProcessor hp, IBeatmap beatmap)
        {
            var draining = (DrainingHealthProcessor)hp;
            double drainStart = beatmap.HitObjects[0].StartTime;

            if (field<double>(hp, typeof(DrainingHealthProcessor), "DrainStartTime") != drainStart)
                throw new InvalidOperationException("judge: the health processor's drain start is not the first object's start time");

            // The same simulation again on a processor of ours, to see the increases the real one threw away.
            var probe = new ProbeHealthProcessor(drainStart);
            probe.ApplyBeatmap(beatmap);

            if (probe.DrainRate != draining.DrainRate)
                throw new InvalidOperationException($"judge: probe drain rate {probe.DrainRate} differs from the real one {draining.DrainRate}");

            double sum = 0;
            foreach (var (_, amount) in probe.Increases) sum += amount;

            var tracker = field<PeriodTracker>(hp, typeof(DrainingHealthProcessor), "noDrainPeriodTracker");
            var periods = (IEnumerable)field<object>(tracker, typeof(PeriodTracker), "periods");

            return JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.Double("drain_start_time", drainStart);
                w.Double("drain_lenience", field<double>(hp, typeof(DrainingHealthProcessor), "DrainLenience"));
                w.Double("hp", beatmap.Difficulty.DrainRate);
                w.Double("target_minimum_health", field<double>(hp, typeof(DrainingHealthProcessor), "targetMinimumHealth"));
                w.Double("drain_rate", draining.DrainRate);
                w.Double("gameplay_end_time", field<double>(hp, typeof(DrainingHealthProcessor), "gameplayEndTime"));
                w.Int("increase_count", probe.Increases.Count);
                w.Double("increase_sum", sum);
                w.Double("first_increase_time", probe.Increases.Count > 0 ? probe.Increases[0].time : 0);
                w.Double("last_increase_time", probe.Increases.Count > 0 ? probe.Increases[^1].time : 0);

                w.WriteStartArray("breaks");
                foreach (var b in beatmap.Breaks)
                {
                    w.WriteStartArray();
                    w.WriteNumberValue(b.StartTime);
                    w.WriteNumberValue(b.EndTime);
                    w.WriteEndArray();
                }
                w.WriteEndArray();

                w.WriteStartArray("no_drain_periods");
                foreach (Period p in periods)
                {
                    w.WriteStartArray();
                    w.WriteNumberValue(p.Start);
                    w.WriteNumberValue(p.End);
                    w.WriteEndArray();
                }
                w.WriteEndArray();

                w.WriteEndObject();
            });
        }
    }
}
