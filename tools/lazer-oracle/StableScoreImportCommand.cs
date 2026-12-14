using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;
using osu.Framework;
using osu.Framework.Platform;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Database;
using osu.Game.IO.Legacy;
using osu.Game.Online.API;
using osu.Game.Online.API.Requests.Responses;
using osu.Game.Replays;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Scoring.Legacy;

namespace LazerOracle
{
    /// <summary>
    /// <c>stable-score-import &lt;map.osu&gt; -o out.json</c>: lazers real stable score import over a fixed stable folder.
    /// The given map is seeded in a scratch Realm (imported as a one-map set, like the maintenance command). A temp
    /// <c>Data/r</c> folder then holds: one valid osu! play of the seeded map, one of a map NOT in the Realm, one taiko
    /// play, one truncated file, one with the extension <c>.OSR</c>, one <c>.txt</c>, and an exact copy of the first
    /// under another name. The osu! plays are written by lazers <see cref="LegacyScoreEncoder"/> with
    /// <c>TotalScoreVersion</c> forced below <see cref="LegacyScoreEncoder.FIRST_LAZER_VERSION"/> (the encoder writes that
    /// field verbatim: LegacyScoreEncoder.cs:103), which is what makes the decoder treat them as stable scores and append
    /// ModClassic. The taiko play is written byte-by-byte with <see cref="SerializationWriter"/> following
    /// <c>LegacyScoreDecoder.Parse</c>, because this program references no taiko assembly to build its encoder input from;
    /// the importer only reads the header fields written there. <c>LegacyScoreImporter.GetStableImportPaths</c> (protected)
    /// is run through a small subclass, the paths are printed, and the files are imported through
    /// <c>ScoreManager.Import(tasks, new ImportParameters { Batch = true, PreferHardLinks = true })</c> exactly as
    /// <c>LegacyModelImporter.ImportFromStableAsync</c> does. Every ScoreInfo left in the Realm is printed, sorted by
    /// beatmap md5 then date. Golden: <c>reference/golden/stable-import/score-import.json</c>.
    /// </summary>
    public static class StableScoreImportCommand
    {
        // A stable version number: below FIRST_LAZER_VERSION (30000000) and at/above 20140721 (the decoder then reads an
        // int64 LegacyOnlineID, which both writers below emit).
        private const int STABLE_VERSION = 20240601;
        private const string UNKNOWN_MD5 = "abcdef0123456789abcdef0123456789";

        public static void Run(string mapPath, string outPath)
        {
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-stable-score-import-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            string absMap = Path.GetFullPath(mapPath, oldCwd);
            StableScoreGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new StableScoreGame(absMap, absOut);
                using var host = new HeadlessGameHost("lazer-oracle-stable-score-import-" + Guid.NewGuid().ToString("N"), new HostOptions(), realtime: false);
                host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("stable-score-import failed: " + game.Failure);
            if (!File.Exists(absOut))
                throw new InvalidOperationException("stable-score-import: the host ended without writing the output");
        }

        private static string md5Hex(string path)
        {
            using var md5 = MD5.Create();
            byte[] hash = md5.ComputeHash(File.ReadAllBytes(path));
            return Convert.ToHexString(hash).ToLowerInvariant();
        }

        // GetStableImportPaths is protected on LegacyScoreImporter; this subclass only widens it for the print.
        private sealed class PublicLegacyScoreImporter : LegacyScoreImporter
        {
            public PublicLegacyScoreImporter(IModelImporter<ScoreInfo> importer) : base(importer) { }

            public IEnumerable<string> Paths(Storage storage) => GetStableImportPaths(storage);
        }

        private partial class StableScoreGame : OsuGameBase
        {
            private readonly string mapFile;
            private readonly string outPath;
            private readonly string md5;
            private Task<Live<BeatmapSetInfo>>? importBeatmap;
            private Task? importScores;
            private string[] stableFileNames = Array.Empty<string>();
            private readonly SortedDictionary<string, string> fileBytes = new SortedDictionary<string, string>(StringComparer.Ordinal);
            private long frames;
            private readonly DateTime wallStart = DateTime.UtcNow;

            public string? Failure;

