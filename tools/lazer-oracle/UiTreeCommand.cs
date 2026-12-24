using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Allocation;
using osu.Framework.Configuration;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Platform;
using osu.Framework.Screens;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Graphics.Containers;
using osu.Game.Database;
using osu.Game.Models;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Mods;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Screens;
using osu.Game.Screens.Play;
using osu.Game.Screens.Play.HUD;
using osu.Game.Tests.Visual;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>ui-tree</c>: hosts one lazer component or screen in a headless game host (lazer's own OsuGameBase, the way its test scenes do),
    /// moves the game clock in fixed steps, and writes the drawable tree (type, name, screen-space quad, alpha, colour, text, texture, ...)
    /// at the requested times, in ms after the target was loaded and first updated.
    /// </summary>
    public static partial class UiTreeCommand
    {
        public static readonly string[] SKINS = { "argon", "argon-pro", "triangles", "classic", "retro" };

        public static readonly string[] TARGETS = { "argon-accuracy", "argon-score", "argon-combo", "hud", "player", "player-loader", "results", "song-select", "pause", "pause-menu", "resume", "fail", "main-menu", "main-menu-top", "main-menu-play", "main-menu-logo", "main-menu-logo-top", "main-menu-vis", "intro", "intro-circles", "intro-welcome", "intro-welcome-vis", "dialog", "notification", "notification-panel", "mod-select", "settings", "toolbar", "song-select-footer", "song-select-options", "background", "break-dim", "menu-beat", "menu-cursor", "main-menu-bg", "fps-counter", "sound-skin", "sound-beat", "scroll-thumb", "cursor-particles", "collections-dialog", "results-graph", "flashlight", "profile" };

        /// <summary>The date of every made-up score or replay: the replay overlay and the results screen print it, and the wall clock must not get into a dump.</summary>
        public static readonly DateTimeOffset FIXED_DATE = new DateTimeOffset(2026, 12, 4, 12, 0, 0, TimeSpan.Zero);

        /// <summary>
        /// osu.Framework.Utils.RNG is one unseeded static Random (argon judgement particles, skip button and menu triangles draw from it).
        /// Its implementation object is replaced by that of a seeded Random, so the draws are the same in every run (as long as only the update thread draws).
        /// </summary>
        public static void SeedFrameworkRng(int seed)
        {
            const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.Static;
            var shared = (Random)(typeof(osu.Framework.Utils.RNG).GetField("random", any) ?? throw new InvalidOperationException("RNG.random not found")).GetValue(null)!;
            var impl = typeof(Random).GetField("_impl", any) ?? throw new InvalidOperationException("Random._impl not found (changed .NET?)");
            impl.SetValue(shared, impl.GetValue(new Random(seed)));
        }

        /// <summary>--hud-only (pixel compare of the HUD): the background and the ruleset are not drawn.</summary>
        public static bool HudOnly;

        /// <summary>--scaling Off|Everything|ExcludeOverlays|Gameplay: OsuSetting.Scaling. With --scaling-rect x,y,w,h (screen fractions of the scaled rectangle) it also sets
        /// ScalingSizeX/Y = w, h and ScalingPositionX/Y = x / (1 - w), y / (1 - h), as ScalingContainer.updateSize reads them. ExcludeOverlays wraps the screen stack in a
        /// ScalingContainer(ExcludeOverlays) as OsuGame does.</summary>
        public static string? Scaling;

        public static string? ScalingRect;

        /// <summary>--setting Name=Value,Name=Value (player targets): OsuSetting names (HitLighting=off), or OsuRulesetSetting names with the prefix `osu:`
        /// (osu:SnakingInSliders=off). on/off/true/false are booleans, anything else is a float, except the int-typed
        /// `osu:ReplayAnalysisDisplayLength` (a BindableInt), which is cast to int.</summary>
        public static string? Settings;

        static readonly List<Action<osu.Game.Rulesets.IRulesetConfigCache>> pendingRulesetSettings = new();

        /// <summary>Applies the `osu:` settings of --setting once the RulesetConfigCache has loaded (before the screen is pushed).</summary>
        static void applyRulesetSettings(osu.Game.Rulesets.IRulesetConfigCache rulesetCache)
        {
            foreach (var a in pendingRulesetSettings) a(rulesetCache);
            pendingRulesetSettings.Clear();
        }

        static void applySettings(OsuConfigManager config)
        {
            if (Settings == null) return;

            var inv = System.Globalization.CultureInfo.InvariantCulture;

            foreach (string pair in Settings.Split(',', StringSplitOptions.RemoveEmptyEntries))
            {
                string[] kv = pair.Split('=', 2);
                if (kv.Length != 2) throw new ArgumentException($"--setting must look like Name=Value, got {pair}.");
                string name = kv[0].Trim(), value = kv[1].Trim();
                object typed = value.ToLowerInvariant() switch
                {
                    "on" or "true" => true,
                    "off" or "false" => false,
                    _ => float.TryParse(value, System.Globalization.NumberStyles.Float, inv, out float f) ? f : value,
                };

                if (name.StartsWith("osu:", StringComparison.OrdinalIgnoreCase))
                {
                    var setting = Enum.Parse<osu.Game.Rulesets.Osu.Configuration.OsuRulesetSetting>(name.Substring(4), true);
                    var value2 = typed;
                    pendingRulesetSettings.Add(cache =>
                    {
                        var rc = (osu.Game.Rulesets.Osu.Configuration.OsuRulesetConfigManager)cache.GetConfigFor(new OsuRuleset())!;
                        if (value2 is bool b2) rc.SetValue(setting, b2);
                        else if (value2 is string e2 && setting == osu.Game.Rulesets.Osu.Configuration.OsuRulesetSetting.PlayfieldBorderStyle) rc.SetValue(setting, Enum.Parse<osu.Game.Rulesets.UI.PlayfieldBorderStyle>(e2, true));
                        else if (setting == osu.Game.Rulesets.Osu.Configuration.OsuRulesetSetting.ReplayAnalysisDisplayLength) rc.SetValue(setting, (int)(float)value2);
                        else rc.SetValue(setting, (float)value2);
                    });
                }
                else
                {
                    var setting = Enum.Parse<OsuSetting>(name, true);
                    // an enum setting is named by its member: ScoreDisplayMode=Classic
                    if (typed is string e)
                    {
                        // a string setting (SongSelectCollectionFilter holds a collection's GUID): set it as written
                        if (setting == OsuSetting.SongSelectCollectionFilter) config.SetValue(setting, e);
                        else if (setting == OsuSetting.ScoreDisplayMode) config.SetValue(setting, Enum.Parse<osu.Game.Rulesets.Scoring.ScoringMode>(e, true));
                        else if (setting == OsuSetting.HUDVisibilityMode) config.SetValue(setting, Enum.Parse<osu.Game.Configuration.HUDVisibilityMode>(e, true));
                        else if (setting == OsuSetting.SongSelectSortingMode) config.SetValue(setting, Enum.Parse<osu.Game.Screens.Select.Filter.SortMode>(e, true));
                        else throw new ArgumentException($"--setting {name}={e}: no enum parser for this setting.");
                    }
                    else if (typed is bool b) config.SetValue(setting, b);
                    else
                    {
                        // a double-typed setting (UIHoldActivationDelay, AudioOffset) is a Bindable<double>: SetValue<float> throws on it
                        try { config.SetValue(setting, (float)typed); }
                        catch (Exception) { config.SetValue(setting, (double)(float)typed); }
                    }
                }
            }
        }

        /// <summary>--hold-button: OsuSetting.AlwaysShowHoldForMenuButton on (the hold-for-menu button shows without a pointer move).</summary>
        public static bool HoldButton;

        static void applyScalingOptions(OsuConfigManager LocalConfig)
        {
            var inv = System.Globalization.CultureInfo.InvariantCulture;

            if (Scaling != null)
            {
                LocalConfig.SetValue(OsuSetting.Scaling, Enum.Parse<ScalingMode>(Scaling, true));

                if (ScalingRect != null)
                {
                    double[] r = ScalingRect.Split(',').Select(t => double.Parse(t, inv)).ToArray();
                    if (r.Length != 4) throw new ArgumentException($"--scaling-rect must be x,y,w,h, got {ScalingRect}.");
                    LocalConfig.SetValue(OsuSetting.ScalingSizeX, (float)r[2]);
                    LocalConfig.SetValue(OsuSetting.ScalingSizeY, (float)r[3]);
                    LocalConfig.SetValue(OsuSetting.ScalingPositionX, r[2] < 1 ? (float)(r[0] / (1 - r[2])) : 0.5f);
                    LocalConfig.SetValue(OsuSetting.ScalingPositionY, r[3] < 1 ? (float)(r[1] / (1 - r[3])) : 0.5f);
                }
            }

            if (HoldButton)
                LocalConfig.SetValue(OsuSetting.AlwaysShowHoldForMenuButton, true);

            if (BeatmapSkins != null)
                LocalConfig.SetValue(OsuSetting.BeatmapSkins, BeatmapSkins.Value);

            if (BeatmapColours != null)
                LocalConfig.SetValue(OsuSetting.BeatmapColours, BeatmapColours.Value);
        }

        /// <summary>--beatmap-skins on|off and --beatmap-colours on|off: OsuSetting.BeatmapSkins and BeatmapColours (lazer's default is on for both).</summary>
        public static bool? BeatmapSkins;

        public static bool? BeatmapColours;

        /// <summary>--playfield-only (pixel compare of the playfield): the background and the HUD are not drawn, so a pixel compare sees the ruleset's playfield (hit objects, cursor and trail) over black.</summary>
        public static bool PlayfieldOnly;

        /// <summary>--audio-wav out.wav (player target, no --pixels): lazer's own mixed output of the stepped play as a WAV (UiAudioTap.cs); --audio-file is the map's music (a real BASS track).</summary>
        public static string? AudioWav;

        public static string? AudioFile;

        /// <summary>--mods HD+FL (player targets): mods played together with the autoplay (lazer's gameplay mods of the replay).</summary>
        public static string? ExtraMods;

        /// <summary>--scores N (song-select targets): N made-up local scores of the first difficulty are written to the scratch realm (the details area's Ranking tab lists them).
        /// Fixed users, ranks, totals and mods; the dates are about 3.5 days, 2.5 hours and 200 days old, so the rows read "3 days ago", "2 hours ago" and "6 months ago".</summary>
        public static string? ExtraScores;

        /// <summary>--collections N (song-select targets): N collections are written to the scratch realm (the collection dropdown lists them). Their names are the first N of a fixed list;
        /// collection i holds every third imported difficulty (by MD5 hash, ordinal), starting at i % 3, so each holds some of them.</summary>
        public static string? ExtraCollections;

        /// <summary>--import-collection-db file (collections-dialog only): seed the scratch realm with the StableCollectionsCommand collections
        /// ("Favourites" with one md5 shared with the file and one not, and "Other", fixed GUIDs), run lazers real
        /// LegacyCollectionImporter.Import over the file, then show the dialog over the merged realm (see CollectionsDialogTarget.cs).</summary>
        public static string? ImportCollectionDb;

        /// <summary>--replay frames.json (player targets): the play is these frames (a `perturb` or `autoplay` file) instead of the autoplay's own, so objects can be missed.</summary>
        public static string? ReplayFile;

        /// <summary>The `results` target gives its made-up score a deterministic spread of hit events over the map's circles (`--hit-events`), so the
        /// statistics panel has a timing distribution and an accuracy heatmap. Offset k: ((k*37)%61)-30, position: the object's stacked end position
        /// plus ((k*13)%41-20, (k*29)%37-18); the result follows |offset| (Great under 25, Ok under 50, else Meh); the last object is the previous event's.</summary>
        public static bool SyntheticHitEvents;

        /// <summary>--reference-score hits:mean (player-loader): <c>SessionStatics.LastLocalUserScore</c> holds a score of the loaded map with `hits` timed hit events
        /// (lazer's BeatmapOffsetControl shows its "Previous play" graph for such a score). Offset k: mean + 2*((k%41)-20), so a whole number of 41-event cycles has exactly that
        /// mean; the result follows |offset| (Great under 25, Ok under 50, else Meh); the hit object is the map's k-th circle (cycling).</summary>
        public static string? ReferenceScore;

        /// <summary>--offset-step delta@time (player-loader): at that time (ms after the screen is ready) the loader's BeatmapOffsetControl.Current.Value moves by delta (a slider drag or an offset key).</summary>
        public static string? OffsetStep;
        /// <summary>--pause-at ms (player targets): Player.Pause() is called at that time (the real pause, which a replay-less play allows).</summary>
        public static double? PauseAt;

        /// <summary>--window-inactive (player-loader): GameHost.IsActive is held false for the whole run, as when the window is in the background; the loader then reads not-ready and shows "Loading paused...".</summary>
        public static bool WindowInactive;

        /// <summary>--results-flair (results): the screen is shown as after a play (a Player is cached for it, as <c>ResultsScreen.player</c> resolves), so the score panel plays its flair (the accuracy circle and the 3 s roll of the counters) and the retry button exists.</summary>
        public static bool ResultsFlair;
        /// Two local results and a stepped clock that waits for asynchronous guest textures.
        public static bool ResultsPanels;
        /// <summary>--results-stats: keep game time fixed during a single score's asynchronous statistics loads.</summary>
        public static bool ResultsStats;
        public static bool ScoreRefresh, SetDeletion, MusicNavigation;

        /// <summary>--window-active-at ms (with --window-inactive): the window is active again from that time (ms after the screen is ready).</summary>
        public static double? WindowActiveAt;

        /// <summary>--freeze-player-load (player-loader): the stepped clock stands still while the loader's player is loading, so the load takes no screen time and a run is the same every time (without it the player's load ends at a wall-clock moment).</summary>
        public static bool FreezePlayerLoad;

        /// <summary>--set-folder DIR (player targets): the files of DIR (the map's .osu given by --map, its pictures, sounds and skin.ini) are zipped into an .osz and imported into the scratch realm, and the player plays that imported set, so lazer's own
        /// <c>LegacyBeatmapSkin</c> and <c>BeatmapSkinProvidingContainer</c> serve the map's own skin files (a bare .osu has none).</summary>
        public static string? SetFolder;

        /// <summary>--skin-folder DIR (player targets): the files of DIR (images, skin.ini) are zipped into an .osk, imported into the scratch realm as a user skin and selected in place of --skin, so lazer's own <c>LegacySkin</c> reads them and
        /// <c>SkinManager</c> falls back to the classic skin for what they lack.</summary>
        public static string? SkinFolder;

        private static List<HitEvent> referenceHitEvents(WorkingBeatmap working, osu.Game.Rulesets.RulesetInfo ruleset, int hits, double mean)
        {
            var playable = working.GetPlayableBeatmap(ruleset);
            var circles = playable.HitObjects.OfType<osu.Game.Rulesets.Osu.Objects.HitCircle>().ToList();
            var events = new List<HitEvent>();

            for (int k = 0; k < hits; k++)
            {
                double offset = mean + 2 * (k % 41 - 20);
                var result = Math.Abs(offset) < 25 ? HitResult.Great : Math.Abs(offset) < 50 ? HitResult.Ok : HitResult.Meh;
                var o = circles[k % circles.Count];
                events.Add(new HitEvent(offset, 1.0, result, o, k > 0 ? circles[(k - 1) % circles.Count] : null, o.StackedEndPosition));
            }

            return events;
        }

        private static List<HitEvent> syntheticHitEvents(WorkingBeatmap working, osu.Game.Rulesets.RulesetInfo ruleset)
        {
            var playable = working.GetPlayableBeatmap(ruleset);
            var timed = new List<osu.Game.Rulesets.Osu.Objects.OsuHitObject>();

            foreach (var o in playable.HitObjects.Cast<osu.Game.Rulesets.Osu.Objects.OsuHitObject>())
            {
                if (o is osu.Game.Rulesets.Osu.Objects.Slider slider)
                    timed.AddRange(slider.NestedHitObjects.OfType<osu.Game.Rulesets.Osu.Objects.OsuHitObject>().Where(n => n is osu.Game.Rulesets.Osu.Objects.HitCircle && n is not osu.Game.Rulesets.Osu.Objects.SliderTailCircle));
                else if (o is osu.Game.Rulesets.Osu.Objects.HitCircle)
                    timed.Add(o);
            }

            var events = new List<HitEvent>();
            osu.Game.Rulesets.Objects.HitObject? last = null;

            for (int k = 0; k < timed.Count; k++)
            {
                double offset = (k * 37) % 61 - 30;
                var result = Math.Abs(offset) < 25 ? HitResult.Great : Math.Abs(offset) < 50 ? HitResult.Ok : HitResult.Meh;
                var position = timed[k].StackedEndPosition + new Vector2((k * 13) % 41 - 20, (k * 29) % 37 - 18);
                events.Add(new HitEvent(offset, 1.0, result, timed[k], last, position));
                last = timed[k];
            }

            return events;
        }

        /// <summary>The frames of a `perturb` or `autoplay` file as a replay (as the `judge` command reads them).</summary>
        private static osu.Game.Replays.Replay readReplay(string path)
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(path));
            var replay = new osu.Game.Replays.Replay();

            foreach (JsonElement f in doc.RootElement.GetProperty("frames").EnumerateArray())
            {
                var actions = new List<osu.Game.Rulesets.Osu.OsuAction>();
                if (f.GetProperty("left").GetBoolean()) actions.Add(osu.Game.Rulesets.Osu.OsuAction.LeftButton);
                if (f.GetProperty("right").GetBoolean()) actions.Add(osu.Game.Rulesets.Osu.OsuAction.RightButton);

                replay.Frames.Add(new osu.Game.Rulesets.Osu.Replays.OsuReplayFrame(f.GetProperty("time").GetDouble(),
                    new Vector2(f.GetProperty("x").GetSingle(), f.GetProperty("y").GetSingle()), actions.ToArray()));
            }

            return replay;
        }

        public static void Run(string target, string? mapPath, Size size, double[] times, double stepMs, int maxDepth, bool onlyPresent, string skin, string outPath, bool pixels = false, string renderer = "d3d11", string windowMode = "hidden", string? scriptPath = null, bool trace = false, string? importMaps = null)
        {
            if (ScoreRefresh && (target != "song-select" || ExtraScores != "3" || pixels))
                throw new ArgumentException("--score-refresh requires ui-tree song-select --scores 3 without --pixels.");
            if (ResultsStats && (target != "results" || !SyntheticHitEvents || ResultsPanels || pixels))
                throw new ArgumentException("--results-stats requires ui-tree results --hit-events without --results-panels or --pixels.");
            if (ResultsPanels && (target != "results" || pixels))
                throw new ArgumentException("--results-panels requires ui-tree results without --pixels.");

            if (!SKINS.Contains(skin))
                throw new ArgumentException($"ui-tree: unknown skin {skin}. Skins: {string.Join(", ", SKINS)}.");

            if (!TARGETS.Contains(target))
                throw new ArgumentException($"ui-tree: unknown target {target}. Targets: {string.Join(", ", TARGETS)}.");

            bool needsMap = target is "hud" or "player" or "player-loader" or "results" or "results-graph" or "song-select" or "song-select-footer" or "song-select-options" or "pause" or "pause-menu" or "resume" or "fail" or "mod-select";

            if (needsMap && mapPath == null)
                throw new ArgumentException($"ui-tree: target {target} needs --map <map.osu>.");

            if (Environment.GetEnvironmentVariable("ORACLE_NO_SEED") == null) SeedFrameworkRng(20261204);

            LoadedMap? map = mapPath != null ? LoadedMap.Load(mapPath, null) : null;

            // a script makes the run a scripted one (its own input handler, the event trace); --trace alone records the trace of a run without input
            InputScript? script = scriptPath != null ? InputScript.Load(Path.GetFullPath(scriptPath)) : null;
            bool traceOn = script != null || trace;
            ScriptedInputHandler? scriptInput = traceOn ? new ScriptedInputHandler() : null;
            string[] extraMaps = (importMaps ?? "").Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).Select(p => string.Join('+', p.Split('+').Select(q => Path.GetFullPath(q)))).ToArray();

            if (MusicNavigation && (target != "song-select" || pixels || SetDeletion || ScoreRefresh || times.Length != 1))
                throw new ArgumentException("--music-navigation requires one headless song-select snapshot.");
            if (SetDeletion && (target != "song-select" || pixels || extraMaps.Length != 2 || ScoreRefresh))
                throw new ArgumentException("--set-deletion requires a headless song-select with two --import-maps and no --score-refresh.");
            if (extraMaps.Length > 0 && target is not ("song-select" or "song-select-footer" or "song-select-options"))
                throw new ArgumentException("ui-tree: --import-maps is only for the song-select target.");

            if (ImportCollectionDb != null && target != "collections-dialog")
                throw new ArgumentException("ui-tree: --import-collection-db is only for the collections-dialog target.");
            if (ImportCollectionDb != null && !File.Exists(ImportCollectionDb))
                throw new ArgumentException($"ui-tree: --import-collection-db file not found: {ImportCollectionDb}");

            if (traceOn) UiTrace.Install();
            if (AudioWav != null)
            {
                if (target != "player" || pixels) throw new ArgumentException("ui-tree --audio-wav: only for the player target without --pixels.");
                UiAudioTap.Enabled = true;
                UiAudioTap.AudioFile = AudioFile != null ? Path.GetFullPath(AudioFile) : null;
                UiAudioTap.WavPath = Path.GetFullPath(AudioWav);
                UiAudioTap.Install();
            }
            // Only pixel captures: the fixed load order moves tree floats by ~1e-5 px, and trees already repeat run to run.
            if (pixels) UiDeterminism.Install();
            UiAtlasLog.InstallIfRequested();

            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-ui-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            if (File.Exists(absOut)) File.Delete(absOut);

            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null)
                osu.Framework.Logging.Logger.NewEntry += e => { if (e.Level >= osu.Framework.Logging.LogLevel.Important && !e.Message.StartsWith("Could not load localisations")) Console.Error.WriteLine($"[log] {e.Message} {e.Exception}"); };

            UiGame game;
            string? rendererText = null, windowText = null, captureError = null;
            var wall = System.Diagnostics.Stopwatch.StartNew();

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new UiGame(target, map, mapPath == null ? null : Path.GetFullPath(mapPath, oldCwd), times, maxDepth, onlyPresent, skin) { Script = script, ExtraMaps = extraMaps, TraceOn = traceOn };

                GameHost host;
                string name = "lazer-oracle-ui-" + Guid.NewGuid().ToString("N");

                if (pixels)
                {
                    var shot = new UiShotHost(name, stepMs, size, renderer, windowMode);
                    game.ShotHost = shot;
                    game.PngBase = Path.Combine(Path.GetDirectoryName(absOut) ?? ".", Path.GetFileNameWithoutExtension(absOut));
                    host = shot;
                }
                else
                    host = new UiHost(name, stepMs, size);

                var stepHost = (IUiStepHost)host;
                stepHost.OnStep = _ => game.OnHostStep();
                stepHost.Input = scriptInput;
                game.StepMs = stepMs;
                game.FreezeHost = stepHost;
                host.Run(game);

                if (game.ShotHost != null)
                {
                    rendererText = game.ShotHost.RendererDescription;
                    windowText = $"{windowMode}, client {game.ShotHost.LastWindowSize.Width}x{game.ShotHost.LastWindowSize.Height}";
                    captureError = game.ShotHost.CaptureError;
                }

                // lazer's own Dispose of a half-loaded screen can throw (e.g. ReplayFailIndicator while its player was still loading); the snapshots are already taken
                try { host.Dispose(); }
                catch (Exception e) { Console.Error.WriteLine($"ui-tree: note: disposing the host threw {e.GetType().Name} (ignored, snapshots were taken)"); }
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("ui-tree failed: " + game.Failure);

            if (UiTrace.HookError != null)
                throw new InvalidOperationException("ui-tree: a trace hook failed (the trace cannot be trusted): " + UiTrace.HookError);

            if (script != null && game.ScriptNext < script.Events.Count)
                throw new InvalidOperationException($"ui-tree: the run ended before the script was used up ({game.ScriptNext} of {script.Events.Count} events injected; the last snapshot time is before the last event).");

            if (game.Snapshots.Count != times.Length && !UiAudioTap.Enabled)
                throw new InvalidOperationException($"ui-tree: the host ended after {game.Snapshots.Count} of {times.Length} snapshots");

            if (captureError != null)
                throw new InvalidOperationException("ui-tree --pixels: capture failed: " + captureError);

            if (UiAudioTap.Enabled)
                UiAudioTap.Write(UiAudioTap.WavPath!, "\"map_md5\": " + JsonOut.Str(map!.Md5) + ", \"mods\": " + JsonOut.StrArray(map.ModCodes) + ", \"step_ms\": " + JsonSerializer.Serialize(stepMs));

            write(absOut, target, map, size, stepMs, game, wall.ElapsedMilliseconds, rendererText, windowText);
        }

        private static void write(string path, string target, LoadedMap? map, Size size, double stepMs, UiGame game, long wallMs, string? renderer, string? window)
        {
            var sb = new StringBuilder();
            sb.Append("{\n");
            sb.Append("  \"schema\": 1,\n");
            sb.Append("  \"lazer_version\": ").Append(JsonOut.Str(LoadedMap.LazerVersion)).Append(",\n");
            sb.Append("  \"target\": ").Append(JsonOut.Str(target)).Append(",\n");
            sb.Append("  \"size\": [").Append(size.Width).Append(", ").Append(size.Height).Append("],\n");
            sb.Append("  \"step_ms\": ").Append(JsonSerializer.Serialize(stepMs)).Append(",\n");
            sb.Append("  \"map_md5\": ").Append(map == null ? "null" : JsonOut.Str(map.Md5)).Append(",\n");
            sb.Append("  \"skin\": ").Append(JsonOut.Str(game.SkinName)).Append(",\n");
            sb.Append("  \"root\": ").Append(JsonOut.Str(game.RootDescription)).Append(",\n");
            if (renderer != null) sb.Append("  \"renderer\": ").Append(JsonOut.Str(renderer)).Append(",\n");
            if (window != null) sb.Append("  \"window\": ").Append(JsonOut.Str(window)).Append(",\n");
            sb.Append("  \"wall_ms\": ").Append(wallMs).Append(",\n");

            if (game.TraceOn)
            {
                sb.Append("  \"trace_version\": 1,\n");
                if (game.Script != null) sb.Append("  \"input_script\": ").Append(JsonOut.Str(Path.GetFileName(game.Script.Path))).Append(",\n");
            }

            sb.Append("  \"snapshots\": [");

            for (int i = 0; i < game.Snapshots.Count; i++)
            {
                Snapshot s = game.Snapshots[i];
                sb.Append(i == 0 ? "\n    {" : ",\n    {");
                sb.Append("\"time\": ").Append(JsonSerializer.Serialize(s.Time));
                sb.Append(", \"host_time\": ").Append(JsonSerializer.Serialize(s.HostTime));
                if (s.GameplayTime != null) sb.Append(", \"gameplay_time\": ").Append(JsonSerializer.Serialize(s.GameplayTime.Value));
                if (s.Png != null) sb.Append(", \"png\": ").Append(JsonOut.Str(s.Png));
                sb.Append(", \"node_count\": ").Append(s.Nodes.Count);
                if (s.Extra != null) sb.Append(", ").Append(s.Extra);
                sb.Append(", \"nodes\": [");

                for (int j = 0; j < s.Nodes.Count; j++)
                {
                    sb.Append(j == 0 ? "\n      " : ",\n      ");
                    sb.Append(s.Nodes[j]);
                }

                sb.Append("\n    ]}");
            }

            sb.Append("\n  ]");

            if (game.TraceOn)
            {
                // the script is part of the file: input and trace belong together
                if (game.Script != null)
                {
                    sb.Append(",\n  \"script\": [");
                    for (int i = 0; i < game.Script.Events.Count; i++)
                        sb.Append(i == 0 ? "\n    " : ",\n    ").Append(game.Script.Events[i].Raw);
                    sb.Append("\n  ]");
                }

                var lines = UiTrace.Lines();
                sb.Append(",\n  \"trace\": [");
                for (int i = 0; i < lines.Count; i++)
                    sb.Append(i == 0 ? "\n    " : ",\n    ").Append(lines[i]);
                sb.Append(lines.Count == 0 ? "]" : "\n  ]");
            }

            sb.Append("\n}\n");

            string text = sb.ToString();
            using (JsonDocument.Parse(text)) { }

            string? dir = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.WriteAllText(path, text, new UTF8Encoding(false));
        }

        public sealed class Snapshot
        {
            public double Time, HostTime;
            public double? GameplayTime;
            public string? Png;
            public List<string> Nodes = new List<string>();
            /// <summary>Raw JSON members (without braces) a target adds next to the nodes, e.g. <c>"visualiser": [...]</c>.</summary>
            public string? Extra;
        }

        /// <summary>A fixed spectrum for LogoVisualisation.AddAmplitudeSource: bin i is 0.1 + 0.8 * ((i * 37) % 256) / 255 (float maths, as the Rust side computes it).</summary>
        private sealed class FixedAmplitudes : osu.Framework.Audio.IHasAmplitudes
        {
            public osu.Framework.Audio.Track.ChannelAmplitudes CurrentAmplitudes { get; }

            public FixedAmplitudes()
            {
                var f = new float[osu.Framework.Audio.Track.ChannelAmplitudes.AMPLITUDES_SIZE];
                for (int i = 0; i < f.Length; i++)
                    f[i] = 0.1f + 0.8f * (((i * 37) % 256) / 255f);
                CurrentAmplitudes = new osu.Framework.Audio.Track.ChannelAmplitudes(0, 0, f);
            }
        }

        /// <summary>An IClock that reads a function (the intro sequence's clock: milliseconds since the dump started).</summary>
        private sealed class FuncClock : osu.Framework.Timing.IClock
        {
            private readonly Func<double> now;
            public FuncClock(Func<double> now) { this.now = now; }
            public double CurrentTime => now();
            public double Rate => 1;
            public bool IsRunning => true;
        }

        /// <summary>A headless host whose game clock moves by exactly one fixed step per update frame, and whose window has the requested size.</summary>
        private sealed class UiHost : HeadlessGameHost, IUiStepHost
        {
            private sealed class StepClock : osu.Framework.Timing.IClock
            {
                private double time;
                public double CurrentTime => time;
                public double Rate => 1;
                public bool IsRunning => true;
                public void Advance(double ms) => time += ms;
                public void Seek(double absoluteMs) => time = absoluteMs;
            }

            private readonly StepClock clock = new StepClock();
            private readonly osu.Framework.Timing.FramedClock framed;
            private readonly double stepMs;
            private readonly Size size;

            public Action<double>? OnStep { get; set; }

            void IUiStepHost.SeekTo(double absoluteMs) => clock.Seek(absoluteMs);

            /// <summary>While true the game clock does not move: async loads run in real time, so without this the clock would be at a different place every time a screen finished loading.</summary>
            public volatile bool Frozen = true;
            bool IUiStepHost.Frozen { get => Frozen; set => Frozen = value; }
            public long UpdateFrames { get; private set; }
            void IUiStepHost.Exit() => Exit();

            public ScriptedInputHandler? Input { get; set; }

            protected override IEnumerable<osu.Framework.Input.Handlers.InputHandler> CreateAvailableInputHandlers()
                => Input != null ? new osu.Framework.Input.Handlers.InputHandler[] { Input } : Array.Empty<osu.Framework.Input.Handlers.InputHandler>();

            public UiHost(string name, double stepMs, Size size)
                : base(name, new HostOptions(), realtime: false)
            {
                this.stepMs = stepMs;
                this.size = size;
                framed = new osu.Framework.Timing.FramedClock(clock);
            }

            protected override osu.Framework.Timing.IFrameBasedClock SceneGraphClock => framed;

            protected override void SetupConfig(IDictionary<FrameworkSetting, object> defaultOverrides)
            {
                // The window size of a headless host is this setting (GameHost.UpdateFrame sets Root.Size from it when there is no window).
                defaultOverrides[FrameworkSetting.WindowedSize] = size;
                // the audio tap needs the audio thread's frame to run in the host loop, in the same order every time
                if (UiAudioTap.Enabled) defaultOverrides[FrameworkSetting.ExecutionMode] = ExecutionMode.SingleThread;
                base.SetupConfig(defaultOverrides);
            }

            protected override void SetupForRun()
            {
                base.SetupForRun();

                var prop = typeof(osu.Framework.Development.DebugUtils).GetProperty("RealtimeClock", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)
                           ?? throw new InvalidOperationException("osu-framework has no DebugUtils.RealtimeClock any more");
                prop.SetValue(null, clock);
            }

            public double HostTime => clock.CurrentTime;
            public osu.Framework.Timing.IClock StepSource => clock;

            protected override void UpdateFrame()
            {
                if (!Frozen) clock.Advance(stepMs);
                framed.ProcessFrame();
                UpdateFrames++;
                OnStep?.Invoke(stepMs);
                base.UpdateFrame();
            }
        }

        private sealed class SteppedTrack : osu.Game.Tests.Visual.OsuTestScene.ClockBackedTestWorkingBeatmap.TrackVirtualManual
        {
            public SteppedTrack(osu.Framework.Timing.IFrameBasedClock reference, double length)
                : base(reference)
            {
                Length = length;
            }

            public void StepNow() => UpdateState();
        }

        private partial class UiGame : OsuGameBase
        {
            private readonly string target;
            private readonly LoadedMap? map;
            private readonly string? mapFile;
            private readonly double[] times;
            private readonly int maxDepth;
            private readonly bool onlyPresent;
            private readonly string skin;

            public double StepMs;
            internal IUiStepHost? FreezeHost;
            internal UiShotHost? ShotHost;
            public string? PngBase;
            public string? Failure;
            public string RootDescription = "";
            public string SkinName => skin;
            public readonly List<Snapshot> Snapshots = new List<Snapshot>();
            private readonly List<SteppedTrack> tracks = new List<SteppedTrack>();

            private Drawable? root;
            private Func<Drawable>? dumpRoot;
            private Func<bool> ready = () => true;
            private Action? onStart;
            private Func<bool>? catchUpPending;
            private Func<bool>? finishCatchUp;
            private Func<double?> gameplayTime = () => null;
            private Func<string?>? snapshotExtra;

            private OsuScreenStack? stack;
            private osu.Game.Overlays.Mods.ModSelectOverlay? modOverlay;
            private double? startHostTime;
            private int next;
            private bool exiting;
            private Action? deferredPush;
            private Func<bool>? setImportDone;
            private Action? offsetStepAction;
            private double offsetStepAt;
            private Action? pauseAction;
            private double pauseAt;
            private int updates;
            private long wallStart;

            /// <summary>
            /// The gameplay clock smooths the track time with an InterpolatingFramedClock that has its own real-time stopwatch;
            /// it is replaced by the host's step clock (same as JudgeCommand), so the gameplay time depends on the steps only.
            /// </summary>
            private static void removeRealTimeFromGameplayClock(GameplayClockContainer container, osu.Framework.Timing.IClock stepSource)
            {
                const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;

                object beatmapClock = typeof(GameplayClockContainer).GetField("GameplayClock", any)?.GetValue(container)
                                      ?? throw new InvalidOperationException("GameplayClockContainer.GameplayClock not found");
                object interpolating = typeof(FramedBeatmapClock).GetField("interpolatedTrack", any)?.GetValue(beatmapClock)
                                       ?? throw new InvalidOperationException("FramedBeatmapClock.interpolatedTrack not found");
                var field = typeof(osu.Framework.Timing.InterpolatingFramedClock).GetField("realtimeClock", any)
                            ?? throw new InvalidOperationException("InterpolatingFramedClock.realtimeClock not found");
                field.SetValue(interpolating, new osu.Framework.Timing.FramedClock(stepSource));
            }

            public void StepTracks()
            {
                SteppedTrack[] copy;
                lock (tracks) copy = tracks.ToArray();
                foreach (var t in copy) t.StepNow();
            }


            public UiGame(string target, LoadedMap? map, string? mapFile, double[] times, int maxDepth, bool onlyPresent, string skin)
            {
                this.skin = skin;
                this.target = target;

                // the menu fetches news banners and tips from the internet through the real API object; the dummy one answers nothing
                if (target.StartsWith("main-menu", StringComparison.Ordinal) || target == "toolbar" || target == "profile")
                {
                    var dummy = new osu.Game.Online.API.DummyAPIAccess();
                    // an offline lazer's user is its GuestUser (APIAccess.cs, internal); the dummy's "Local user" would fetch its avatar from the network
                    if (target == "toolbar")
                        dummy.LocalUser.Value = new osu.Game.Online.API.Requests.Responses.APIUser { Username = "Guest", Id = osu.Game.Online.API.Requests.Responses.APIUser.SYSTEM_USER_ID };
                    API = dummy;
                }
                this.map = map;
                this.mapFile = mapFile;
                this.times = times;
                this.maxDepth = maxDepth;
                this.onlyPresent = onlyPresent;
            }

            // Same container lazer's OsuGame uses (OsuGame.CreateScalingContainer): 1024x768 target size, UI scale 1, so the layout equals the real game.
            protected override Container CreateScalingContainer() => new ScalingContainer(ScalingMode.Everything);

            protected override void LoadComplete()
            {
                base.LoadComplete();
                wallStart = Environment.TickCount64;

                // lazer's built-in skins (the legacy ones are the "Classic" and "Retro" skins from osu.Game.Resources)
                SkinManager.CurrentSkinInfo.Value = skin switch
                {
                    "argon" => osu.Game.Skinning.ArgonSkin.CreateInfo().ToLiveUnmanaged(),
                    "argon-pro" => osu.Game.Skinning.ArgonProSkin.CreateInfo().ToLiveUnmanaged(),
                    "triangles" => osu.Game.Skinning.TrianglesSkin.CreateInfo().ToLiveUnmanaged(),
                    "classic" => osu.Game.Skinning.DefaultLegacySkin.CreateInfo().ToLiveUnmanaged(),
                    "retro" => osu.Game.Skinning.RetroSkin.CreateInfo().ToLiveUnmanaged(),
                    _ => throw new ArgumentException($"ui-tree: unknown skin {skin}. Skins: argon, argon-pro, triangles, classic, retro."),
                };

                if (SkinFolder != null)
                {
                    string skinOsk = Path.Combine(Environment.CurrentDirectory, "oracle-skin.osk");
                    if (File.Exists(skinOsk)) File.Delete(skinOsk);
                    using (var zip = System.IO.Compression.ZipFile.Open(skinOsk, System.IO.Compression.ZipArchiveMode.Create))
                        foreach (string f in Directory.EnumerateFiles(SkinFolder, "*", SearchOption.AllDirectories).OrderBy(x => x, StringComparer.Ordinal))
                            System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, f, Path.GetRelativePath(SkinFolder, f).Replace(Path.DirectorySeparatorChar, '/'));
                    var imported = SkinManager.Import(new ImportTask(skinOsk)).GetAwaiter().GetResult();
                    SkinManager.CurrentSkinInfo.Value = imported;
                }

                if (map != null)
                {
                    if (UiAudioTap.Enabled && UiAudioTap.AudioFile != null)
                        map.Working.TrackFactory = length => UiAudioTap.MakeTrack(Audio, UiAudioTap.AudioFile);
                    else
                        map.Working.TrackFactory = length => { var t = new SteppedTrack(Clock, length); tracks.Add(t); return t; };
                    map.Working.LoadTrack();
                    if (UiAudioTap.Enabled)
                    {
                        var ci = System.Globalization.CultureInfo.InvariantCulture;
                        // --audio-music-volume 0: the music plays (so the clock is the same) but is not heard: the hit sounds alone
                        if (UiAudioTap.MusicVolume != null) Audio.VolumeTrack.Value = UiAudioTap.MusicVolume.Value;
                        UiAudioTap.Volumes = ("{\"master\": " + Audio.Volume.Value.ToString("R", ci) + ", \"track\": " + Audio.VolumeTrack.Value.ToString("R", ci) + ", \"effect\": " + Audio.VolumeSample.Value.ToString("R", ci) + ", \"hitsound\": " + LocalConfig.Get<double>(OsuSetting.HitsoundVolume).ToString("R", ci) + "}");
                    }
                    Beatmap.Value = map.Working;
                    Ruleset.Value = map.Ruleset.RulesetInfo;

                    if (SetFolder != null)
                    {
                        // the map's own folder as lazer would have it: imported as an .osz, so its beatmap skin reads the set's files from the (scratch) realm
                        string setOsz = Path.Combine(Environment.CurrentDirectory, "oracle-set.osz");
                        string root = Path.GetFullPath(SetFolder);
                        using (var zip = System.IO.Compression.ZipFile.Open(setOsz, System.IO.Compression.ZipArchiveMode.Create))
                            foreach (string f in Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories).OrderBy(x => x, StringComparer.Ordinal))
                                System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, f, Path.GetRelativePath(root, f).Replace(Path.DirectorySeparatorChar, '/'));

                        // the import runs on background threads and finishes in a later update: the screen is pushed after that (see Update)
                        var setImport = BeatmapManager.Import(new ImportTask(setOsz));
                        string wantMd5 = map.Md5;
                        setImportDone = () =>
                        {
                            if (!setImport.IsCompleted) return false;
                            if (setImport.IsFaulted) throw setImport.Exception!;
                            var setId = setImport.Result?.ID ?? throw new InvalidOperationException("--set-folder: the import produced no beatmap set");
                            var importedSet = BeatmapManager.GetAllUsableBeatmapSets().FirstOrDefault(x => x.ID == setId) ?? throw new InvalidOperationException("--set-folder: the import produced no beatmap set");
                            var info = importedSet.Beatmaps.FirstOrDefault(b => b.MD5Hash == wantMd5) ?? throw new InvalidOperationException($"--set-folder: no beatmap of the imported set has the md5 {wantMd5} of --map");
                            var importedWorking = BeatmapManager.GetWorkingBeatmap(info);
                            // the stepped, bare-file working beatmap keeps playing (its clock is deterministic); only its skin is the imported set's
                            map.Working.BeatmapSkin = importedWorking.Skin;
                            return true;
                        };
                    }
                }

                switch (target)
                {
                    case "argon-accuracy":
                    {
                        var sp = new ScoreProcessor(new OsuRuleset());
                        sp.Accuracy.Value = 1;
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[] { (typeof(ScoreProcessor), sp) },
                            Child = root = new ArgonAccuracyCounter { Anchor = Anchor.Centre, Origin = Anchor.Centre },
                        });
                        onStart = () => sp.Accuracy.Value = 0.9654;
                        RootDescription = "ArgonAccuracyCounter, accuracy 100% then set to 96.54% at t=0 (RollingDuration 250 ms)";
                        break;
                    }

                    case "argon-combo":
                    {
                        var sp = new ScoreProcessor(new OsuRuleset());
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[] { (typeof(ScoreProcessor), sp) },
                            Child = root = new ArgonComboCounter { Anchor = Anchor.Centre, Origin = Anchor.Centre },
                        });
                        onStart = () => sp.Combo.Value = 42;
                        RootDescription = "ArgonComboCounter, combo 0 then set to 42 at t=0";
                        break;
                    }

                    case "hud":
                    case "pause":
                    case "player":
                    case "player-loader":
                    {
                        applyScalingOptions(LocalConfig);
                        applySettings(LocalConfig);
                        var extraMods = LoadedMap.ParseModCodes(ExtraMods).Select(code => LoadedMap.CreateModWithSettings(new OsuRuleset(), code)).ToArray();
                        SelectedMods.Value = new osu.Game.Rulesets.Mods.Mod[] { new OsuModAutoplay() }.Concat(extraMods).ToArray();
                        stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
                        // OsuGame wraps the screen stack in ScalingContainer(ExcludeOverlays); the Everything one is the host's (CreateScalingContainer)
                        if (target == "player-loader" && Environment.GetEnvironmentVariable("ORACLE_LOADER_LOGO") == "1")
                        {
                            // Pass in a visible, untracked song-select logo. PlayerLoader and LogoTrackingContainer
                            // drive every subsequent transform on the shared logo above the stack.
                            var logo = new osu.Game.Screens.Menu.OsuLogo
                            {
                                RelativePositionAxes = Axes.Both,
                                Position = new osuTK.Vector2(0.9443359375f, 0.953125f),
                                Scale = new osuTK.Vector2(0.4f),
                            };
                            var music = new osu.Game.Overlays.MusicController();
                            var above = new Container { RelativeSizeAxes = Axes.Both };
                            logo.SetupDefaultContainer(above);
                            Add(new DependencyProvidingContainer
                            {
                                RelativeSizeAxes = Axes.Both,
                                CachedDependencies = new (Type, object)[]
                                {
                                    (typeof(osu.Game.Screens.Menu.OsuLogo), logo),
                                    (typeof(osu.Game.Overlays.MusicController), music),
                                },
                                Children = new Drawable[] { music, stack, above },
                            });
                            dumpRoot = () => logo;
                        }
                        else if (Scaling != null && Scaling.Equals("ExcludeOverlays", StringComparison.OrdinalIgnoreCase))
                            Add(new ScalingContainer(ScalingMode.ExcludeOverlays) { Child = stack });
                        else
                            Add(stack);
                        if (HudOnly || PlayfieldOnly)
                        {
                            // --hud-only / --playfield-only: the screen's background is not drawn, so a pixel compare sees the HUD (or the playfield) over black
                            var bgStack = (Drawable)typeof(OsuScreenStack).GetField("backgroundScreenStack", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(stack)!;
                            bgStack.Alpha = 0;
                            bgStack.AlwaysPresent = true;
                        }

                        // the autoplay score is made here (not inside the player) so its date, shown by the replay overlay ("Played on ..."), is fixed
                        var autoplay = new OsuModAutoplay();
                        var score = osu.Game.Rulesets.Mods.ModExtensions.CreateScoreFromReplayData(autoplay, map!.Working.GetPlayableBeatmap(map.Ruleset.RulesetInfo, new osu.Game.Rulesets.Mods.Mod[] { autoplay }.Concat(extraMods).ToArray()), new osu.Game.Rulesets.Mods.Mod[] { autoplay }.Concat(extraMods).ToArray());
                        score.ScoreInfo.Date = FIXED_DATE;
                        if (ReplayFile != null) score.Replay = readReplay(ReplayFile);
                        var player = new TestReplayPlayer(score, allowPause: true, showResults: false);
                        player.OnLoadComplete += _ => removeRealTimeFromGameplayClock(player.GameplayClockContainer, FreezeHost!.StepSource);
                        if (HudOnly)
                        {
                            // --hud-only: the ruleset (playfield, hit objects, cursor) keeps running but is not drawn; the HUD is its sibling
                            player.OnLoadComplete += _ =>
                            {
                                var rs = (Drawable)typeof(Player).GetProperty("DrawableRuleset", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                rs.Alpha = 0;
                                rs.AlwaysPresent = true;
                            };
                        }

                        if (Environment.GetEnvironmentVariable("ORACLE_HIDE_REPLAY_OVERLAY") == "1")
                        {
                            // the replay overlay's scrolling message ("Watching Autoplay...") crosses the legacy HUD's mod
                            // display; hiding it (kept present, alpha 0) lets a pixel check compare that region too
                            player.OnLoadComplete += _ => UiTreeDump.Visit(player, d =>
                            {
                                if (d.GetType().Name == "ReplayOverlay")
                                {
                                    d.Alpha = 0;
                                    d.AlwaysPresent = true;
                                }
                            });
                        }

                        if (PlayfieldOnly)
                        {
                            // --playfield-only: the HUD and the break overlay (its sibling in the Player) keep running but are not drawn; the ruleset is their sibling
                            player.OnLoadComplete += _ =>
                            {
                                player.HUDOverlay.Alpha = 0;
                                player.HUDOverlay.AlwaysPresent = true;
                                player.BreakOverlay.Alpha = 0;
                                player.BreakOverlay.AlwaysPresent = true;
                            };
                        }

                        if (target == "player-loader")
                        {
                            if (ReferenceScore != null)
                            {
                                string[] rs = ReferenceScore.Split(':');
                                var refScore = new ScoreInfo(map!.Working.BeatmapInfo, map.Ruleset.RulesetInfo) { Date = FIXED_DATE, User = new osu.Game.Online.API.Requests.Responses.APIUser { Username = "oracle", Id = 2 } };
                                refScore.HitEvents = referenceHitEvents(map.Working, map.Ruleset.RulesetInfo, int.Parse(rs[0], System.Globalization.CultureInfo.InvariantCulture), double.Parse(rs[1], System.Globalization.CultureInfo.InvariantCulture));
                                SessionStatics.SetValue(Static.LastLocalUserScore, refScore);
                            }

                            if (OffsetStep != null)
                            {
                                string[] os = OffsetStep.Split('@');
                                double delta = double.Parse(os[0], System.Globalization.CultureInfo.InvariantCulture), at = double.Parse(os[1], System.Globalization.CultureInfo.InvariantCulture);
                                offsetStepAction = () => UiTreeDump.Visit(root!, d => { if (d is osu.Game.Screens.Play.PlayerSettings.BeatmapOffsetControl c) c.Current.Value += delta; });
                                offsetStepAt = at;
                            }

                            var loader = new PlayerLoader(() => player);
                            root = loader;
                            snapshotExtra = () =>
                            {
                                const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
                                var cp = loader.CurrentPlayer;
                                bool rg = (bool)typeof(PlayerLoader).GetProperty("ReadyForGameplay", any)!.GetValue(loader)!;
                                return "\"loader\": {\"player_state\": \"" + (cp?.LoadState.ToString() ?? "none") + "\", \"ready_for_gameplay\": " + (rg ? "true" : "false") + ", \"host_active\": " + (Host.IsActive.Value ? "true" : "false") + "}, \"track\": " + ResultsOracle.LoaderTrackExtra(loader);
                            };
                            ready = () => loader.LoadState >= LoadState.Loaded && loader.IsCurrentScreen() && settled(loader);
                            RootDescription = "PlayerLoader (autoplay of the given map)";
                            deferredPush = () => stack.Push(loader);
                        }
                        else
                        {
                            // the HUD fills itself from async skin loads: zero is the moment its tree stopped growing
                            ready = () => player.LoadState >= LoadState.Loaded && player.IsCurrentScreen() && settled(player.HUDOverlay);
                            gameplayTime = () => player.LoadState >= LoadState.Loaded ? player.GameplayClockContainer.CurrentTime : null;

                            if (target == "hud")
                            {
                                root = player;
                                dumpRoot = () => player.HUDOverlay;
                                RootDescription = "Player.HUDOverlay of an autoplay run (default skin = Argon)";
                                if (Environment.GetEnvironmentVariable("ORACLE_TRACE_COUNTER") == "1")
                                {
                                    // reading only: each change of a rolling score counter's target, with the clocks a transform started now would read
                                    onStart = () =>
                                    {
                                        var rs = (osu.Game.Rulesets.UI.DrawableRuleset)typeof(Player).GetProperty("DrawableRuleset", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                        System.IO.File.AppendAllText(Environment.GetEnvironmentVariable("ORACLE_TRACE_FILE") ?? "oracle-trace.txt", $"TRACE start{System.Environment.NewLine}");
                                        var sp = (osu.Game.Rulesets.Scoring.ScoreProcessor)typeof(Player).GetProperty("ScoreProcessor", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                        var hud = player.HUDOverlay;
                                        sp.TotalScore.ValueChanged += e => System.IO.File.AppendAllText(Environment.GetEnvironmentVariable("ORACLE_TRACE_FILE") ?? "oracle-trace.txt", $"TRACE total -> {e.NewValue} hudClock={hud.Clock.CurrentTime:R} hudTime={hud.Time.Current:R} stable={rs.FrameStableClock.CurrentTime:R} gameplay={player.GameplayClockContainer.CurrentTime:R}{System.Environment.NewLine}");
                                    };
                                }
                            }
                            else if (target == "pause")
                            {
                                root = player;
                                dumpRoot = () => (Drawable)typeof(Player).GetProperty("PauseOverlay", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                onStart = () => { if (!player.Pause()) throw new InvalidOperationException("pause: Player.Pause() refused"); };
                                RootDescription = "Player.PauseOverlay after Player.Pause() at t=0 (autoplay)";
                            }
                            else
                            {
                                root = player;
                                RootDescription = "Player screen (autoplay)";
                                // lazer's own IsBreakTime, the break tracker's period and the flashlight's state at each snapshot
                                List<double[]>? changes = null;
                                if (extraMods.Any(m => m is OsuModBlinds))
                                {
                                    changes = new List<double[]>();
                                    onStart += () => UiPlayerProbe.ObserveBlinds(player, changes);
                                }
                                if (Environment.GetEnvironmentVariable("ORACLE_REQUIRE_CAUGHT_UP") == "1")
                                    onStart += () =>
                                    {
                                        var ruleset = (osu.Game.Rulesets.UI.DrawableRuleset)typeof(Player).GetProperty("DrawableRuleset", anyInstance)!.GetValue(player)!;
                                        catchUpPending = JudgeCommand.WatchReplayCatchUp(ruleset);
                                        finishCatchUp = JudgeCommand.FinishReplayCatchUp(ruleset, catchUpPending);
                                    };
                                snapshotExtra = () => UiPlayerProbe.Extra(player, changes) + playerCursorParticles(player, player.GameplayClockContainer);
                            }

                            if (PauseAt != null)
                            {
                                pauseAt = PauseAt.Value;
                                pauseAction = () => { // a replay cannot be paused (Player.pausingSupportedByCurrentState); the autoplay is made to count as a live play for this one call
                                    var ruleset = (osu.Game.Rulesets.UI.DrawableRuleset)typeof(Player).GetProperty("DrawableRuleset", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                    ruleset.HasReplayLoaded.Value = false;
                                    bool ok = player.Pause(); System.Console.Error.WriteLine($"pause-at: Pause()={ok} paused={player.GameplayClockContainer.IsPaused.Value} time={player.GameplayClockContainer.CurrentTime}"); if (!ok) throw new InvalidOperationException("--pause-at: Player.Pause() refused"); };
                            }

                            deferredPush = () => stack.Push(player);
                        }

                        break;
                    }

                    case "fail":
                    case "pause-menu":
                    case "resume":
                    {
                        // a normal (not replay) player with no input at all: every object is missed until health reaches zero and lazer's own fail sequence runs
                        applySettings(LocalConfig);
                        // --mods (any acronym of the osu! ruleset) sets the play's mods: with AP (or TD) the ruleset's resume
                        // overlay is the DelayedResumeOverlay instead of OsuResumeOverlay (DrawableOsuRuleset.CreateResumeOverlay)
                        SelectedMods.Value = LoadedMap.ParseModCodes(ExtraMods).Select(code => LoadedMap.CreateModWithSettings(new OsuRuleset(), code)).ToArray();
                        Add(stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both });
                        var player = new TestPlayer(allowPause: true, showResults: false);
                        player.OnLoadComplete += _ => removeRealTimeFromGameplayClock(player.GameplayClockContainer, FreezeHost!.StepSource);
                        ready = () => player.LoadState >= LoadState.Loaded && player.IsCurrentScreen() && settled(player.HUDOverlay);
                        gameplayTime = () => player.LoadState >= LoadState.Loaded ? player.GameplayClockContainer.CurrentTime : null;
                        root = player;
                        RootDescription = string.IsNullOrWhiteSpace(ExtraMods)
                            ? "Player screen, no input, no mods (health drains to zero: fail overlay)"
                            : $"Player screen, no input (mods: {ExtraMods})";
                        // health and the failing layer's frame time at each snapshot (the failing layer lerps its alpha towards the health each frame)
                        snapshotExtra = () => UiPlayerProbe.Extra(player);

                        if (target == "pause-menu")
                        {
                            // a live (not replay) play, paused at t=0: lazer refuses to pause a replay, so the overlay of the "pause" target stays hidden
                            dumpRoot = () => (Drawable)typeof(Player).GetProperty("PauseOverlay", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                            onStart = () => { if (!player.Pause()) throw new InvalidOperationException("pause-menu: Player.Pause() refused"); };
                            gameplayPaused = () => player.GameplayClockContainer.IsPaused.Value;
                            RootDescription = "Player.PauseOverlay of a live play (no mods, no input) after Player.Pause() at t=0";
                        }

                        if (target == "resume")
                        {
                            // a live play paused at --pause-at (default 600 ms, the pointer already inside the playfield: the script moves it before): the
                            // dump root is the DrawableRuleset's ResumeOverlay (OsuResumeOverlay), which the script's click on Continue shows (Player.Resume ->
                            // DrawableRuleset.RequestResume) and the click on its orange cursor completes
                            dumpRoot = () =>
                            {
                                var ruleset = (osu.Game.Rulesets.UI.DrawableRuleset)typeof(Player).GetProperty("DrawableRuleset", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                return (Drawable)ruleset.ResumeOverlay;
                            };
                            gameplayPaused = () => player.GameplayClockContainer.IsPaused.Value;
                            snapshotExtra = () =>
                            {
                                if (player.LoadState < LoadState.Loaded) return null;
                                var rs = (osu.Game.Rulesets.UI.DrawableRuleset)typeof(Player).GetProperty("DrawableRuleset", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(player)!;
                                var c = rs.Cursor;
                                return "\"cursor\": {\"state\": \"" + c.State.Value + "\", \"last_frame_state\": \"" + c.LastFrameState + "\", \"centre\": [" + c.ActiveCursor.ScreenSpaceDrawQuad.Centre.X.ToString(System.Globalization.CultureInfo.InvariantCulture) + ", " + c.ActiveCursor.ScreenSpaceDrawQuad.Centre.Y.ToString(System.Globalization.CultureInfo.InvariantCulture) + "], \"hovered\": " + (rs.IsHovered ? "true" : "false") + "}";
                            };
                            pauseAt = PauseAt ?? 600;
                            pauseAction = () => { if (!player.Pause()) throw new InvalidOperationException("resume: Player.Pause() refused"); };
                            RootDescription = string.IsNullOrWhiteSpace(ExtraMods)
                                ? "OsuResumeOverlay of a live play (no mods): paused at --pause-at, resumed by the script's click on Continue"
                                : $"ResumeOverlay of a live play (mods: {ExtraMods}): paused at --pause-at, resumed by the script's click on Continue";
                        }

                        deferredPush = () => stack.Push(player);
                        break;
                    }

                    case "dialog":
                    {
                        // lazer's DialogOverlay with the dialog the main menu pushes on a plain Escape press (ConfirmExitDialog), pushed at t=0
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        var music = new osu.Game.Overlays.MusicController();
                        var dialogs = new osu.Game.Overlays.DialogOverlay();
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                                (typeof(osu.Game.Overlays.MusicController), music),
                            },
                            Children = new Drawable[] { notifications, music, dialogs },
                        });
                        root = dialogs;
                        ready = () => dialogs.LoadState >= LoadState.Loaded && settled(dialogs);
                        if (Environment.GetEnvironmentVariable("ORACLE_DIALOG") == "clear-scores")
                        {
                            // BeatmapClearScoresDialog over a fixed BeatmapInfo (its GetDisplayTitle is the body text); ScoreManager resolves from the game base
                            var info = new osu.Game.Beatmaps.BeatmapInfo
                            {
                                Metadata = new osu.Game.Beatmaps.BeatmapMetadata { Artist = "Artist", Title = "Title", Author = new osu.Game.Models.RealmUser { Username = "Author" } },
                                DifficultyName = "Hard",
                            };
                            onStart = () => dialogs.Push(new osu.Game.Screens.Select.BeatmapClearScoresDialog(info));
                            RootDescription = "DialogOverlay with a BeatmapClearScoresDialog pushed at t=0";
                        }
                        else
                        {
                            onStart = () => dialogs.Push(new osu.Game.Screens.Menu.ConfirmExitDialog(() => { }, () => { }));
                            RootDescription = "DialogOverlay with a ConfirmExitDialog pushed at t=0";
                        }
                        break;
                    }

                    case "notification":
                    {
                        // lazer's NotificationOverlay (its toast tray) with the SimpleNotification ScreenshotManager posts after a saved screenshot, posted at t=0
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                            },
                            Children = new Drawable[] { notifications },
                        });
                        root = notifications;
                        ready = () => notifications.LoadState >= LoadState.Loaded && settled(notifications);
                        onStart = () => notifications.Post(new osu.Game.Overlays.Notifications.SimpleNotification
                        {
                            // the resource text is read with CRLF line ends on this checkout (Windows); lazer's own builds have a bare LF there
                            Text = osu.Game.Localisation.NotificationsStrings.ScreenshotSaved("osu_2026-12-04_12-00-00.jpg").ToString().Replace("\r\n", "\n"),
                            Activated = () => true,
                        });
                        RootDescription = "NotificationOverlay with the SimpleNotification ScreenshotManager posts for a saved screenshot, posted at t=0";
                        break;
                    }

                    case "notification-panel":
                    {
                        // lazer's NotificationOverlay shown (`Show()` at t=0) with three notifications posted at t=0: two SimpleNotifications and a
                        // ProgressNotification that is active at 40 %; they go straight into the panel's sections
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                            },
                            Children = new Drawable[] { notifications },
                        });
                        root = notifications;
                        ready = () => notifications.LoadState >= LoadState.Loaded && settled(notifications);
                        onStart = () =>
                        {
                            notifications.Show();
                            notifications.Post(new osu.Game.Overlays.Notifications.SimpleNotification { Text = "First notification", Activated = () => true });
                            notifications.Post(new osu.Game.Overlays.Notifications.ProgressNotification { Text = "Exporting logs...", State = osu.Game.Overlays.Notifications.ProgressNotificationState.Active, Progress = 0.4f });
                            notifications.Post(new osu.Game.Overlays.Notifications.SimpleNotification { Text = "Second notification, with a line that is long enough to wrap onto another line of the panel", Activated = () => true });
                        };
                        RootDescription = "NotificationOverlay shown, with two SimpleNotifications and an active ProgressNotification posted at t=0";
                        break;
                    }

                    case "fps-counter":
                    {
                        // lazer: OsuGame.cs `fpsCounter` (Anchor and Origin BottomRight, Margin 5, in the topmost overlay content) with
                        // ShowFpsDisplay on, and its FPSCounterTooltip above it (lazer's cursor container puts the tooltip there on hover).
                        // FpsCounterCommand.cs runs this target twice: the stepped host's clocks make the numbers repeat except the two
                        // counter texts and the tooltip rows, which read the host threads' real clocks (see the Rust test's normalisation).
                        LocalConfig.SetValue(OsuSetting.ShowFpsDisplay, true);
                        var holder = new Container { RelativeSizeAxes = Axes.Both };
                        var counter = new osu.Game.Graphics.UserInterface.FPSCounter { Anchor = Anchor.BottomRight, Origin = Anchor.BottomRight, Margin = new MarginPadding(5) };
                        var tooltip = new osu.Game.Graphics.UserInterface.FPSCounterTooltip { Anchor = Anchor.BottomRight, Origin = Anchor.BottomRight, Margin = new MarginPadding { Right = 5, Bottom = 36 } };
                        holder.Children = new Drawable[] { counter, tooltip };
                        Add(holder);
                        root = holder;
                        RootDescription = "FPSCounter (ShowFpsDisplay on, BottomRight margin 5) with FPSCounterTooltip above it";
                        break;
                    }

                    case "background":
                    {
                        // lazer's Background (what BackgroundScreenBeatmap shows) with a picture from ORACLE_BG_TEXTURE (a PNG) and BlurTo(ORACLE_BG_BLUR) at t=0,
                        // dimmed by the colour ORACLE_BG_COLOUR (a grey level, default 1): the blur's `BufferedContainer` and its frame buffer scale as lazer makes them
                        string texPath = Environment.GetEnvironmentVariable("ORACLE_BG_TEXTURE") ?? throw new ArgumentException("ui-tree background: set ORACLE_BG_TEXTURE to a PNG file.");
                        float sigma = float.Parse(Environment.GetEnvironmentVariable("ORACLE_BG_BLUR") ?? "0", System.Globalization.CultureInfo.InvariantCulture);
                        float grey = float.Parse(Environment.GetEnvironmentVariable("ORACLE_BG_COLOUR") ?? "1", System.Globalization.CultureInfo.InvariantCulture);
                        using var image = SixLabors.ImageSharp.Image.Load<SixLabors.ImageSharp.PixelFormats.Rgba32>(texPath);
                        var texture = Host.Renderer.CreateTexture(image.Width, image.Height, false, osu.Framework.Graphics.Textures.TextureFilteringMode.Linear);
                        texture.SetData(new osu.Framework.Graphics.Textures.TextureUpload(image.Clone()));
                        var background = new osu.Game.Graphics.Backgrounds.Background { Colour = new osuTK.Graphics.Color4(grey, grey, grey, 1f) };
                        background.Sprite.Texture = texture;
                        Add(new osu.Framework.Graphics.Shapes.Box { RelativeSizeAxes = Axes.Both, Colour = osuTK.Graphics.Color4.Black });
                        Add(background);
                        root = background;
                        ready = () => background.LoadState >= LoadState.Loaded;
                        onStart = () => background.BlurTo(new osuTK.Vector2(sigma), 0);
                        RootDescription = $"Background with {Path.GetFileName(texPath)}, BlurTo({sigma}), colour {grey}";
                        break;
                    }

                    case "break-dim":
                    {
                        // lazer's BackgroundScreenBeatmap.DimmableBackground (a UserDimContainer) with a white box as its content: `DimLevel` from OsuSetting.DimLevel
                        // (ORACLE_DIM, default 0.5) and LightenDuringBreaks (ORACLE_LIGHTEN=off turns it off); IsBreakTime goes true at --pause-at (default 1500 ms).
                        // The dump root is the container, whose `dimContent` child carries the FadeColour(Gray(1 - DimLevel), 800, OutQuint).
                        double dim = double.Parse(Environment.GetEnvironmentVariable("ORACLE_DIM") ?? "0.5", System.Globalization.CultureInfo.InvariantCulture);
                        LocalConfig.SetValue(OsuSetting.DimLevel, dim);
                        LocalConfig.SetValue(OsuSetting.LightenDuringBreaks, !string.Equals(Environment.GetEnvironmentVariable("ORACLE_LIGHTEN"), "off", StringComparison.OrdinalIgnoreCase));
                        var dimmable = new osu.Game.Screens.Backgrounds.BackgroundScreenBeatmap.DimmableBackground { RelativeSizeAxes = Axes.Both };
                        dimmable.Add(new osu.Framework.Graphics.Shapes.Box { RelativeSizeAxes = Axes.Both, Colour = osuTK.Graphics.Color4.White });
                        Add(new osu.Framework.Graphics.Shapes.Box { RelativeSizeAxes = Axes.Both, Colour = osuTK.Graphics.Color4.Black });
                        Add(dimmable);
                        root = dimmable;
                        ready = () => dimmable.LoadState >= LoadState.Loaded;
                        pauseAt = PauseAt ?? 1500;
                        if (Environment.GetEnvironmentVariable("ORACLE_DIM_WHEN_IGNORED") is string ignoredDim)
                        {
                            // SongSelect.updateBackgroundDim sets this on the shared background. Player.fadeOut
                            // and leaving PlayerLoader's visual settings both restore IgnoreUserSettings.
                            dimmable.DimWhenUserSettingsIgnored.Value = float.Parse(ignoredDim, System.Globalization.CultureInfo.InvariantCulture);
                            pauseAction = () => dimmable.IgnoreUserSettings.Value = true;
                            RootDescription = $"DimmableBackground, DimLevel {dim}, IgnoreUserSettings true at --pause-at with dim {ignoredDim}";
                        }
                        else
                        {
                            pauseAction = () => ((osu.Framework.Bindables.Bindable<bool>)dimmable.IsBreakTime).Value = true;
                            RootDescription = $"DimmableBackground, DimLevel {dim}, IsBreakTime true at --pause-at";
                        }
                        break;
                    }

                    case "menu-beat":
                    {
                        SetupMenuBeatTarget();
                        break;
                    }

                    case "results-graph":
                    {
                        // lazer's HitEventTimingDistributionGraph alone (800x150 at 100,100) over --map's synthetic hit events
                        // (the `syntheticHitEvents` of --hit-events): its bars grow from Height 0 to their values over 300 ms
                        // OutQuint from Bar.LoadComplete's scheduled updateMetrics, on the stepped clock, so snapshots during
                        // the growth prove the fill timing. In the full results screen the same growth starts when the panel's
                        // async content lands (wall time there), which is why the settled full-screen compare cannot see it.
                        var graph = new osu.Game.Screens.Ranking.Statistics.HitEventTimingDistributionGraph(syntheticHitEvents(map!.Working, map.Ruleset.RulesetInfo))
                        {
                            Size = new Vector2(800, 150),
                            Position = new Vector2(100, 100),
                        };
                        Add(new osu.Framework.Graphics.Shapes.Box { RelativeSizeAxes = Axes.Both, Colour = osuTK.Graphics.Color4.Black });
                        Add(graph);
                        root = graph;
                        ready = () => graph.LoadState >= LoadState.Loaded && settled(graph);
                        RootDescription = "HitEventTimingDistributionGraph 800x150 at 100,100 over the synthetic hit events of the --map beatmap";
                        break;
                    }

                    case "collections-dialog":
                    {
                        SetupCollectionsDialogTarget();
                        break;
                    }

                    case "profile":
                    {
                        SetupProfileTarget();
                        break;
                    }

                    case "sound-skin":
                    {
                        SetupSoundSkinTarget();
                        break;
                    }

                    case "sound-beat":
                    {
                        SetupSoundBeatTarget();
                        break;
                    }

                    case "cursor-particles":
                    {
                        SetupCursorParticlesTarget();
                        break;
                    }

                    case "menu-cursor":
                    {
                        SetupMenuCursorTarget();
                        break;
                    }

                    case "main-menu-bg":
                    {
                        SetupMainMenuBackgroundTarget();
                        break;
                    }

                    case "scroll-thumb":
                    {
                        var vertical = new OsuScrollContainer(Direction.Vertical)
                        {
                            Position = new Vector2(120, 80),
                            Size = new Vector2(240, 400),
                            Child = new osu.Framework.Graphics.Shapes.Box { Size = new Vector2(220, 1600) }
                        };
                        var horizontal = new OsuScrollContainer(Direction.Horizontal)
                        {
                            Position = new Vector2(510, 480),
                            Size = new Vector2(400, 120),
                            Child = new osu.Framework.Graphics.Shapes.Box { Size = new Vector2(1600, 100) }
                        };
                        root = new Container
                        {
                            RelativeSizeAxes = Axes.Both,
                            Children = new Drawable[] { vertical, horizontal }
                        };
                        Add(root);
                        snapshotExtra = () => JsonOut.Str("scroll") + ": " + JsonSerializer.Serialize(new
                        {
                            vertical = new { current = vertical.Current, target = vertical.Target },
                            horizontal = new { current = horizontal.Current, target = horizontal.Target }
                        });
                        break;
                    }

                    case "flashlight":
                    {
                        SetupFlashlightTarget();
                        break;
                    }

                    case "mod-select":
                    {
                        // lazer's UserModSelectOverlay (the one the song select owns) with the ScreenFooter it registers its footer content in, over a plain game:
                        // the overlay is shown while the clock is still frozen (deferredPush), so the column panels have loaded when time 0 starts
                        // ORACLE_MOD_HOTKEYS=classic and ORACLE_MOD_SEARCH_FOCUS=off set the two mod select settings of the settings panel (defaults: Sequential, on)
                        if (Environment.GetEnvironmentVariable("ORACLE_MOD_HOTKEYS") is { } hotkeys)
                            LocalConfig.SetValue(OsuSetting.ModSelectHotkeyStyle, Enum.Parse<osu.Game.Overlays.Mods.Input.ModSelectHotkeyStyle>(hotkeys, true));
                        if (Environment.GetEnvironmentVariable("ORACLE_MOD_SEARCH_FOCUS") is { } focus)
                            LocalConfig.SetValue(OsuSetting.ModSelectTextSearchStartsActive, !string.Equals(focus, "off", StringComparison.OrdinalIgnoreCase));
                        var footer = new osu.Game.Screens.Footer.ScreenFooter();
                        // ORACLE_MOD_PRESETS=1: the song select's overlay (`ShowPresets = true`, the "Personal Presets" column) over a scratch realm with three `ModPreset`s
                        bool modPresets = Environment.GetEnvironmentVariable("ORACLE_MOD_PRESETS") == "1";
                        if (modPresets) addModPresets();
                        var overlay = new osu.Game.Overlays.Mods.UserModSelectOverlay { ShowPresets = modPresets };
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        var host = new Container { RelativeSizeAxes = Axes.Both, Children = new Drawable[] { overlay, footer } };
                        var wrapper = new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Screens.Footer.ScreenFooter), footer),
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                            },
                            Children = new Drawable[] { notifications, host },
                        };
                        // ORACLE_MOD_TOOLTIPS=1: the whole thing under an OsuTooltipContainer without a cursor (as OsuGame wraps its screens in one), dumped from there so the tooltip is in the tree
                        osu.Game.Graphics.Cursor.OsuTooltipContainer? modTooltips = null;
                        if (Environment.GetEnvironmentVariable("ORACLE_MOD_TOOLTIPS") == "1")
                        {
                            modTooltips = new osu.Game.Graphics.Cursor.OsuTooltipContainer(null!) { RelativeSizeAxes = Axes.Both };
                            modTooltips.Add(wrapper);
                            Add(modTooltips);
                        }
                        else
                            Add(wrapper);
                        overlay.Beatmap.BindTo(Beatmap);
                        overlay.Ruleset.BindTo(Ruleset);
                        overlay.SelectedMods.Disabled = false;
                        overlay.SelectedMods.BindTo(SelectedMods);
                        modOverlay = overlay;
                        if (Environment.GetEnvironmentVariable("ORACLE_MOD_IMPORT") == "1")
                        {
                            // the map imported into the scratch realm (as the song select has it), so BeatmapInfo has its BPM and the difficulty cache its star rating
                            syncDifficulty = true;
                            string modOsz = Path.Combine(Environment.CurrentDirectory, "oracle-mod.osz");
                            using (var zip = System.IO.Compression.ZipFile.Open(modOsz, System.IO.Compression.ZipArchiveMode.Create))
                                System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapFile!, "map.osu");
                            var modImport = BeatmapManager.Import(new ImportTask(modOsz));
                            osu.Framework.Bindables.IBindable<StarDifficulty>? modStars = null;
                            setImportDone = () =>
                            {
                                if (modStars == null)
                                {
                                    if (!modImport.IsCompleted) return false;
                                    if (modImport.IsFaulted) throw modImport.Exception!;
                                    var setId = modImport.Result?.ID ?? throw new InvalidOperationException("mod-select: the import produced no beatmap set");
                                    var set = BeatmapManager.GetAllUsableBeatmapSets().FirstOrDefault(x => x.ID == setId) ?? throw new InvalidOperationException("mod-select: the import produced no beatmap set");
                                    var wb = BeatmapManager.GetWorkingBeatmap(set.Beatmaps.First());
                                    var stepped = new SteppedTrack(Clock, 60000);
                                    tracks.Add(stepped);
                                    typeof(osu.Game.Beatmaps.WorkingBeatmap).GetField("track", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.SetValue(wb, stepped);
                                    Beatmap.Value = wb;
                                    modStars = Dependencies.Get<BeatmapDifficultyCache>().GetBindableDifficulty(wb.BeatmapInfo);
                                }
                                // the star rating is computed on a background thread: the run starts when it is there
                                return modStars.Value.Stars > 0;
                            };
                        }
                        root = wrapper;
                        dumpRoot = modTooltips != null ? () => modTooltips : () => host;
                        ready = () => overlay.LoadState >= LoadState.Loaded && footer.LoadState >= LoadState.Loaded && overlay.State.Value == Visibility.Visible && settled(wrapper);
                        deferredPush = () => overlay.Show();
                        RootDescription = "UserModSelectOverlay (the song select's mod overlay) shown over a ScreenFooter, the map's beatmap bound, no mods selected";
                        break;
                    }

                    case "settings":
                    {
                        // lazer's SettingsPanel (the base of SettingsOverlay) with the osu-rs sections (UiSettingsPanel.cs), opened at t=0; its sections are loaded
                        // before t=0 (SettingsPanel.loadSections runs 200 ms after Show on the game clock and its async load ends in wall time: the dump starts when the tree has settled, so every opening animation is over)
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        var music = new osu.Game.Overlays.MusicController();
                        var panel = new OracleSettingsPanel();
                        // the search box's caret blinks in time with the current track (a BeatSyncedContainer): the default beatmap's virtual track runs on a stopwatch,
                        // so it gets a track that moves with the host steps (as the song-select target does)
                        var steppedTrack = new SteppedTrack(Clock, 60000);
                        tracks.Add(steppedTrack);
                        typeof(osu.Game.Beatmaps.WorkingBeatmap).GetField("track", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.SetValue(Beatmap.Value, steppedTrack);
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                                (typeof(osu.Game.Overlays.MusicController), music),
                            },
                            Children = new Drawable[] { notifications, music, panel },
                        });
                        root = panel;
                        bool sectionsRequested = false;
                        bool valuesSet = false;
                        bool offApplied = false;
                        int loadedFrames = 0;
                        ready = () =>
                        {
                            if (panel.LoadState < LoadState.Loaded) return false;
                            if (!sectionsRequested)
                            {
                                sectionsRequested = true;
                                // the clock runs while the panel opens and loads (its sections load 200 ms after Show and finish in wall time); t=0 is the settled panel
                                panel.Show();
                                FreezeHost!.Frozen = false;
                                return false;
                            }
                            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null) Console.Error.WriteLine($"[settings] state={panel.State.Value} alpha={panel.Alpha} sections={panel.SectionsContainer.Count()} loaded={panel.SectionsLoaded}");
                            if (!panel.SectionsLoaded) return false;
                            if (!offApplied)
                            {
                                // the controls osu-rs has no feature for are disabled (their bindables are marked in UiSettingsSections.cs), after they have loaded
                                if (++loadedFrames < 30) return false;
                                offApplied = true;
                                Oracle.ApplyOff();
                                return false;
                            }
                            if (!valuesSet)
                            {
                                // the player's values are set after the sections have loaded, so every control shows them through its own change handling (a nub moves, a revert button appears)
                                valuesSet = true;
                                Audio.VolumeTrack.Value = 0.8;
                                LocalConfig.SetValue(OsuSetting.DimLevel, 0.5);
                                LocalConfig.SetValue(OsuSetting.AudioOffset, 12.0);
                                return false;
                            }
                            panel.Defocus();
                            // beat-synced drawables (the search box's caret) depend on the absolute clock: start t=0 at a clock value that is the same in every run
                            return settled(panel) && Clock.CurrentTime % 4000 == 0;
                        };
                        RootDescription = "SettingsPanel with the osu-rs sections, shown at t=0 (sections loaded before the clock starts)";
                        break;
                    }

                    case "toolbar":
                    {
                        // lazer's Toolbar with the settings panel (no screen is pushed, see below), placed as OsuGame places them (UiToolbarLayout.cs); the overlays the toolbar buttons
                        // belong to are made but not loaded (the buttons only read their state, title and icon)
                        applySettings(LocalConfig);
                        ToolbarClockPin.Install();
                        var logo = new osu.Game.Screens.Menu.OsuLogo { Alpha = 0 };
                        var notifications = new osu.Game.Overlays.NotificationOverlay { Anchor = Anchor.TopRight, Origin = Anchor.TopRight };
                        var music = new osu.Game.Overlays.MusicController();
                        stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
                        var logoContainer = new Container { RelativeSizeAxes = Axes.Both };
                        logo.SetupDefaultContainer(logoContainer);
                        var settingsState = new osu.Game.Overlays.SettingsOverlay();
                        var panel = new OracleSettingsPanel();
                        var toolbar = new osu.Game.Overlays.Toolbar.Toolbar();
                        var steppedTrack = new SteppedTrack(Clock, 60000);
                        tracks.Add(steppedTrack);
                        typeof(osu.Game.Beatmaps.WorkingBeatmap).GetField("track", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.SetValue(Beatmap.Value, steppedTrack);
                        // what the toolbar's settings button toggles is the state holder; the panel follows it
                        settingsState.State.BindValueChanged(v => panel.State.Value = v.NewValue);
                        panel.State.BindValueChanged(v => settingsState.State.Value = v.NewValue);
                        var layout = new OracleToolbarLayout(new Container { RelativeSizeAxes = Axes.Both, Children = new Drawable[] { stack, logoContainer } }, panel, toolbar, new Drawable[] { notifications });
                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Screens.Menu.OsuLogo), logo),
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                                (typeof(osu.Game.Overlays.MusicController), music),
                                (typeof(osu.Game.Overlays.SettingsOverlay), settingsState),
                                (typeof(osu.Game.Overlays.ChatOverlay), new osu.Game.Overlays.ChatOverlay()),
                                (typeof(osu.Game.Overlays.RankingsOverlay), new osu.Game.Overlays.RankingsOverlay()),
                                (typeof(osu.Game.Overlays.DashboardOverlay), new osu.Game.Overlays.DashboardOverlay()),
                                (typeof(osu.Game.Overlays.NewsOverlay), new osu.Game.Overlays.NewsOverlay()),
                                (typeof(osu.Game.Overlays.BeatmapListingOverlay), new osu.Game.Overlays.BeatmapListingOverlay()),
                                (typeof(osu.Game.Overlays.ChangelogOverlay), new osu.Game.Overlays.ChangelogOverlay()),
                                (typeof(osu.Game.Overlays.WikiOverlay), new osu.Game.Overlays.WikiOverlay()),
                                (typeof(osu.Game.Overlays.NowPlayingOverlay), new osu.Game.Overlays.NowPlayingOverlay()),
                                (typeof(osu.Game.Overlays.LoginOverlay), new osu.Game.Overlays.LoginOverlay()),
                            },
                            Children = new Drawable[] { music, layout },
                        });
                        root = layout;
                        // no screen is pushed: the main menu draws from the shared framework RNG (tips, triangles) in the order its loads finish, which would make the
                        // toolbar's own Triangles particles differ between runs; the screen container (0.0.0) is what the dim and the shift act on
                        int stage = 0;
                        bool offApplied = false, valuesSet = false;
                        int loadedFrames = 0;
                        ready = () =>
                        {
                            if (stage == 0)
                            {
                                if (layout.LoadState < LoadState.Loaded || toolbar.LoadState < LoadState.Loaded || panel.LoadState < LoadState.Loaded) return false;
                                stage = 1;
                                toolbar.Show();
                                settingsState.Show();
                                FreezeHost!.Frozen = false;
                                return false;
                            }

                            if (stage == 1)
                            {
                                // the sections load while the panel is open (as in the settings target); then the panel is closed again and the run starts from the closed state
                                if (!panel.SectionsLoaded) return false;
                                if (!offApplied)
                                {
                                    if (++loadedFrames < 30) return false;
                                    offApplied = true;
                                    Oracle.ApplyOff();
                                    return false;
                                }

                                if (!valuesSet)
                                {
                                    valuesSet = true;
                                    Audio.VolumeTrack.Value = 0.8;
                                    LocalConfig.SetValue(OsuSetting.DimLevel, 0.5);
                                    LocalConfig.SetValue(OsuSetting.AudioOffset, 12.0);
                                    return false;
                                }

                                panel.Defocus();
                                if (!settled(layout)) return false;
                                stage = 2;
                                settingsState.Hide();
                                return false;
                            }

                            // the closed state: the screens are back in place and undimmed (the shift is damped, the dim is a 500 ms fade)
                            if (layout.ScreenOffsetContainer.X != 0 || layout.ScreenContainer.Colour.TopLeft.Linear.R < 1) return false;
                            return settled(layout) && Clock.CurrentTime % 4000 == 0;
                        };
                        RootDescription = "OsuGame's layout (screen offset container, overlay offset container, top-most overlays) with lazer's Toolbar and the settings panel (no screen), closed at t=0";
                        break;
                    }

                    case "main-menu":
                    case "main-menu-top":
                    case "main-menu-play":
                    case "main-menu-logo":
                    case "main-menu-logo-top":
                    case "main-menu-vis":
                    {
                        applySettings(LocalConfig);
                        // lazer's MainMenu screen (ButtonSystem, logo, tips, side flashes) in the game base, with the pieces OsuGame would provide
                        var logo = new osu.Game.Screens.Menu.OsuLogo { Alpha = 0 };
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        var music = new osu.Game.Overlays.MusicController();
                        stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
                        var logoContainer = new Container { RelativeSizeAxes = Axes.Both };
                        logo.SetupDefaultContainer(logoContainer);   // as OsuGame does (OsuGame.cs, the logo lives in its own container above the screens)

                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Screens.Menu.OsuLogo), logo),
                                (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                                (typeof(osu.Game.Overlays.MusicController), music),
                            },
                            Children = new Drawable[] { notifications, music, stack, logoContainer },
                        });

                        var screen = new osu.Game.Screens.Menu.MainMenu();
                        root = screen;
                        ready = () => screen.LoadState >= LoadState.Loaded && screen.IsCurrentScreen() && settled(screen);
                        RootDescription = "MainMenu screen (ButtonSystem in its first state: the logo alone)";

                        if (target == "main-menu-top" || target == "main-menu-logo-top")
                        {
                            // what a click on the logo does: ButtonSystem.State = TopLevel (play, edit, browse, settings, exit)
                            RootDescription = "MainMenu screen, ButtonSystem set to TopLevel at t=0 (as after a click on the logo)";
                            onStart = () => ((osu.Game.Screens.Menu.ButtonSystem)typeof(osu.Game.Screens.Menu.MainMenu).GetField("Buttons", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(screen)!).State = osu.Game.Screens.Menu.ButtonSystemState.TopLevel;
                        }

                        if (target == "main-menu-play")
                        {
                            // the Play submenu (solo, multi, playlists, daily challenge): what a click on "play" in the top level does, at t=0
                            RootDescription = "MainMenu screen, ButtonSystem set to Play at t=0 (as after clicking the logo and then \"play\")";
                            onStart = () => ((osu.Game.Screens.Menu.ButtonSystem)typeof(osu.Game.Screens.Menu.MainMenu).GetField("Buttons", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(screen)!).State = osu.Game.Screens.Menu.ButtonSystemState.Play;
                        }

                        if (target == "main-menu-logo" || target == "main-menu-logo-top")
                        {
                            // the OsuLogo lives in the game's logo container, not under the screen: dump it itself
                            dumpRoot = () => logo;
                            RootDescription = target == "main-menu-logo" ? "OsuLogo with the MainMenu screen in its first state (logo alone, centred)" : "OsuLogo with ButtonSystem set to TopLevel at t=0 (the logo tracks the button row)";
                        }

                        if (target == "main-menu-vis")
                        {
                            // the logo's visualiser (MenuLogoVisualisation, bars around the logo) fed with a fixed spectrum, as the music would feed it;
                            // each snapshot lists the bar amplitudes (LogoVisualisation.frequencyAmplitudes, the first 200 of 256)
                            RootDescription = "MainMenu screen with a fixed spectrum on the logo's visualiser (extra: visualiser amplitudes)";
                            const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
                            osu.Game.Screens.Menu.LogoVisualisation? vis = null;
                            onStart = () =>
                            {
                                vis = (osu.Game.Screens.Menu.LogoVisualisation)typeof(osu.Game.Screens.Menu.OsuLogo).GetField("visualizer", any)!.GetValue(logo)!;
                                vis.AddAmplitudeSource(new FixedAmplitudes());
                            };
                            snapshotExtra = () =>
                            {
                                if (vis == null) return null;
                                var f = (float[])typeof(osu.Game.Screens.Menu.LogoVisualisation).GetField("frequencyAmplitudes", any)!.GetValue(vis)!;
                                return "\"visualiser\": [" + string.Join(", ", f.Take(200).Select(v => v.ToString("R", System.Globalization.CultureInfo.InvariantCulture))) + "]";
                            };
                        }

                        deferredPush = () => stack.Push(screen);
                        break;
                    }

                    case "intro":
                    {
                        // lazer's default intro (IntroTriangles): its TrianglesIntroSequence on a clock that starts with the dump (the screen around it
                        // runs on the audio track's clock in the real game); the sequence is the dump root. GameWideFlash is added to the game.
                        const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
                        var logo = new osu.Game.Screens.Menu.OsuLogo { Alpha = 0 };
                        var type = typeof(osu.Game.Screens.Menu.IntroTriangles).GetNestedType("TrianglesIntroSequence", System.Reflection.BindingFlags.NonPublic)
                                   ?? throw new InvalidOperationException("IntroTriangles.TrianglesIntroSequence not found");
                        var seq = (Drawable)Activator.CreateInstance(type, logo, (Action)(() => { }))!;
                        seq.RelativeSizeAxes = Axes.Both;
                        type.GetField("LoadMenu")!.SetValue(seq, (Action)(() => { }));
                        seq.Clock = new osu.Framework.Timing.FramedClock(new FuncClock(() => startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value));
                        Add(root = seq);
                        ready = () => seq.LoadState >= LoadState.Loaded && settled(seq);
                        RootDescription = "IntroTriangles' TrianglesIntroSequence (clock = ms since the dump started); the RNG is re-seeded at t=0";
                        onStart = () => SeedFrameworkRng(20261204);
                        break;
                    }

                    case "intro-circles":
                    {
                        // lazer's IntroCircles: what its LogoArriving does to the logo (ScaleTo(1), FadeIn(), PlayIntro()); the screen around it (the welcome
                        // sample, the track, the menu push) is the host's. The dump root is the OsuLogo, whose first child is the IntroSequence.
                        var logo = new osu.Game.Screens.Menu.OsuLogo { Alpha = 0 };
                        var music = new osu.Game.Overlays.MusicController();
                        var logoContainer = new Container { RelativeSizeAxes = Axes.Both };
                        logo.SetupDefaultContainer(logoContainer);

                        var host = new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = new (Type, object)[]
                            {
                                (typeof(osu.Game.Screens.Menu.OsuLogo), logo),
                                (typeof(osu.Game.Overlays.MusicController), music),
                            },
                            Children = new Drawable[] { music, logoContainer },
                        };
                        Add(root = host);
                        dumpRoot = () => logo;
                        ready = () => host.LoadState >= LoadState.Loaded && logo.LoadState >= LoadState.Loaded && settled(host);
                        RootDescription = "IntroCircles' logo (OsuLogo with its IntroSequence): MoveTo(0.5), ScaleTo(1), FadeIn(), PlayIntro() at t=0";
                        onStart = () =>
                        {
                            // IntroScreen.LogoArriving: logo.MoveTo(0.5); logo.ScaleTo(1); logo.Hide(); then IntroCircles.LogoArriving
                            // (OsuScreen.LogoArriving before it: Origin = Centre, ChangeAnchor(TopLeft), RelativePositionAxes = Both)
                            logo.ChangeAnchor(Anchor.TopLeft);
                            logo.RelativePositionAxes = Axes.Both;
                            logo.MoveTo(new osuTK.Vector2(0.5f));
                            logo.ScaleTo(1);
                            logo.FadeIn();
                            logo.PlayIntro();
                        };
                        break;
                    }

                    case "intro-welcome":
                    case "intro-welcome-vis":
                    {
                        // lazer's IntroWelcome: its WelcomeIntroSequence on a clock that starts with the dump (like `intro`)
                        var type = typeof(osu.Game.Screens.Menu.IntroWelcome).GetNestedType("WelcomeIntroSequence", System.Reflection.BindingFlags.NonPublic)
                                   ?? throw new InvalidOperationException("IntroWelcome.WelcomeIntroSequence not found");
                        var seq = (Drawable)Activator.CreateInstance(type)!;
                        seq.RelativeSizeAxes = Axes.Both;
                        seq.Clock = new osu.Framework.Timing.FramedClock(new FuncClock(() => startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value));
                        Add(root = seq);
                        ready = () => seq.LoadState >= LoadState.Loaded && settled(seq);
                        RootDescription = "IntroWelcome's WelcomeIntroSequence (clock = ms since the dump started)";
                        if (target == "intro-welcome-vis")
                        {
                            // the visualiser behind the logo fed a fixed spectrum, as the piano sample's channel feeds it in the game
                            // (`intro.LogoVisualisation.AddAmplitudeSource(reverbChannel)`); each snapshot lists the bar amplitudes
                            RootDescription = "IntroWelcome's WelcomeIntroSequence with a fixed spectrum on its LogoVisualisation (extra: visualiser amplitudes)";
                            const System.Reflection.BindingFlags anyVis = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance;
                            osu.Game.Screens.Menu.LogoVisualisation? seqVis = null;
                            onStart = () =>
                            {
                                seqVis = (osu.Game.Screens.Menu.LogoVisualisation)type.GetProperty("LogoVisualisation", anyVis)!.GetValue(seq)!;
                                seqVis.AddAmplitudeSource(new FixedAmplitudes());
                            };
                            snapshotExtra = () =>
                            {
                                if (seqVis == null) return null;
                                var f = (float[])typeof(osu.Game.Screens.Menu.LogoVisualisation).GetField("frequencyAmplitudes", anyVis)!.GetValue(seqVis)!;
                                return "\"visualiser\": [" + string.Join(", ", f.Take(200).Select(v => v.ToString("R", System.Globalization.CultureInfo.InvariantCulture))) + "]";
                            };
                        }
                        break;
                    }

                    case "song-select":
                    case "song-select-footer":
                    case "song-select-options":
                    {
                        // --setting applies here too (SongSelectCollectionFilter: the saved collection filter a reopened game restores)
                        applySettings(LocalConfig);
                        // song-select-footer: the same screen under the game's ScreenStackFooter (the footer the screen asks for), the dump root is the footer;
                        // --mods sets the selected mods (any acronym of the osu! ruleset)
                        // song-select-options: the same, the dump root is the game's PopoverContainer (the footer and the popover of its Options button)
                        bool withFooter = target is "song-select-footer" or "song-select-options";
                        osu.Framework.Graphics.Cursor.PopoverContainer? footerPopovers = null;
                        osu.Game.Screens.Footer.ScreenStackFooter? stackFooter = null;
                        // lazer's song select reads the beatmap database: import the map as an .osz into the scratch realm of this run
                        // ORACLE_PANEL_BG=<picture file>: pack that picture (under its file name) into every imported set's
                        // .osz, for captures of the panels' background pictures (PanelSetBackground) on sets whose .osu
                        // files name it. Without it the .osz holds the .osu files alone, as in every earlier capture.
                        string? panelBg = Environment.GetEnvironmentVariable("ORACLE_PANEL_BG");
                        string osz = Path.Combine(Environment.CurrentDirectory, "oracle.osz");
                        using (var zip = System.IO.Compression.ZipFile.Open(osz, System.IO.Compression.ZipArchiveMode.Create))
                        {
                            System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapFile!, "map.osu");
                            if (!string.IsNullOrEmpty(panelBg))
                                System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, panelBg!, Path.GetFileName(panelBg!));
                        }

                        var logo = new osu.Game.Screens.Menu.OsuLogo { Alpha = 0 };
                        var leaderboards = new osu.Game.Online.Leaderboards.LeaderboardManager();
                        var notifications = new osu.Game.Overlays.NotificationOverlay();
                        var volume = new osu.Game.Overlays.VolumeOverlay();
                        var beatmapStore = new osu.Game.Database.RealmDetachedBeatmapStore();
                        // OsuGame loads a ManageCollectionsDialog and a DialogOverlay into its overlay content and
                        // caches both: the collection dropdown's "Manage collections..." row and the panel menu's
                        // Collections > "Manage..." item resolve the dialog, and its delete buttons push on the
                        // dialog overlay. They sit beside the screen stack here, as in the game.
                        var music = new osu.Game.Overlays.MusicController();
                        var manageCollections = new osu.Game.Collections.ManageCollectionsDialog();
                        var dialogs = new osu.Game.Overlays.DialogOverlay();
                        stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };

                        var songSelectDependencies = new List<(Type, object)>
                        {
                            (typeof(osu.Game.Screens.Menu.OsuLogo), logo),
                            (typeof(osu.Game.Online.Leaderboards.LeaderboardManager), leaderboards),
                            (typeof(osu.Game.Overlays.INotificationOverlay), notifications),
                            (typeof(osu.Game.Overlays.VolumeOverlay), volume),
                            (typeof(osu.Game.Database.BeatmapStore), beatmapStore),
                            (typeof(osu.Game.Overlays.MusicController), music),
                            (typeof(osu.Game.Collections.ManageCollectionsDialog), manageCollections),
                            (typeof(osu.Game.Overlays.IDialogOverlay), dialogs),
                        };
                        var songSelectChildren = new List<Drawable> { beatmapStore, leaderboards, notifications, logo, volume, stack, music, manageCollections, dialogs };

                        if (withFooter)
                        {
                            // OsuGame: Child = new PopoverContainer { Child = screenStackFooter = new ScreenStackFooter(ScreenStack, backReceptor) }, Dependencies.Cache(ScreenFooter)
                            var backReceptor = new osu.Game.Screens.Footer.ScreenFooter.BackReceptor();
                            stackFooter = new osu.Game.Screens.Footer.ScreenStackFooter(stack, backReceptor);
                            songSelectDependencies.Add((typeof(osu.Game.Screens.Footer.ScreenFooter), stackFooter.Footer));
                            songSelectChildren.Add(backReceptor);
                            songSelectChildren.Add(new osu.Game.Graphics.Cursor.OsuContextMenuContainer { RelativeSizeAxes = Axes.Both, Child = footerPopovers = new osu.Framework.Graphics.Cursor.PopoverContainer { RelativeSizeAxes = Axes.Both, Child = stackFooter } });
                            dumpRoot = target == "song-select-options" ? () => footerPopovers! : () => stackFooter.Footer;

                            var footerMods = LoadedMap.ParseAnyModCodes(ExtraMods).Select(code => createFooterMod(code)).ToArray();
                            SelectedMods.Value = footerMods;
                        }

                        Add(new DependencyProvidingContainer
                        {
                            RelativeSizeAxes = Axes.Both,
                            CachedDependencies = songSelectDependencies.ToArray(),
                            Children = songSelectChildren.ToArray(),
                        });

                        var firstImport = BeatmapManager.Import(new ImportTask(osz));
                        var import = firstImport;

                        // more sets for the carousel (--import-maps): one .osz each, imported one after the other so that the database sees them in the same order every run
                        var morePaths = new Queue<string>();
                        for (int i = 0; i < ExtraMaps.Length; i++)
                        {
                            string more = Path.Combine(Environment.CurrentDirectory, $"oracle-{i + 1}.osz");
                            // "a.osu+b.osu" is one set with two difficulties
                            using (var zip = System.IO.Compression.ZipFile.Open(more, System.IO.Compression.ZipArchiveMode.Create))
                            {
                                string[] diffs = ExtraMaps[i].Split('+');
                                for (int d = 0; d < diffs.Length; d++)
                                    System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, diffs[d], $"map{d + 1}.osu");
                                if (!string.IsNullOrEmpty(panelBg))
                                    System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, panelBg!, Path.GetFileName(panelBg!));
                            }
                            morePaths.Enqueue(more);
                        }

                        var screen = new osu.Game.Screens.Select.SoloSongSelect();
                        root = screen;
                        if (SetDeletion)
                        {
                            dumpRoot = () => dialogs;
                            snapshotExtra = () => SetDeletionProbe.Snapshot(screen,
                                BeatmapManager.GetAllUsableBeatmapSets(), Beatmap.Value.BeatmapInfo.MD5Hash);
                        }
                        bool pushed = false;
                        ready = () =>
                        {
                            if (!pushed)
                            {
                                if (!import.IsCompleted) return false;
                                if (import.IsFaulted) throw import.Exception!;

                                if (morePaths.Count > 0)
                                {
                                    import = BeatmapManager.Import(new ImportTask(morePaths.Dequeue()));
                                    return false;
                                }

                                pushed = true;
                                Ruleset.Value = map!.Ruleset.RulesetInfo;
                                var firstId = firstImport.Result?.ID ?? throw new InvalidOperationException("song-select: the import produced no beatmap set");
                                var set = BeatmapManager.GetAllUsableBeatmapSets().FirstOrDefault(x => x.ID == firstId) ?? throw new InvalidOperationException("song-select: the import produced no beatmap set");
                                var wb = BeatmapManager.GetWorkingBeatmap(set.Beatmaps.First());

                                // the .osz has no audio, so lazer would use a virtual track that runs on a real-time stopwatch, and beat-synced drawables
                                // (PulsatingBox, logo) would pulse at a different phase in every run: give the map a track that moves with the host steps
                                var stepped = new SteppedTrack(Clock, 60000);
                                tracks.Add(stepped);
                                typeof(osu.Game.Beatmaps.WorkingBeatmap).GetField("track", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.SetValue(wb, stepped);
                                if (MusicNavigation)
                                {
                                    snapshotExtra = () => MusicNavigationCommand.Snapshot(music, () => Beatmap.Value, LocalConfig);
                                }
                                Beatmap.Value = wb;
                                if (ExtraScores != null)
                                    addLocalScores(set.Beatmaps.First().ID, ExtraScores);
                                if (ExtraCollections != null)
                                    addCollections(ExtraCollections);
                                stack!.Push(screen);
                                return false;
                            }

                            return screen.LoadState >= LoadState.Loaded && screen.IsCurrentScreen() && (stackFooter == null || stackFooter.LoadState >= LoadState.Loaded) && settled(stackFooter ?? (Drawable)screen);
                        };
                        RootDescription = withFooter ? "ScreenStackFooter showing the footer of a SoloSongSelect (map imported into a scratch realm)" : "SoloSongSelect with the map imported into a scratch realm";
                        break;
                    }

                    case "results":
                    {
                        stack = new OsuScreenStack { RelativeSizeAxes = Axes.Both };
                        if (ResultsFlair)
                        {
                            // a finished solo play: a SoloPlayer (not a ReplayPlayer) is what the results screen resolves; it is never loaded
                            var flairPlayer = new SoloPlayer();
                            Add(new DependencyProvidingContainer
                            {
                                RelativeSizeAxes = Axes.Both,
                                CachedDependencies = new (Type, object)[] { (typeof(Player), flairPlayer) },
                                Child = stack,
                            });
                        }
                        else
                            Add(stack);
                        var info = new ScoreInfo(map!.Working.BeatmapInfo, map.Ruleset.RulesetInfo)
                        {
                            Accuracy = 0.9654,
                            TotalScore = 1234567,
                            MaxCombo = 321,
                            Rank = ScoreRank.A,
                            Date = FIXED_DATE,
                            User = new osu.Game.Online.API.Requests.Responses.APIUser { Username = "oracle", Id = ResultsPanels || ResultsStats ? 0 : 2 },
                            Statistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300, [HitResult.Ok] = 12, [HitResult.Meh] = 3, [HitResult.Miss] = 2, [HitResult.LargeTickHit] = 50, [HitResult.SliderTailHit] = 20 },
                            MaximumStatistics = new Dictionary<HitResult, int> { [HitResult.Great] = 317, [HitResult.LargeTickHit] = 50, [HitResult.SliderTailHit] = 20 },
                        };
                        if (SyntheticHitEvents) info.HitEvents = syntheticHitEvents(map.Working, map.Ruleset.RulesetInfo);
                        // --mods sets the score's mods (any acronym of the osu! ruleset), as a play with them leaves them
                        // and the map counts as ranked, so the pp statistic is only dimmed by the mods (PerformanceStatistic.setPerformanceValue)
                        if (ExtraMods != null) info.BeatmapInfo.Status = osu.Game.Beatmaps.BeatmapOnlineStatus.Ranked;
                        if (ExtraMods != null) info.Mods = LoadedMap.ParseAnyModCodes(ExtraMods).Select(code => createFooterMod(code)).ToArray();
                        // ORACLE_RESULTS_IMPORT=1: the map imported into the scratch realm (as the mod-select target does under
                        // ORACLE_MOD_IMPORT=1), and the score points at the realm beatmap, so the difficulty cache computes real
                        // attributes and the performance breakdown chart has rows. ORACLE_RESULTS_LOCAL=1 also writes a realm
                        // ScoreInfo sharing the made-up score's Hash, so ScoreDownloadTracker reports the replay locally available.
                        // ORACLE_RESULTS_SECOND=1: the screen's leaderboard fetch returns a second made-up score (ResultsOracle.cs),
                        // so a contracted panel can be clicked to expand it.
                        bool resultsImport = ExtraCollections != null || Environment.GetEnvironmentVariable("ORACLE_RESULTS_IMPORT") == "1";
                        bool collectionsAdded = false;
                        bool resultsLocal = Environment.GetEnvironmentVariable("ORACLE_RESULTS_LOCAL") == "1";
                        if (resultsLocal) info.Hash = ResultsOracle.LOCAL_HASH;
                        if (resultsImport || resultsLocal)
                        {
                            syncDifficulty = true;
                            string resultsOsz = Path.Combine(Environment.CurrentDirectory, "oracle-results.osz");
                            using (var zip = System.IO.Compression.ZipFile.Open(resultsOsz, System.IO.Compression.ZipArchiveMode.Create))
                                System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapFile!, "map.osu");
                            var resultsImportTask = BeatmapManager.Import(new ImportTask(resultsOsz));
                            bool localAdded = false;
                            setImportDone = () =>
                            {
                                if (!resultsImportTask.IsCompleted) return false;
                                if (resultsImportTask.IsFaulted) throw resultsImportTask.Exception!;
                                var setId = resultsImportTask.Result?.ID ?? throw new InvalidOperationException("results: the import produced no beatmap set");
                                var importedSet = BeatmapManager.GetAllUsableBeatmapSets().FirstOrDefault(x => x.ID == setId) ?? throw new InvalidOperationException("results: the import produced no beatmap set");
                                var imported = importedSet.Beatmaps.FirstOrDefault(b => b.MD5Hash == map!.Md5) ?? throw new InvalidOperationException("results: no beatmap of the imported set has the md5 of --map");
                                info.BeatmapInfo = imported;
                                info.BeatmapHash = imported.Hash;
                                if (ExtraCollections != null && !collectionsAdded)
                                {
                                    addCollections(ExtraCollections);
                                    collectionsAdded = true;
                                }
                                if (resultsLocal && !localAdded)
                                {
                                    localAdded = true;
                                    ResultsOracle.AddLocalScore(scratchRealm(), imported.ID, info.Hash);
                                }
                                return true;
                            };
                        }
                        // SubmittingPlayer.CreateResults sets AllowRetry = true
                        osu.Game.Screens.Ranking.SoloResultsScreen screen = ResultsPanels || Environment.GetEnvironmentVariable("ORACLE_RESULTS_SECOND") == "1"
                            ? new OracleResultsScreen(info, ResultsOracle.SecondScore(info)) { AllowRetry = ResultsFlair }
                            : new osu.Game.Screens.Ranking.SoloResultsScreen(info) { AllowRetry = ResultsFlair };
                        root = screen;
                        ready = () => screen.LoadState >= LoadState.Loaded && screen.IsCurrentScreen() && settled(screen);
                        if (ExtraCollections != null)
                            snapshotExtra = () => "\"collections\": " + ResultsOracle.CollectionsExtra(scratchRealm(), info.BeatmapInfo.MD5Hash);
                        else if (resultsImport || resultsLocal)
                            snapshotExtra = () => "\"pp_chart\": " + ResultsOracle.PpChartExtra(screen);
                        RootDescription = "SoloResultsScreen with a made-up ScoreInfo";
                        deferredPush = () => stack.Push(screen);
                        break;
                    }
                }

                if (root != null && stack == null && target != "settings" && target != "toolbar" && target != "results-graph")
                {
                    // components added with Add(...) above: root is their child; ready when loaded
                    // (results-graph opts out: its bars are created by a scheduled task after the graph itself loads, so it
                    // keeps its own ready (Loaded && settled) or the clock would start before the bars exist)
                    var r = root;
                    ready = () => r.LoadState >= LoadState.Loaded;
                }

                if (TraceOn) setupTrace();
            }

            /// <summary>--collections: writes N collections into the realm of this run (`BeatmapCollection` with the MD5 hashes of the imported difficulties that fall in it).</summary>
            private void addCollections(string spec)
            {
                int count = int.Parse(spec, System.Globalization.CultureInfo.InvariantCulture);
                string[] names = { "Favourites", "Practice", "To farm", "Streams", "Jumps", "Old school", "Relax", "Hard maps", "Easy maps", "Marathons", "Tech", "Speed", "Chill", "Anime", "Rock", "Vocaloid", "Classic", "Memes" };
                var realm = (RealmAccess)typeof(OsuGameBase).GetField("realm", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(this)!;
                realm.Write(r =>
                {
                    var hashes = r.All<BeatmapInfo>().ToList().Select(b => b.MD5Hash).Where(h => !string.IsNullOrEmpty(h)).OrderBy(h => h, StringComparer.Ordinal).ToList();
                    for (int i = 0; i < Math.Min(count, names.Length); i++)
                    {
                        var members = hashes.Where((h, j) => j % 3 == i % 3).ToList();
                        // a fixed id per index, so a capture can preset OsuSetting.SongSelectCollectionFilter to it (--setting) as a reopened game would find it
                        var collection = new osu.Game.Collections.BeatmapCollection(names[i], members) { ID = new Guid($"00000000-0000-0000-0000-{(i + 1):D12}") };
                        r.Add(collection);
                    }
                });
            }

            /// <summary>ORACLE_MOD_PRESETS: three `ModPreset`s of the osu! ruleset in the realm of this run (names sort as "Easy farm", "Speed practice", "Zen"; one has a mod with a setting).</summary>
            private void addModPresets()
            {
                var realm = (RealmAccess)typeof(OsuGameBase).GetField("realm", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(this)!;
                var osu = new OsuRuleset();
                osu.Game.Rulesets.Mods.Mod mod(string code) => osu.CreateModFromAcronym(code) ?? throw new ArgumentException(code);
                var dt = (OsuModDoubleTime)mod("DT");
                dt.SpeedChange.Value = 1.25;
                var specs = new (string name, string description, osu.Game.Rulesets.Mods.Mod[] mods)[]
                {
                    ("Speed practice", "Faster, with hidden", new[] { (osu.Game.Rulesets.Mods.Mod)dt, mod("HD") }),
                    ("Easy farm", "", new[] { mod("EZ"), mod("NF") }),
                    ("Zen", "Hard rock and flashlight for a long description that does not fit on the panel", new[] { mod("HR"), mod("FL") }),
                };
                realm.Write(r =>
                {
                    var ruleset = r.All<RulesetInfo>().First(x => x.ShortName == "osu");
                    foreach (var (name, description, mods) in specs)
                        r.Add(new osu.Game.Rulesets.Mods.ModPreset { Name = name, Description = description, Mods = mods, Ruleset = ruleset });
                });
            }

            /// <summary>--scores: writes the made-up scores into the realm of this run (ScoreInfo with realm-managed beatmap and ruleset, as a finished play leaves them).</summary>
            private void addLocalScores(Guid beatmapId, string spec)
            {
                int count = int.Parse(spec, System.Globalization.CultureInfo.InvariantCulture);
                var realm = (RealmAccess)typeof(OsuGameBase).GetField("realm", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(this)!;
                var now = DateTimeOffset.UtcNow;
                var specs = new (string user, int id, ScoreRank rank, long total, int combo, double acc, string[] mods, TimeSpan age)[]
                {
                    ("oracle", 2, ScoreRank.S, 1234567, 321, 0.9812, new[] { "HD", "DT" }, TimeSpan.FromDays(3.5)),
                    ("Second Player", 3, ScoreRank.A, 987654, 280, 0.9423, new string[0], TimeSpan.FromHours(2.5)),
                    ("Third", 4, ScoreRank.B, 654321, 150, 0.8765, new[] { "HD", "HR", "DT", "FL" }, TimeSpan.FromDays(200)),
                };
                realm.Write(r =>
                {
                    var beatmap = r.Find<BeatmapInfo>(beatmapId)!;
                    var ruleset = r.All<RulesetInfo>().First(x => x.ShortName == "osu");
                    for (int i = 0; i < Math.Min(count, specs.Length); i++)
                    {
                        var s = specs[i];
                        var score = new ScoreInfo(beatmap, ruleset, new RealmUser { Username = s.user, OnlineID = s.id })
                        {
                            Rank = s.rank,
                            TotalScore = s.total,
                            MaxCombo = s.combo,
                            Accuracy = s.acc,
                            Date = now - s.age,
                            Mods = s.mods.Select(code => (osu.Game.Rulesets.Mods.Mod)new OsuRuleset().CreateModFromAcronym(code)!).ToArray(),
                            Statistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300, [HitResult.Miss] = i },
                            MaximumStatistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300 + i },
                        };
                        r.Add(score);
                    }
                });
            }

            /// <summary>"DT" or "DT:SpeedChange=1.25" or "DA:CircleSize=6;ApproachRate=9": a mod of lazer's osu! ruleset with settings (by property name) set.</summary>
            private static osu.Game.Rulesets.Mods.Mod createFooterMod(string code)
            {
                string[] parts = code.Split(':', 2);
                var mod = new OsuRuleset().CreateModFromAcronym(parts[0]) ?? throw new ArgumentException($"lazer's osu! ruleset has no mod with acronym {parts[0]}");

                if (parts.Length == 2)
                {
                    foreach (string assignment in parts[1].Split(';'))
                    {
                        string[] kv = assignment.Split('=', 2);
                        var bindable = mod.GetType().GetProperty(kv[0])?.GetValue(mod) ?? throw new ArgumentException($"mod {parts[0]} has no setting {kv[0]}");
                        var valueProperty = bindable.GetType().GetProperty("Value")!;
                        var type = Nullable.GetUnderlyingType(valueProperty.PropertyType) ?? valueProperty.PropertyType;
                        valueProperty.SetValue(bindable, type == typeof(bool) ? bool.Parse(kv[1]) : Convert.ChangeType(kv[1], type, System.Globalization.CultureInfo.InvariantCulture));
                    }
                }

                return mod;
            }

            /// <summary>The stores that serve sprites: lazer's resources and the skins' own stores (see TextureNames).</summary>
            private void rebuildTextureNames()
            {
                var stores = new List<(string, osu.Framework.Graphics.Textures.TextureStore)>();
                stores.Add(("resources", Textures));

                if (Dependencies.Get<osu.Framework.Graphics.Textures.LargeTextureStore>() is { } large)
                    stores.Add(("resources/large", large));

                var prop = typeof(osu.Game.Skinning.Skin).GetProperty("Textures", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!;

                foreach (var src in SkinManager.AllSources)
                {
                    if (src is osu.Game.Skinning.Skin sk && prop.GetValue(sk) is osu.Framework.Graphics.Textures.TextureStore ts)
                        stores.Add(("skin:" + sk.SkinInfo.Value.Name + (sk == SkinManager.CurrentSkin.Value ? "" : " (fallback)"), ts));
                }

                TextureNames.Rebuild(stores);
            }

            private readonly HashSet<Drawable> clockFixed = new HashSet<Drawable>();

            /// <summary>
            /// lazer's CursorTrail gives itself <c>new FramedClock()</c>, a real-time stopwatch, and fades its pieces with it: the pixels of a frame then
            /// depend on wall time (the drawable tree does not show it). Such drawables get a clock made from the host's step clock instead.
            /// Done while the target loads, before the cursor has moved.
            /// </summary>
            private void stepWallClockDrawables(Drawable tree)
            {
                if (FreezeHost == null) return;

                UiTreeDump.Visit(tree, d =>
                {
                    for (var t = d.GetType(); t != null; t = t.BaseType)
                    {
                        if (t.Name == "CursorTrail")
                        {
                            if (clockFixed.Add(d))
                                d.Clock = new osu.Framework.Timing.FramedClock(FreezeHost.StepSource);

                            break;
                        }
                    }
                });
            }

            private static readonly int TIMEOUT_S = int.TryParse(Environment.GetEnvironmentVariable("ORACLE_TIMEOUT_S"), out int ts) ? ts : 120;
            private int lastCount = -1;
            private long stableSince;

            /// <summary>
            /// Screens and the HUD fill themselves from async loads that run on thread-pool threads in REAL time while the game clock runs
            /// as fast as the host can step it, so game time says nothing about whether they are done. The tree counts as settled when its
            /// drawable count has not changed for SETTLE_WALL_MS of wall time. (shortcut: a load that takes longer than that with no tree
            /// change in between is missed; raise SETTLE_WALL_MS via ORACLE_SETTLE_MS if a dump comes out half-built.)
            /// </summary>
            private bool settled(Drawable tree)
            {
                var lines = new List<string>();
                UiTreeDump.Dump(tree, 1000, false, lines);

                if (lines.Count != lastCount)
                {
                    lastCount = lines.Count;
                    stableSince = Environment.TickCount64;
                }

                return Environment.TickCount64 - stableSince >= SETTLE_WALL_MS;
            }

            private static readonly long SETTLE_WALL_MS = long.TryParse(Environment.GetEnvironmentVariable("ORACLE_SETTLE_MS"), out long v) ? v : 1000;

            // ORACLE_ISOLATE=1: the PNG of a snapshot shows the dump root's subtree alone. Every child that is not on the way from the game to the dump root
            // gets a fully transparent Colour for the frame that is captured (Colour takes no part in updating: Alpha would change what is present), and gets
            // its Colour back at the start of the next update. Nothing the trace or the tree dump reads is touched.
            private static readonly bool ISOLATE = Environment.GetEnvironmentVariable("ORACLE_ISOLATE") == "1";
            private readonly List<(Drawable d, osu.Framework.Graphics.Colour.ColourInfo c)> isolated = new List<(Drawable, osu.Framework.Graphics.Colour.ColourInfo)>();

            private void isolateDumpRoot(Drawable dumpRootNow)
            {
                var childrenOf = typeof(osu.Framework.Graphics.Containers.CompositeDrawable).GetProperty("InternalChildren", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)
                                 ?? throw new InvalidOperationException("CompositeDrawable.InternalChildren not found");

                for (Drawable? d = dumpRootNow; d?.Parent is osu.Framework.Graphics.Containers.CompositeDrawable parent; d = parent)
                {
                    foreach (Drawable sibling in (System.Collections.IEnumerable)childrenOf.GetValue(parent)!)
                    {
                        if (ReferenceEquals(sibling, d)) continue;
                        isolated.Add((sibling, sibling.Colour));
                        sibling.Colour = new osu.Framework.Graphics.Colour4(0, 0, 0, 0);
                    }
                }
            }

            private void restoreIsolated()
            {
                foreach (var (d, c) in isolated) d.Colour = c;
                isolated.Clear();
            }

            /// <summary>mod-select with ORACLE_MOD_IMPORT: waits until the difficulty cache's thread has finished what the last frame queued, so a star rating arrives in the same frame in every run.</summary>
            private void waitForDifficultyCache()
            {
                var cache = Dependencies.Get<BeatmapDifficultyCache>();
                var scheduler = (osu.Framework.Threading.ThreadedTaskScheduler)typeof(BeatmapDifficultyCache).GetField("updateScheduler", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(cache)!;
                bool idle() => scheduler.GetStatusString().Contains("running:0 pending:0");
                var limit = System.Diagnostics.Stopwatch.StartNew();
                while (limit.ElapsedMilliseconds < 20000)
                {
                    if (idle())
                    {
                        System.Threading.Thread.Sleep(15); // the continuation that hands the value to the update thread runs just after the task
                        if (idle()) return;
                    }
                    else System.Threading.Thread.Sleep(2);
                }
            }

            private bool syncDifficulty;

            protected override void Update()
            {
                if (syncDifficulty && setImportDone == null) waitForDifficultyCache();
                restoreIsolated();
                base.Update();

                // screens are pushed a few frames after the game finished loading: the game's own components (RulesetConfigCache, ...)
                // finish in their first update, and a screen whose async load starts earlier can ask for them too soon (seen with the GPU host)
                if (setImportDone != null && setImportDone()) setImportDone = null;

                if (deferredPush != null && setImportDone == null && ++updates >= 5)
                {
                    var push = deferredPush;
                    deferredPush = null;
                    applyRulesetSettings(Dependencies.Get<osu.Game.Rulesets.IRulesetConfigCache>());
                    push();
                }

                if (next >= times.Length && ShotHost != null && ShotHost.PendingCount == 0 && !exiting)
                {
                    exiting = true;
                    Host.Exit();
                }

                if (root != null && startHostTime == null)
                    stepWallClockDrawables(root);

                if (Failure != null || root == null || next >= times.Length)
                    return;

                if (Environment.TickCount64 - wallStart > TIMEOUT_S * 1000)
                {
                    Failure = $"timed out after {TIMEOUT_S} s of wall time (target {target}, root load state {root.LoadState}, started {startHostTime != null}{ProfileTimeoutNote()})";
                    Host.Exit();
                    return;
                }

                if (WindowInactive && Host.IsActive is osu.Framework.Bindables.Bindable<bool> activeBindable)
                {
                    bool active = WindowActiveAt != null && startHostTime != null && Clock.CurrentTime - startHostTime.Value + 1e-6 >= WindowActiveAt.Value;
                    if (activeBindable.Value != active) activeBindable.Value = active;
                }

                if (startHostTime == null && ready())
                {
                    startHostTime = Clock.CurrentTime;
                    FreezeHost!.Frozen = false;
                    if (TraceOn) beginTrace();
                    onStart?.Invoke();
                }
                else if (startHostTime != null && offsetStepAction != null && Clock.CurrentTime - startHostTime.Value + 1e-6 >= offsetStepAt)
                {
                    var step = offsetStepAction;
                    offsetStepAction = null;
                    step();
                }
                else if (startHostTime != null && pauseAction != null && Clock.CurrentTime - startHostTime.Value + 1e-6 >= pauseAt)
                {
                    var pause = pauseAction;
                    pauseAction = null;
                    System.Console.Error.WriteLine($"pause-at: firing at host {Clock.CurrentTime - startHostTime.Value}");
                    pause();
                }
                else if (startHostTime != null && TraceOn)
                    FreezeHost!.Frozen = screensLoading();

                // The Ranking tab is added asynchronously after the screen enters.
                if (ScoreRefresh && startHostTime != null && Clock.CurrentTime - startHostTime.Value >= 1000)
                {
                    if (scoreRows == null)
                    {
                        scoreRows = new ScoreRowsProbe(root);
                        dumpRoot = () => scoreRows.Wedge;
                        snapshotExtra = scoreRows.Snapshot;
                    }
                    scoreRows.Update(Clock.CurrentTime - startHostTime.Value);
                }

                if (FreezePlayerLoad && startHostTime != null && root is PlayerLoader freezeLoader)
                    FreezeHost!.Frozen = freezeLoader.CurrentPlayer?.LoadState == LoadState.Loading;
            }

            private ScoreRowsProbe? scoreRows;
            private long? resultsWaitStarted;

            protected override void UpdateAfterChildren()
            {
                base.UpdateAfterChildren();

                if (Failure != null || startHostTime == null)
                    return;

                // lazer's FrameStabilityContainer stops a catch-up after 10 ms of wall time and finishes it on the next frame (a cold first
                // judgement on Direct3D 11 takes longer). Calling its UpdateSubTree again goes on from the step it stopped at, as its own
                // loop would have, so the snapshot shows the uncut frame-stable state with no extra update pass (the old spinner's metre
                // draws RNG on every pass).
                if (catchUpPending?.Invoke() == true && finishCatchUp?.Invoke() != true)
                {
                    Failure = $"frame-stability catch-up cut off by lazer's 10 ms limit at {Clock.CurrentTime - startHostTime.Value} ms";
                    Host.Exit();
                    return;
                }

                if (scoreRows != null)
                {
                    FreezeHost!.Frozen = scoreRows.Waiting();
                    if (FreezeHost.Frozen)
                        return;
                }

                // Keep game time fixed during pending image, beatmap and performance loads.
                // A frozen frame still updates the real drawables, schedulers and load callbacks.
                if ((ResultsPanels || ResultsStats) && root != null &&
                    (ResultsOracle.AwaitingImages(root) || (ResultsStats && ResultsOracle.AwaitingStatistics(root))))
                {
                    bool firstWait = resultsWaitStarted == null;
                    resultsWaitStarted ??= Environment.TickCount64;
                    if (Environment.TickCount64 - resultsWaitStarted > 10000)
                        throw new TimeoutException($"Results panel did not finish loading at {Clock.CurrentTime - startHostTime.Value} ms");
                    FreezeHost!.Frozen = true;
                    // Include the first visible frame of the statistics panel before
                    // servicing callbacks with the stepped clock paused.
                    if (!ResultsStats || !firstWait)
                        return;
                }
                else if (ResultsPanels || ResultsStats)
                {
                    resultsWaitStarted = null;
                    FreezeHost!.Frozen = false;
                }

                if (TraceOn) pollProbes();

                if (next >= times.Length)
                    return;

                // a screen that is still loading (wall time) holds the clock, and the dump waits for it as well
                if (TraceOn && screensLoading())
                    return;

                // the profile target answers its Best scores request at 2000 ms and holds the clock while the rows load
                // (ProfileTarget.cs)
                if (profileOverlay != null && ProfileHold(Clock.CurrentTime - startHostTime.Value))
                    return;

                // the collections dialog's import mode holds the clock while its list items are built (CollectionsDialogTarget.cs)
                if (collectionsHold?.Invoke() == true)
                    return;

                double t = Clock.CurrentTime - startHostTime.Value;

                if (t + 1e-6 < times[next])
                    return;

                Drawable dumpRootNow = dumpRoot?.Invoke() ?? root!;

                rebuildTextureNames();
                var snap = new Snapshot { Time = t, HostTime = Clock.CurrentTime, GameplayTime = gameplayTime(), Extra = snapshotExtra?.Invoke() };
                UiTreeDump.Dump(dumpRootNow, maxDepth, onlyPresent, snap.Nodes);
                Snapshots.Add(snap);

                if (ShotHost != null)
                {
                    snap.Png = $"{Path.GetFileName(PngBase)}.t{times[next].ToString("0.###", System.Globalization.CultureInfo.InvariantCulture)}.png";
                    ShotHost.RequestCapture(Path.Combine(Path.GetDirectoryName(PngBase) ?? ".", snap.Png));
                    if (ISOLATE) isolateDumpRoot(dumpRootNow);
                }

                next++;

                if (next >= times.Length && ShotHost == null)
                    Host.Exit();
            }
        }
    }
}
