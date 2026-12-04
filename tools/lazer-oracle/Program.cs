using System;
using System.Collections.Generic;

namespace LazerOracle
{
    public static class Program
    {
        private const string usage = """
            lazer-oracle: runs osu!lazer's own code and writes its answers as JSON.

              objects       <map.osu> [--mods HR+DT] -o <out.json>
              autoplay      <map.osu> [--mods HR+DT] -o <out.json>
              judge         <map.osu> <frames.json> [--mods HR+DT] -o <out.json>
              library-index [--data <lazer data folder>] -o <out.json>

            Mods: NM, HR, EZ, DT, HT, HD, joined with '+'.
            """;

        public static int Main(string[] args)
        {
            try
            {
                return run(args);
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

                if (a is "-o" or "--out" or "--mods" or "--data")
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

                case "autoplay":
                    AutoplayCommand.Run(onePositional("map file"), mods(), outPath());
                    return 0;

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

                default:
                    throw new ArgumentException($"Unknown command {command}.\n{usage}");
            }
        }
    }
}
