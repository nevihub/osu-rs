using System;
using System.Collections.Generic;
using System.Linq;

namespace LazerOracle
{
    public static class Program
    {
        private const string usage = """
            lazer-oracle: runs osu!lazer's own code and writes its answers as JSON.

              objects       <map.osu> [--mods HR+DT] -o <out.json>
              breaks        <map.osu> -o <out.json>   (Player.IsBreakTime: BreakTracker's periods and PeriodTracker on probe times, the gameplay start)
              break-fail-audio <map.osu> -o <out.json>   (the fail tape, the pause loop and the hold-to-retry fade: constants and Interpolation series from lazer's own objects)
              string-compare <strings.txt> -o <out.json>   (the sign of Comparer<string>.Default for every pair of the lines: the group title tie-break of song select)
              filter-query  <queries.txt> -o <out.json>   (FilterQueryParser.ApplyQueries on every line: the criteria the song select search box makes)
              converted-filter <maps folder> -o <out.json>   (BeatmapCarouselFilterMatching.CheckCriteriaMatch with AllowConvertedBeatmaps on/off, for every selected ruleset, over the folder's .osu files plus synthetic other-ruleset entries)
              song-select-probe -o <out.json>   (Panel.PulsatingBox flash intervals, personal best height, selection debounce, leaderboard scopes and song select strings)
              sound-probe     -o <out.json>   (beat sync defaults and control point lookups, intro themed tracks, music constants and duck defaults)
              intro-screen    -o <out.json>   (IntroScreen around the sequences: themed hash/file, seeya and welcome samples, track/menu/safety delays)
              mod-probe     -o <out.json>   (System.Random streams and OsuPlayfield.BASE_SIZE.LengthFast, for the Random/Target Practice ports)
              positional-balance -o <out.json>   (DrawableHitObject.CalculateSamplePlaybackBalance over levels x playback positions: the hitsound stereo separation)
              settings-a    -o <out.json>   (the first half of the Settings overlay rows: caption, control, default, range/options from lazer's own config managers)
              settings-b    -o <out.json>   (the settings overlay's second half: captions, controls, defaults, ranges, options, default key bindings)
              language-strings --keys <keys.txt> -o <out.json>   (lazer's translated strings for the lookups of the keys file, in every Language enum value: the language dropdown's list and default)
              language-panel <culture> -o <out.json>   (the ui-tree settings capture drawn in that culture's language, e.g. de)
              samples       <map.osu> [--mods HR+DT] -o <out.json>
              autoplay      <map.osu> [--mods HR+DT] -o <out.json>
              perturb       <autoplay.json> --profile <name> --seed <n> [--map <map.osu>] [--mods HR+DT] -o <frames.json>
              judge         <map.osu> <frames.json> [--mods HR+DT] [--trace] -o <out.json>
              live-input    <map.osu> <script.json> [--mods ST] -o <out.json>
              pp-replay     <map.osu> <frames.json> [--mods HR+DT] -o <out.json>
              perf          <map.osu> -o <out.json>   (OsuPerformanceCalculator on made-up scores: mod sets times score shapes, and the perfect play)
              pp-state      <map.osu> -o <out.json>   (the pp counter: timed difficulty attributes after N objects, OsuPerformanceCalculator on made-up scores of them, classic scores with a legacy total score)
              stars         <map.osu> -o <out.json>   (OsuDifficultyCalculator on a fixed list of mod sets: rate, HR, EZ, HD, FL, TC, difficulty adjust)
              library-index [--data <lazer data folder>] -o <out.json>
              gameplay-wheel -o <out.json>   (global Alt and gameplay scroll handlers, during play and pause)
              gameplay-clicks -o <out.json>  (osu!standard gameplay actions while disabling clicks)
              gameplay-blur -o <out.json>    (beatmap blur targets, animation and buffer scaling)
              menu-voice -o <out.json>    (intro sample selection, goodbye and fade with voices on and off)
              audio-gains -o <out.json>   (track, sample and gameplay gain under independent slider changes)
              inactive-volume -o <out.json>   (OsuGame focus transitions and inactive master gain)
              menu-backgrounds -o <out.json>   (offline selection, seasonal choices and background transitions)
              frame-sync -o <out.json>   (GameHost draw and update limits and vsync at different refresh rates)
              clock-offsets -o <out.json>   (FramedBeatmapClock offsets at three rates, with and without Windows corrections)
              auto-offset     -o <out.json>   (BeatmapOffsetControl: suggested and applied beatmap offset of fixed plays, with the setting on and off)
              confine-mouse -o <out.json>   (ConfineMouseTracker's framework confine mode for every window mode, playing state and setting)
              win-key-blocker -o <out.json>   (GameplayWinKeyBlocker's blocked/released decision over a scripted playing-state, focus and setting sequence; the Windows hook is stubbed)
              high-precision-mouse -o <out.json>   (the framework MouseHandler's relative mode: raw deltas scaled by sensitivity with UseRelativeMode on, absolute reports unscaled with it off, live toggles, unconfined exit)
              display-settings -o <out.json>   (framework window-mode handling and LayoutSettings resolution lists on fixed fake displays, headless)
              screenshots -o <out.json>   (ScreenshotManager file formats and cursor visibility through the dummy renderer)
              stable-collections <inputs folder> -o <out.json>   (LegacyCollectionImporter over the fixed collection.db inputs of reference/oracle-inputs/stable-import, plus the Realm merge on a seeded scratch database)
              legacy-score-convert <maps folder> -o <out.json>   (LegacyScoreDecoder.PopulateMaximumStatistics + StandardisedScoreMigrationTools.UpdateFromLegacy on fixed cases: reference maps x legacy mod bits x plays)
              stable-score-import <map.osu> -o <out.json>   (LegacyScoreImporter.GetStableImportPaths + ScoreManager batch import of a fixed stable Data/r folder seeded with encoded .osr files)
              random-selection -o <out.json>   (BeatmapCarousel random picks and rewind in both song select modes)
              metadata-language -o <out.json>   (BeatmapMetadata title/artist through RomanisableString and the ShowUnicode toggle, as song select displays them)
              skin-index    [--data <lazer data folder>] -o <out.json>
              offsets       [--data <lazer data folder>] -o <out.json>
              decode-head   <audio file> [--frames N] [--chain raw|full] [--seek-ms T] -o <out.json>
              decode-sample <audio file>... -o <out folder>   (one <name>.sample.json per file, as lazer's SampleBassFactory loads it)
              atlas-mip-probe -o <out.json>   (what Direct3D11 GenerateMips makes of random RGBA8: the mip filter of lazer's texture atlas pages)
              ui-tree       <target> [--map <map.osu>] [--size 1920x1080] [--times 0,100,500,2000] [--step-ms 4] [--max-depth N] [--only-present] [--skin argon|argon-pro|triangles|classic|retro] [--replay <frames.json>][--pixels [--renderer d3d11|metal|vulkan|gl] [--window hidden|visible]] [--hud-only] [--scaling Off|Everything|ExcludeOverlays|Gameplay --scaling-rect x,y,w,h (screen fractions; hud/player: OsuSetting.Scaling and the size and position it implies)] [--hold-button (OsuSetting.AlwaysShowHoldForMenuButton on)] [--script <input.json>] [--trace] [--import-maps a.osu,b.osu] [--collections N (song-select: N made-up collections)] [--import-collection-db <collection.db> (collections-dialog: seed Favourites/Other as stable-collections does, then LegacyCollectionImporter.Import over the file before the dialog loads)] [--hit-events (results: made-up hit events over the map)] [--reference-score <hits>:<mean ms> (player-loader: SessionStatics.LastLocalUserScore holds a score with that many made-up timed hits)] [--offset-step <delta ms>@<time ms> (player-loader: BeatmapOffsetControl.Current moves by delta at that time)] [--results-flair (results: shown as after a play, with the flair and the roll)] [--pause-at <ms> (player: Player.Pause() at that time)] [--window-inactive (player-loader: GameHost.IsActive held false)] [--window-active-at <ms> (with --window-inactive: active again from then)] [--freeze-player-load (player-loader: the clock stands still while its player loads)] -o <out.json> [--results-panels|--results-stats] [--score-refresh] [--set-deletion] [--music-navigation]
                            targets: argon-accuracy, argon-score, argon-combo, hud, player, player-loader, results, song-select, pause, resume, fail, main-menu, main-menu-top, main-menu-play, main-menu-logo, main-menu-logo-top, main-menu-vis (the logo visualiser on a fixed spectrum), intro (IntroTriangles's sequence) (lazer's drawable tree; --pixels also saves <out>.<time>.png from a real GPU window)

            Mods: NM, HR, EZ, DT, HT, HD, joined with '+'.
            Profiles: timing, aim, sliders, spinners, notelock, mixed. Exit code 3: the profile can do nothing on that map.
            """;

