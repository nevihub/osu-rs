using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using osu.Framework.Audio;
using osu.Game.Online.API;
using osu.Game.Screens.Menu;

namespace LazerOracle
{
    /// <summary>
    /// <c>intro-screen -o out.json</c>: the <c>IntroScreen</c> shell around the three intro sequences (the sequence timelines
    /// themselves are the <c>intro</c>/<c>intro-circles</c>/<c>intro-welcome</c> tree dumps): each kind's themed beatmap hash/file and
    /// seeya sample (constant getters on uninitialised objects), its welcome samples (the <c>ldstr</c> operands of its
    /// <c>[BackgroundDependencyLoader]</c> load method), the constant delays (<c>IntroCircles.TRACK_START_DELAY</c> and
    /// <c>delay_for_menu</c>, <c>IntroWelcome.delay_step_two</c>, <c>IntroScreen.exit_delay</c>), and the <c>ldc.r8</c> operands of
    /// <c>IntroScreen.ensureEventuallyArrivingAtMenu</c> (the 8 s safety load) and of <c>StartTrack</c> (2600, negated for the
    /// -2600 preview lead and plain for the fade-in).
    /// The sample names and the two literals are not fields, so they are read from the methods' IL by scanning for the
    /// <c>ldstr</c>/<c>ldc.r8</c> opcodes and resolving the string tokens; a token that does not resolve is skipped. No host, no wall
    /// time: byte-identical on every run.
    /// </summary>
    public static class IntroScreenProbeCommand
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static;

        private static double Const(Type type, string name)
            => Convert.ToDouble(type.GetField(name, any)!.GetRawConstantValue()!);

        /// <summary>The distinct string literals a method loads with <c>ldstr</c> that start with <paramref name="prefix"/>, in order.</summary>
        private static List<string> LdStrs(MethodInfo method, string prefix)
        {
            byte[] il = method.GetMethodBody()!.GetILAsByteArray()!;
            var found = new List<string>();
            for (int i = 0; i + 4 < il.Length; i++)
            {
                if (il[i] != 0x72) continue; // ldstr
                string? s;
                try { s = method.Module.ResolveString(BitConverter.ToInt32(il, i + 1)); }
                catch { continue; }
                if (s != null && s.StartsWith(prefix, StringComparison.Ordinal) && !found.Contains(s)) found.Add(s);
            }
            return found;
        }

        /// <summary>The whole-number double literals a method loads with <c>ldc.r8</c>, in order (the delay and safety constants).</summary>
        private static List<double> LdDoubles(MethodInfo method)
        {
            byte[] il = method.GetMethodBody()!.GetILAsByteArray()!;
            var found = new List<double>();
            for (int i = 0; i + 8 < il.Length; i++)
            {
                if (il[i] != 0x23) continue; // ldc.r8
                double v = BitConverter.ToDouble(il, i + 1);
                if (v == Math.Floor(v) && Math.Abs(v) >= 100) found.Add(v);
            }
            return found;
        }

        private static MethodInfo Load(Type type, params Type[] args)
            => type.GetMethod("load", any, null, args, null) ?? throw new InvalidOperationException($"{type.Name}.load not found");

        public static void Run(string outPath)
        {
            var lines = new List<string>();

            foreach ((string label, Type introType, MethodInfo load) in new[]
                     {
                         ("circles", typeof(IntroCircles), Load(typeof(IntroCircles), typeof(AudioManager))),
                         ("welcome", typeof(IntroWelcome), Load(typeof(IntroWelcome), typeof(AudioManager), typeof(IAPIProvider))),
                         ("triangles", typeof(IntroTriangles), Load(typeof(IntroTriangles))),
                     })
            {
                object intro = RuntimeHelpers.GetUninitializedObject(introType);
                string hash = (string)introType.GetProperty("BeatmapHash", any)!.GetValue(intro)!;
                string file = (string)introType.GetProperty("BeatmapFile", any)!.GetValue(intro)!;
                string seeya = (string)introType.GetProperty("SeeyaSampleName", any)!.GetValue(intro)!;
                var welcome = LdStrs(load, "Intro/");
                if (welcome.Count == 0) throw new InvalidOperationException($"{label}: no welcome sample literal in {introType.Name}.load");
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", "intro");
                    w.WriteString("kind", label);
                    w.WriteString("beatmap_hash", hash);
                    w.WriteString("beatmap_file", file);
                    w.WriteString("seeya_sample", seeya);
                    w.WriteStartArray("welcome_samples");
                    foreach (string s in welcome) w.WriteStringValue(s);
                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            void Number(string name, double value) => lines.Add(JsonOut.Compact(w =>
            {
                w.WriteStartObject();
                w.WriteString("name", name);
                w.Double("value", value);
                w.WriteEndObject();
            }));

            Number("track_start_delay", Const(typeof(IntroCircles), "TRACK_START_DELAY"));
            Number("delay_for_menu", Const(typeof(IntroCircles), "delay_for_menu"));
            Number("delay_step_two", Const(typeof(IntroWelcome), "delay_step_two"));
            Number("exit_delay", Const(typeof(IntroScreen), "exit_delay"));

            void Doubles(string name, List<double> values)
            {
                if (values.Count == 0) throw new InvalidOperationException($"{name}: no ldc.r8 literals found");
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", name);
                    w.WriteStartArray("doubles");
                    foreach (double v in values) w.WriteNumberValue(v);
                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            Doubles("safety_ms", LdDoubles(typeof(IntroScreen).GetMethod("ensureEventuallyArrivingAtMenu", any)!));
            Doubles("track_start_doubles", LdDoubles(typeof(IntroScreen).GetMethod("StartTrack", any)!));

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
            };

            JsonOut.WriteFile(outPath, header, "probes", lines);
            Console.WriteLine($"intro-screen: {lines.Count} probes -> {outPath}");
        }
    }
}