            // The same private-field reflection the maintenance command uses to reach the game's RealmAccess.
            private RealmAccess realmAccess() => (RealmAccess)typeof(OsuGameBase).GetField("realm", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(this)!;

            public StableScoreGame(string mapPath, string outPath)
            {
                API = new DummyAPIAccess();
                mapFile = mapPath;
                this.outPath = outPath;
                md5 = md5Hex(mapPath);
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();

                string osz = Path.Combine(Environment.CurrentDirectory, "oracle-stable.osz");
                using (var zip = System.IO.Compression.ZipFile.Open(osz, System.IO.Compression.ZipArchiveMode.Create))
                    System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapFile, "a.osu");

                importBeatmap = BeatmapManager.Import(new ImportTask(osz));
            }

            protected override void Update()
            {
                base.Update();
                frames++;
                if (frames > 200000 || (DateTime.UtcNow - wallStart).TotalSeconds > 100)
                {
                    Failure = "stable-score-import did not finish";
                    Exit();
                    return;
                }

                if (importBeatmap is { IsCompleted: true } && importScores == null)
                {
                    if (importBeatmap.IsFaulted)
                    {
                        Failure = importBeatmap.Exception?.ToString();
                        Exit();
                        return;
                    }

                    try
                    {
                        startScoreImport();
                    }
                    catch (Exception e)
                    {
                        Failure = e.ToString();
                        Exit();
                    }
                    return;
                }

                if (importScores is { IsCompleted: true })
                {
                    if (importScores.IsFaulted)
                        Failure = importScores.Exception?.ToString();
                    else
                    {
                        try { finish(); }
                        catch (Exception e) { Failure = e.ToString(); }
                    }
                    Exit();
                }
            }

            private static byte[] encodeOsuPlay(OsuRuleset osu, string beatmapMd5, string[] modAcronyms, long totalScore, int n300, int n100, int n50, int miss, int maxCombo, DateTimeOffset date)
            {
                var info = new ScoreInfo(new BeatmapInfo { MD5Hash = beatmapMd5 }, osu.RulesetInfo)
                {
                    Mods = modAcronyms.Select(a => osu.CreateModFromAcronym(a)!).ToArray(),
                    Date = date,
                    User = new APIUser { Username = "oracle" },
                    // The encoder writes TotalScoreVersion verbatim (LegacyScoreEncoder.cs:103); a stable number below
                    // FIRST_LAZER_VERSION is what makes the decoder treat the file as a stable score.
                    TotalScoreVersion = STABLE_VERSION,
                    TotalScore = totalScore,
                    MaxCombo = maxCombo,
                    Statistics = new Dictionary<HitResult, int>
                    {
                        [HitResult.Great] = n300,
                        [HitResult.Ok] = n100,
                        [HitResult.Meh] = n50,
                        [HitResult.Miss] = miss,
                    },
                };
                var score = new Score { Replay = new Replay(), ScoreInfo = info };

                using var ms = new MemoryStream();
                // No frames: the encoder's constructor accepts a null beatmap when every frame is already a legacy frame
                // (vacuously true with none), and the importer never reads replay frames for the stored ScoreInfo.
                new LegacyScoreEncoder(score, null).Encode(ms, leaveOpen: true);
                return ms.ToArray();
            }

            private static byte[] writeTaikoPlay(string beatmapMd5)
            {
                // Exactly the fields LegacyScoreDecoder.Parse reads for version 20240601, in order (ruleset byte 1 = taiko),
                // with an empty replay array (the decoder then reads no frames).
                using var ms = new MemoryStream();
                {
                    var sw = new SerializationWriter(ms, leaveOpen: true);
                    sw.Write((byte)1);
                    sw.Write(STABLE_VERSION);
                    sw.Write(beatmapMd5);
                    sw.Write("oracle");
                    sw.Write("00000000000000000000000000000000"); // score hash string; the decoder discards it
                    sw.Write((ushort)800);
                    sw.Write((ushort)100);
                    sw.Write((ushort)0);
                    sw.Write((ushort)0);
                    sw.Write((ushort)0);
                    sw.Write((ushort)50);
                    sw.Write(987654);
                    sw.Write((ushort)900);
                    sw.Write(false);
                    sw.Write(0); // legacy mods
                    sw.Write("");
                    sw.Write(new DateTime(2024, 3, 4, 5, 6, 7, DateTimeKind.Utc));
                    sw.WriteByteArray(Array.Empty<byte>());
                    sw.Write(0L);
                    sw.Flush();
                }
                return ms.ToArray();
            }