        public static int Main(string[] args)
        {
            try
            {
                Silence.RequireSilentAudio();
                if (args is ["--check-silence"])
                {
                    Silence.CheckGuard();
                    return 0;
                }

                // judge runs in a copy of this program with one lazer constant changed (see LazerPatch)
                if (args.Length > 0 && args[0] is "judge" or "pp-replay" && Environment.GetEnvironmentVariable("ORACLE_PATCHED") == null && Environment.GetEnvironmentVariable("ORACLE_NO_PATCH") == null)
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
            bool onlyPresent = false;
            var options = new Dictionary<string, string>(StringComparer.Ordinal);

            for (int i = 1; i < args.Length; i++)
            {
                string a = args[i];

                if (a is "-o" or "--out" or "--mods" or "--data" or "--profile" or "--seed" or "--map" or "--frames" or "--chain" or "--seek-ms" or "--size" or "--times" or "--step-ms" or "--max-depth" or "--skin" or "--renderer" or "--window" or "--script" or "--import-maps" or "--replay" or "--reference-score" or "--offset-step" or "--pause-at" or "--window-active-at" or "--scores" or "--collections" or "--import-collection-db" or "--scaling" or "--scaling-rect" or "--set-folder" or "--skin-folder" or "--beatmap-skins" or "--beatmap-colours" or "--setting" or "--audio-wav" or "--audio-file" or "--audio-music-volume" or "--audio-until" or "--keys")
                {
                    if (i + 1 >= args.Length)
                        throw new ArgumentException($"{a} needs a value.");

                    options[a == "-o" ? "--out" : a] = args[++i];
                }
                // A stale oracle rejects this option before dispatch. The guard is mandatory even without it.
                else if (a == "--require-silent-audio")
                    continue;
                else if (a == "--only-present")
                    onlyPresent = true;
                else if (a == "--pixels")
                    options["--pixels"] = "1";
                else if (a == "--trace")
                    options["--trace"] = "1";
                else if (a == "--hit-events")
                    options["--hit-events"] = "1";
                else if (a == "--hold-button")
                    options["--hold-button"] = "1";
                else if (a == "--results-panels")
                    UiTreeCommand.ResultsPanels = true;
                else if (a == "--results-stats")
                    UiTreeCommand.ResultsStats = true;
                else if (a == "--music-navigation")
                    UiTreeCommand.MusicNavigation = true;
                else if (a == "--set-deletion")
                    UiTreeCommand.SetDeletion = true;
                else if (a == "--score-refresh")
                    UiTreeCommand.ScoreRefresh = true;
                else if (a == "--results-flair")
                    UiTreeCommand.ResultsFlair = true;
                else if (a == "--window-inactive")
                    options["--window-inactive"] = "1";
                else if (a == "--freeze-player-load")
                    UiTreeCommand.FreezePlayerLoad = true;
                else if (a == "--hud-only")
                    UiTreeCommand.HudOnly = true;
                else if (a == "--playfield-only")
                    UiTreeCommand.PlayfieldOnly = true;
                else if (a.StartsWith('-'))
                    throw new ArgumentException($"Unknown option {a}.");
                else
                    positional.Add(a);
            }

            // --only-present is a flag without a value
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

                case "breaks":
                    BreaksCommand.Run(onePositional("map file"), outPath());
                    return 0;

                case "break-fail-audio":
                    BreakFailAudioCommand.Run(onePositional("map file"), outPath());
                    return 0;

                case "string-compare":
                    StringCompareCommand.Run(onePositional("strings file"), outPath());
                    return 0;

                case "filter-query":
                    FilterQueryCommand.Run(onePositional("queries file"), outPath());
                    return 0;

                case "converted-filter":
                    ConvertedBeatmapsCommand.Run(onePositional("maps folder"), outPath());
                    return 0;

                case "song-select-probe":
                    SongSelectProbeCommand.Run(outPath());
                    return 0;

                case "mod-probe":
                    ModProbeCommand.RunProbe(outPath());
                    return 0;

                case "sound-probe":
                    SoundProbeCommand.Run(outPath());
                    return 0;

                case "intro-pick":
                    IntroPickCommand.Run(outPath());
                    return 0;

                case "intro-screen":
                    IntroScreenProbeCommand.Run(outPath());
                    return 0;

                case "settings-b":
                    SettingsBCommand.Run(outPath());
                    return 0;

                case "language-strings":
                    LanguageStringsCommand.Run(options.GetValueOrDefault("--keys") ?? throw new ArgumentException("--keys <keys.txt> is required."), outPath());
                    return 0;

                case "language-panel":
                    LanguageStringsCommand.RunPanel(onePositional("culture"), outPath());
                    return 0;

                case "inactive-volume":
                    if (positional.Count != 0)
                        throw new ArgumentException("inactive-volume takes no positional argument.");

                    InactiveVolumeCommand.Run(outPath());
                    return 0;

                case "menu-backgrounds":
                    if (positional.Count != 0)
                        throw new ArgumentException("menu-backgrounds takes no positional argument.");

                    MenuBackgroundCommand.Run(outPath());
                    return 0;

                case "frame-sync":
                    if (positional.Count != 0)
                        throw new ArgumentException("frame-sync takes no positional argument.");

                    FrameSyncCommand.Run(outPath());
                    return 0;

                case "clock-offsets":
                    if (positional.Count != 0)
                        throw new ArgumentException("clock-offsets takes no positional argument.");

                    ClockOffsetsCommand.Run(outPath());
                    return 0;

                case "auto-offset":
                    if (positional.Count != 0)
                        throw new ArgumentException("auto-offset takes no positional argument.");

                    AutoOffsetCommand.Run(outPath());
                    return 0;

                case "confine-mouse":
                    if (positional.Count != 0)
                        throw new ArgumentException("confine-mouse takes no positional argument.");

                    ConfineMouseCommand.Run(outPath());
                    return 0;

                case "win-key-blocker":
                    if (positional.Count != 0)
                        throw new ArgumentException("win-key-blocker takes no positional argument.");

                    WinKeyBlockerCommand.Run(outPath());
                    return 0;

                case "high-precision-mouse":
                    if (positional.Count != 0)
                        throw new ArgumentException("high-precision-mouse takes no positional argument.");

                    HighPrecisionMouseCommand.Run(outPath());
                    return 0;
                case "display-settings":
                    if (positional.Count != 0)
                        throw new ArgumentException("display-settings takes no positional argument.");

                    DisplaySettingsCommand.Run(outPath());
                    return 0;

                case "screenshots":
                    if (positional.Count != 0)
                        throw new ArgumentException("screenshots takes no positional argument.");

                    ScreenshotCommand.Run(outPath());
                    return 0;

                case "random-selection":
                    if (positional.Count != 0)
                        throw new ArgumentException("random-selection takes no positional argument.");

                    RandomSelectionCommand.Run(outPath());
                    return 0;

                case "metadata-language":
                    if (positional.Count != 0)
                        throw new ArgumentException("metadata-language takes no positional argument.");

                    MetadataLanguageCommand.Run(outPath());
                    return 0;

                case "fps-counter":
                    FpsCounterCommand.Run(outPath());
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

                case "osr-encode":
                    if (positional.Count != 2)
                        throw new ArgumentException("osr-encode takes a map file and a frames file.");

                    OsrCommand.Encode(positional[0], positional[1], mods(), outPath());
                    return 0;

                case "osr-decode":
                    if (positional.Count != 2)
                        throw new ArgumentException("osr-decode takes a map file and a .osr file.");

                    OsrCommand.DecodeToFrames(positional[0], positional[1], outPath());
                    return 0;

                case "live-input":
                    if (positional.Count != 2)
                        throw new ArgumentException("live-input takes a map file and an input script.");
                    JudgeCommand.RunLive(positional[0], positional[1], mods(), outPath());
                    return 0;

                case "judge":
                    if (positional.Count != 2)
                        throw new ArgumentException("judge takes a map file and a frames file.");

                    JudgeCommand.Run(positional[0], positional[1], mods(), outPath(), traceInput: options.ContainsKey("--trace"));
                    return 0;

                case "pp-replay":
                    if (positional.Count != 2)
                        throw new ArgumentException("pp-replay takes a map file and a frames file.");

                    JudgeCommand.Run(positional[0], positional[1], mods(), outPath(), collectPp: true);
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

                case "atlas-mip-probe": UiAtlasLog.RunMipProbe(outPath()); return 0;

                case "mods": ModsCommand.Run(outPath()); return 0;

                case "mod-text": ModTextCommand.Run(outPath()); return 0;

                case "positional-balance": PositionalBalanceCommand.Run(outPath()); return 0;

                case "settings-a": SettingsACommand.Run(outPath()); return 0;

                case "stars": StarsCommand.Run(onePositional("map file"), outPath()); return 0;

                case "perf": PerfCommand.Run(onePositional("map file"), outPath()); return 0;

                case "pp-state": PpStateCommand.Run(onePositional("map file"), outPath()); return 0;

                case "pp-mods": PpModsCommand.Run(onePositional("map file"), outPath()); return 0;

                case "framework-fixtures": FrameworkFixturesCommand.Run(onePositional("spec file"), outPath()); return 0;

                case "overlays-volume": OverlaysCommand.Run("volume", outPath()); return 0;

                case "gameplay-wheel": OverlaysCommand.Run("gameplay-wheel", outPath()); return 0;
                case "gameplay-clicks": OverlaysCommand.Run("gameplay-clicks", outPath()); return 0;
                case "gameplay-blur": OverlaysCommand.Run("gameplay-blur", outPath()); return 0;
                case "menu-voice": OverlaysCommand.Run("menu-voice", outPath()); return 0;
                case "audio-gains": OverlaysCommand.Run("audio-gains", outPath()); return 0;
                case "overlays-wheel": OverlaysCommand.Run("wheel", outPath()); return 0;

                case "overlays-tooltip": OverlaysCommand.Run("tooltip", outPath()); return 0;

                case "maintenance":
                    if (positional.Count != 2)
                        throw new ArgumentException("maintenance takes exactly two map files.");
                    MaintenanceCommand.Run(positional[0], positional[1], outPath()); return 0;

                case "stable-collections":
                    StableCollectionsCommand.Run(onePositional("inputs folder"), outPath()); return 0;

                case "legacy-score-convert":
                    LegacyScoreConvertCommand.Run(onePositional("maps folder"), outPath()); return 0;

                case "stable-score-import":
                    StableScoreImportCommand.Run(onePositional("map file"), outPath()); return 0;

                case "ui-tree":
                    UiTreeCommand.ExtraMods = mods();
                    UiTreeCommand.ReplayFile = options.GetValueOrDefault("--replay");
                    UiTreeCommand.AudioWav = options.GetValueOrDefault("--audio-wav");
                    UiTreeCommand.AudioFile = options.GetValueOrDefault("--audio-file");
                    UiAudioTap.UntilGameplay = options.TryGetValue("--audio-until", out var aun) ? double.Parse(aun, System.Globalization.CultureInfo.InvariantCulture) : null;
                    UiAudioTap.MusicVolume = options.TryGetValue("--audio-music-volume", out var amv) ? double.Parse(amv, System.Globalization.CultureInfo.InvariantCulture) : null;
                    UiTreeCommand.SyntheticHitEvents = options.ContainsKey("--hit-events");
                    UiTreeCommand.ReferenceScore = options.GetValueOrDefault("--reference-score");
                    UiTreeCommand.OffsetStep = options.GetValueOrDefault("--offset-step");
                    UiTreeCommand.PauseAt = options.TryGetValue("--pause-at", out var pauseAtText) ? double.Parse(pauseAtText, System.Globalization.CultureInfo.InvariantCulture) : null;
                    UiTreeCommand.WindowInactive = options.ContainsKey("--window-inactive");
                    UiTreeCommand.WindowActiveAt = options.TryGetValue("--window-active-at", out var activeAt) ? double.Parse(activeAt, System.Globalization.CultureInfo.InvariantCulture) : null;
                    UiTreeCommand.SetFolder = options.TryGetValue("--set-folder", out var setFolder) ? System.IO.Path.GetFullPath(setFolder) : null;
                    UiTreeCommand.SkinFolder = options.TryGetValue("--skin-folder", out var skinFolder) ? System.IO.Path.GetFullPath(skinFolder) : null;
                    UiTreeCommand.ExtraScores =options.GetValueOrDefault("--scores");
                    UiTreeCommand.ExtraCollections = options.GetValueOrDefault("--collections");
                    UiTreeCommand.ImportCollectionDb = options.TryGetValue("--import-collection-db", out var importCollectionDb) ? System.IO.Path.GetFullPath(importCollectionDb) : null;
                    UiTreeCommand.Scaling = options.GetValueOrDefault("--scaling");
                    UiTreeCommand.ScalingRect = options.GetValueOrDefault("--scaling-rect");
                    UiTreeCommand.HoldButton = options.ContainsKey("--hold-button");
                    UiTreeCommand.BeatmapSkins = options.TryGetValue("--beatmap-skins", out var bmSkins) ? bmSkins.Equals("on", StringComparison.OrdinalIgnoreCase) : null;
                    UiTreeCommand.Settings = options.GetValueOrDefault("--setting");
                    UiTreeCommand.BeatmapColours = options.TryGetValue("--beatmap-colours", out var bmColours) ? bmColours.Equals("on", StringComparison.OrdinalIgnoreCase) : null;
                {
                    var inv = System.Globalization.CultureInfo.InvariantCulture;
                    string sizeText = options.GetValueOrDefault("--size") ?? "1920x1080";
                    string[] wh = sizeText.Split('x');
                    if (wh.Length != 2 || !int.TryParse(wh[0], out int sw) || !int.TryParse(wh[1], out int sh)) throw new ArgumentException($"--size must look like 1920x1080, got {sizeText}.");
                    double[] times = (options.GetValueOrDefault("--times") ?? "0,100,500,2000").Split(',').Select(t => double.Parse(t, inv)).ToArray();
                    double step = double.Parse(options.GetValueOrDefault("--step-ms") ?? "4", inv);
                    int depth = int.Parse(options.GetValueOrDefault("--max-depth") ?? "1000", inv);
                    UiTreeCommand.Run(onePositional("target"), options.GetValueOrDefault("--map"), new System.Drawing.Size(sw, sh), times, step, depth, onlyPresent, options.GetValueOrDefault("--skin") ?? "argon", outPath(), options.ContainsKey("--pixels"), options.GetValueOrDefault("--renderer") ?? UiShotHost.NativeRenderer, options.GetValueOrDefault("--window") ?? "hidden", options.GetValueOrDefault("--script"), options.ContainsKey("--trace"), options.GetValueOrDefault("--import-maps"));
                    return 0;
                }

                default:
                    throw new ArgumentException($"Unknown command {command}.\n{usage}");
            }
        }
    }
}
