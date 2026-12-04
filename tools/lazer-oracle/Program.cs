using System;
using System.Collections.Generic;

namespace LazerOracle
{
    public static class Program
    {
        private const string usage = """
            lazer-oracle: runs osu!lazer's own code and writes its answers as JSON.

              objects       <map.osu> [--mods HR+DT] -o <out.json>
              samples       <map.osu> [--mods HR+DT] -o <out.json>
              autoplay      <map.osu> [--mods HR+DT] -o <out.json>
              perturb       <autoplay.json> --profile <name> --seed <n> [--map <map.osu>] [--mods HR+DT] -o <frames.json>
              judge         <map.osu> <frames.json> [--mods HR+DT] -o <out.json>
              library-index [--data <lazer data folder>] -o <out.json>
              skin-index    [--data <lazer data folder>] -o <out.json>
              offsets       [--data <lazer data folder>] -o <out.json>
              decode-head   <audio file> [--frames N] [--chain raw|full] [--seek-ms T] -o <out.json>
              decode-sample <audio file>... -o <out folder>   (one <name>.sample.json per file, as lazer's SampleBassFactory loads it)

            Mods: NM, HR, EZ, DT, HT, HD, joined with '+'.
            Profiles: timing, aim, sliders, spinners, notelock, mixed. Exit code 3: the profile can do nothing on that map.
            """;

        public static int Main(string[] args)
        {
            try
            {
                // judge runs in a copy of this program with one lazer constant changed (see LazerPatch)
                if (args.Length > 0 && args[0] == "judge" && Environment.GetEnvironmentVariable("ORACLE_PATCHED") == null && Environment.GetEnvironmentVariable("ORACLE_NO_PATCH") == null)
                    return LazerPatch.RunPatched(args);

                return run(args);
            }
            catch (NothingToDoException e)
            {
                Console.Error.WriteLine($"lazer-oracle: perturb: {e.Message}");
                return 3;
            }
            catch (Exception e)
            {
                Console.Error.WriteLine($"lazer-oracle: FAILED: {e.GetType().Name}: {e.Message}");
                Console.Error.WriteLine(e.StackTrace);
                return 1;
            }
        }

        private static int run(string[] args)
        {
            if (args.Length == 0 || args[0] is "-h" or "--help" or "help")
            {
                Console.WriteLine(usage);
                return args.Length == 0 ? 2 : 0;
            }

            string command = args[0];
            var positional = new List<string>();
            var options = new Dictionary<string, string>(StringComparer.Ordinal);

            for (int i = 1; i < args.Length; i++)
            {
                string a = args[i];

                if (a is "-o" or "--out" or "--mods" or "--data" or "--profile" or "--seed" or "--map" or "--frames" or "--chain" or "--seek-ms")
                {
                    if (i + 1 >= args.Length)
                        throw new ArgumentException($"{a} needs a value.");

                    options[a == "-o" ? "--out" : a] = args[++i];
                }
                else if (a.StartsWith('-'))
                    throw new ArgumentException($"Unknown option {a}.");
                else
                    positional.Add(a);
            }

            string outPath() => options.TryGetValue("--out", out string? o) ? o : throw new ArgumentException("-o <out.json> is required.");
            string? mods() => options.GetValueOrDefault("--mods");

            string onePositional(string what)
            {
                if (positional.Count != 1)
                    throw new ArgumentException($"{command} takes exactly one {what}.");

                return positional[0];
            }

            switch (command)
            {
                case "objects":
                    ObjectsCommand.Run(onePositional("map file"), mods(), outPath());
                    return 0;

                case "samples":
                    SamplesCommand.Run(onePositional("map file"), mods(), outPath());
                    return 0;

                case "autoplay":
                    AutoplayCommand.Run(onePositional("map file"), mods(), outPath());
                    return 0;

                case "perturb":
                {
                    string profile = options.GetValueOrDefault("--profile") ?? throw new ArgumentException("--profile <name> is required.");
                    string seedText = options.GetValueOrDefault("--seed") ?? throw new ArgumentException("--seed <n> is required.");

                    if (!ulong.TryParse(seedText, out ulong seed))
                        throw new ArgumentException($"--seed must be a whole number, got {seedText}.");

                    PerturbCommand.Run(onePositional("autoplay file"), options.GetValueOrDefault("--map"), mods(), profile, seed, outPath());
                    return 0;
                }

                case "judge":
                    if (positional.Count != 2)
                        throw new ArgumentException("judge takes a map file and a frames file.");

                    JudgeCommand.Run(positional[0], positional[1], mods(), outPath());
                    return 0;

                case "library-index":
                    if (positional.Count != 0)
                        throw new ArgumentException("library-index takes no positional argument.");

                    LibraryIndexCommand.Run(options.GetValueOrDefault("--data"), outPath());
                    return 0;

                case "skin-index":
                    if (positional.Count != 0)
                        throw new ArgumentException("skin-index takes no positional argument.");

                    SkinIndexCommand.Run(options.GetValueOrDefault("--data"), outPath());
                    return 0;

                case "offsets":
                    if (positional.Count != 0)
                        throw new ArgumentException("offsets takes no positional argument.");

                    OffsetsCommand.Run(options.GetValueOrDefault("--data"), outPath());
                    return 0;

                case "decode-head":
                {
                    int frames = options.TryGetValue("--frames", out string? f) ? int.Parse(f, System.Globalization.CultureInfo.InvariantCulture) : 44100;
                    double? seek = options.TryGetValue("--seek-ms", out string? sk) ? double.Parse(sk, System.Globalization.CultureInfo.InvariantCulture) : null;

                    DecodeHeadCommand.Run(onePositional("audio file"), frames, options.GetValueOrDefault("--chain") ?? "full", seek, outPath());
                    return 0;
                }

                case "decode-sample":
                    DecodeSampleCommand.Run(positional.ToArray(), outPath());
                    return 0;

                default:
                    throw new ArgumentException($"Unknown command {command}.\n{usage}");
            }
        }
    }
}