            private void startScoreImport()
            {
                string stableRoot = Path.Combine(Environment.CurrentDirectory, "stable-fixture");
                string rDir = Path.Combine(stableRoot, "Data", "r");
                Directory.CreateDirectory(rDir);

                var osu = new OsuRuleset();
                byte[] seeded = encodeOsuPlay(osu, md5, new[] { "HD", "DT" }, 1234567, 900, 80, 20, 10, 950,
                    new DateTimeOffset(2024, 1, 2, 3, 4, 5, TimeSpan.Zero));
                byte[] unknown = encodeOsuPlay(osu, UNKNOWN_MD5, Array.Empty<string>(), 765432, 500, 50, 10, 40, 480,
                    new DateTimeOffset(2024, 2, 3, 4, 5, 6, TimeSpan.Zero));

                File.WriteAllBytes(Path.Combine(rDir, "seeded.osr"), seeded);
                File.WriteAllBytes(Path.Combine(rDir, "seeded-copy.osr"), seeded);
                File.WriteAllBytes(Path.Combine(rDir, "seeded-upper.OSR"), seeded);
                File.WriteAllBytes(Path.Combine(rDir, "seeded.txt"), seeded);
                File.WriteAllBytes(Path.Combine(rDir, "unknown.osr"), unknown);
                File.WriteAllBytes(Path.Combine(rDir, "taiko.osr"), writeTaikoPlay(md5));
                File.WriteAllBytes(Path.Combine(rDir, "truncated.osr"), seeded.Take(48).ToArray());

                // The files themselves, so a test can replay this run without lazer's encoder.
                foreach (string f in Directory.GetFiles(rDir))
                    fileBytes[Path.GetFileName(f)] = Convert.ToBase64String(File.ReadAllBytes(f));

                var storage = new NativeStorage(stableRoot);
                var legacyImporter = new PublicLegacyScoreImporter(ScoreManager);
                string[] paths = legacyImporter.Paths(storage).ToArray();
                stableFileNames = paths.Select(p => Path.GetFileName(p)).OrderBy(n => n, StringComparer.Ordinal).ToArray();

                var tasks = paths.Select(p => new ImportTask(p)).ToArray();
                // LegacyModelImporter.ImportFromStableAsync: Importer.Import(tasks, Batch = true, PreferHardLinks = true).
                importScores = ScoreManager.Import(tasks, new ImportParameters { Batch = true, PreferHardLinks = true });
            }

            private void finish()
            {
                var realm = realmAccess();
                var rows = new List<(string md5, string date, object row)>();
                realm.Run(r =>
                {
                    foreach (var s in r.All<ScoreInfo>().ToList())
                    {
                        string beatmapMd5 = s.BeatmapInfo?.MD5Hash ?? "";
                        string date = s.Date.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture);
                        rows.Add((beatmapMd5, date, new
                        {
                            beatmap_md5 = beatmapMd5,
                            date,
                            total_score = s.TotalScore,
                            legacy_total_score = s.LegacyTotalScore,
                            total_score_without_mods = s.TotalScoreWithoutMods,
                            accuracy = s.Accuracy,
                            max_combo = s.MaxCombo,
                            rank = s.Rank.ToString(),
                            mods = s.Mods.Select(m => m.Acronym).ToArray(),
                            great = s.Statistics.GetValueOrDefault(HitResult.Great),
                            ok = s.Statistics.GetValueOrDefault(HitResult.Ok),
                            meh = s.Statistics.GetValueOrDefault(HitResult.Meh),
                            miss = s.Statistics.GetValueOrDefault(HitResult.Miss),
                            is_legacy_score = s.IsLegacyScore,
                            ruleset = s.Ruleset.ShortName,
                        }));
                    }
                });

                object[] sorted = rows
                    .OrderBy(t => t.md5, StringComparer.Ordinal)
                    .ThenBy(t => t.date, StringComparer.Ordinal)
                    .Select(t => t.row)
                    .ToArray();

                var output = new
                {
                    schema = 1,
                    kind = "stable-score-import",
                    lazer_version = LoadedMap.LazerVersion,
                    map_md5 = md5,
                    unknown_md5 = UNKNOWN_MD5,
                    stable_paths = stableFileNames,
                    files = fileBytes,
                    scores = sorted,
                };

                string? dir = Path.GetDirectoryName(outPath);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                File.WriteAllText(outPath, JsonSerializer.Serialize(output, new JsonSerializerOptions { WriteIndented = true }) + "\n", new UTF8Encoding(false));
            }
        }
    }
}
