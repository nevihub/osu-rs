using System;
using System.Collections.Generic;
using System.Reflection;
using osu.Framework.Bindables;
using osu.Game.Rulesets.Objects.Drawables;
using osu.Game.Rulesets.Osu.Objects;

namespace LazerOracle
{
    /// <summary>
    /// <c>positional-balance</c>: the stereo balance lazer plays a hit sound at, from
    /// <c>DrawableHitObject.CalculateSamplePlaybackBalance</c> (the <c>OsuSetting.PositionalHitsoundsLevel</c> half of
    /// "Hitsound stereo separation"). A probe drawable exposes the protected method; the private
    /// <c>positionalHitsoundsLevel</c> bindable (bound from <c>IGameplaySettings</c> in <c>load</c>) is set directly.
    /// One line per (level, playback position): <c>level</c> and <c>position</c> are floats widened to double,
    /// <c>balance</c> is the method's double. <c>position</c> is the 0..1 fraction <c>SamplePlaybackPosition</c> gives
    /// (<c>DrawableOsuHitObject.CalculateDrawableRelativePosition</c>: the object's x over the playfield width).
    /// </summary>
    public static class PositionalBalanceCommand
    {
        private sealed class Probe : DrawableHitObject
        {
            public Probe() : base(new HitCircle()) { }

            public double BalanceAt(float position) => CalculateSamplePlaybackBalance(position);
        }

        public static void Run(string outPath)
        {
            var probe = new Probe();
            var field = typeof(DrawableHitObject).GetField("positionalHitsoundsLevel", BindingFlags.NonPublic | BindingFlags.Instance)
                        ?? throw new InvalidOperationException("DrawableHitObject.positionalHitsoundsLevel not found");
            var level = (Bindable<float>)field.GetValue(probe)!;

            var positions = new List<float>();
            for (int i = 0; i <= 20; i++)
                positions.Add(i * 0.05f);
            positions.Add(100f / 512f);
            positions.Add(255f / 512f);
            positions.Add(1f / 512f);
            positions.Add(511f / 512f);

            var lines = new List<string>();
            foreach (float lv in new[] { 0f, 0.2f, 0.7f, 1f })
            {
                level.Value = lv;
                foreach (float pos in positions)
                {
                    double balance = probe.BalanceAt(pos);
                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.Float("level", lv);
                        w.Float("position", pos);
                        w.Double("balance", balance);
                        w.WriteEndObject();
                    }));
                }
            }

            var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)) };
            JsonOut.WriteFile(outPath, header, "cases", lines);
            Console.WriteLine($"positional-balance: {lines.Count} lines -> {outPath}");
        }
    }
}
