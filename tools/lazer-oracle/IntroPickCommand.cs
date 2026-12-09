using System;
using System.Collections.Generic;
using System.Reflection;
using osu.Game.Configuration;
using osu.Game.Screens;

namespace LazerOracle
{
    /// <summary>
    /// <c>intro-pick</c>: which intro screen lazer's <c>Loader.getIntroSequence</c> builds for each <c>OsuSetting.IntroSequence</c> value. The private
    /// <c>introSequence</c> field (what <c>Loader.load</c> reads from the config) is set by reflection and the private method called as the loader calls it.
    /// <c>Random</c> draws <c>RNG.Next(0, 3)</c> from the framework generator, seeded once with 20261204, then 12 consecutive draws.
    /// </summary>
    public static class IntroPickCommand
    {
        public static void Run(string outPath)
        {
            const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
            var field = typeof(Loader).GetField("introSequence", any) ?? throw new InvalidOperationException("Loader.introSequence not found");
            var method = typeof(Loader).GetMethod("getIntroSequence", any) ?? throw new InvalidOperationException("Loader.getIntroSequence not found");
            var lines = new List<string>();

            string pick(IntroSequence seq)
            {
                var loader = new Loader();
                field.SetValue(loader, seq);
                return method.Invoke(loader, null)!.GetType().Name;
            }

            foreach (var seq in new[] { IntroSequence.Circles, IntroSequence.Welcome, IntroSequence.Triangles })
            {
                string name = pick(seq);
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("setting", seq.ToString());
                    w.WriteNumber("index", (int)seq);
                    w.WriteString("intro", name);
                    w.WriteEndObject();
                }));
            }

            // Random: one seeded run of 12 draws (each loader is new, so each draw is the first of its loader)
            UiTreeCommand.SeedFrameworkRng(20261204);
            var drawn = new List<string>();
            for (int i = 0; i < 12; i++) drawn.Add(pick(IntroSequence.Random));
            lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("setting", "Random");
                w.WriteNumber("index", (int)IntroSequence.Random);
                w.WriteNumber("seed", 20261204);
                w.WriteStartArray("draws");
                foreach (string d in drawn) w.WriteStringValue(d);
                w.WriteEndArray();
                w.WriteEndObject();
            }));

            var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)) };
            JsonOut.WriteFile(outPath, header, "picks", lines);
            Console.WriteLine($"intro-pick: {lines.Count} lines -> {outPath}");
        }
    }
}
