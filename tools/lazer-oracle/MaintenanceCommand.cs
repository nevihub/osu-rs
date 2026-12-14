using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;
using osu.Framework.Platform;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Collections;
using osu.Game.Configuration;
using osu.Game.Database;
using osu.Game.Localisation;
using osu.Game.Online.API;
using osu.Game.Overlays.Notifications;
using osu.Game.Overlays.Settings.Sections.Maintenance;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Mods;
using osu.Game.Scoring;
using osu.Game.Skinning;
using osu.Framework;
using osu.Game.Models;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Scoring;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>maintenance &lt;mapA.osu&gt; &lt;mapB.osu&gt; -o out.json</c>: lazers Settings &gt; Maintenance actions on a
    /// scratch realm seeded with a fixed set (two imported sets - the first carrying two dummy video files - one
    /// imported skin, two scores on the first set, two collections, two mod presets, one hidden difficulty and two
    /// non-zero per-beatmap offsets), then the buttons' own calls in a fixed order:
    /// <c>BeatmapManager.RestoreAll</c> (restore hidden), <c>DeleteAllVideos</c>, <c>ResetAllOffsets</c>,
    /// <c>Delete</c>, <c>DeleteAllVideos</c> again, <c>UndeleteAll</c>, <c>DeleteAllVideos</c> again,
    /// <c>CollectionsSettings.deleteAllCollections</c>, <c>ModPresetSettings.deleteAllModPresets</c> twice,
    /// <c>undeleteModPresets</c> twice, <c>SkinManager.Delete</c>, <c>ScoreManager.Delete</c>.
    /// After every action the state of exactly the seeded items is written (visible/pending sets with difficulties,
    /// hidden flags, offsets and video file names; skins; scores; collections; presets), the count that changed and
    /// the notification text lazers posted (for collections/presets, whose settings classes post through the
    /// notification overlay this host does not provide, the text is lazers own MaintenanceSettingsStrings value for
    /// the returned bool). The fixed DateTimeOffsets and collection GUIDs keep runs identical. Nothing outside the
    /// scratch folder is touched.
    /// </summary>
    public static class MaintenanceCommand
    {
        private sealed class DiffState
        {
            public string Md5 = "";
            public bool Hidden;
            public double Offset;
        }

        private sealed class SetState
        {
            public string Key = "";
            public bool Pending;
            public List<DiffState> Difficulties = new List<DiffState>();
            public List<string> Videos = new List<string>();
        }

        private sealed class State
        {
            public List<SetState> SetsVisible = new List<SetState>();
            public List<string> SetsPending = new List<string>();
            public List<string> SkinsVisible = new List<string>();
            public List<string> SkinsPending = new List<string>();
            public List<string> ScoresVisible = new List<string>();
            public List<string> ScoresPending = new List<string>();
            public List<object> Collections = new List<object>();
            public List<object> PresetsVisible = new List<object>();
            public List<object> PresetsPending = new List<object>();
        }

        public static void Run(string mapA, string mapB, string outPath)
        {
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-maintenance-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            string absA = Path.GetFullPath(mapA, oldCwd);
            string absB = Path.GetFullPath(mapB, oldCwd);
            MaintenanceGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new MaintenanceGame(absA, absB, absOut);
                using var host = new HeadlessGameHost("lazer-oracle-maintenance-" + Guid.NewGuid().ToString("N"), new HostOptions(), realtime: false);
                host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("maintenance failed: " + game.Failure);
            if (!File.Exists(absOut))
                throw new InvalidOperationException("maintenance: the host ended without writing the output");
        }

        private static string md5Hex(string path)
        {
            using var md5 = MD5.Create();
            byte[] hash = md5.ComputeHash(File.ReadAllBytes(path));
            return Convert.ToHexString(hash).ToLowerInvariant();
        }

        private partial class MaintenanceGame : OsuGameBase
        {
            private readonly string mapAFile;
            private readonly string mapBFile;
            private readonly string outPath;
            private readonly string md5A;
            private readonly string md5B;

            private Task<Live<BeatmapSetInfo>>? importA;
            private Task<Live<BeatmapSetInfo>>? importB;
            private Task<Live<SkinInfo>>? importSkin;
            private bool ran;
            private long frames;
            private readonly DateTime wallStart = DateTime.UtcNow;

            public string? Failure;

            private RealmAccess realmAccess() => (RealmAccess)typeof(OsuGameBase).GetField("realm", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(this)!;

            private readonly List<Notification> notifications = new List<Notification>();

            public MaintenanceGame(string mapA, string mapB, string outPath)
            {
                API = new DummyAPIAccess();
                mapAFile = mapA;
                mapBFile = mapB;
                this.outPath = outPath;
                md5A = md5Hex(mapA);
                md5B = md5Hex(mapB);
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();

                string oszA = Path.Combine(Environment.CurrentDirectory, "oracle-a.osz");
                using (var zip = System.IO.Compression.ZipFile.Open(oszA, System.IO.Compression.ZipArchiveMode.Create))
                {
                    System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapAFile, "a.osu");
                    writeEntry(zip, "a-first.mp4", "first video");
                    writeEntry(zip, "b-second.mp4", "second video");
                }

                string oszB = Path.Combine(Environment.CurrentDirectory, "oracle-b.osz");
                using (var zip = System.IO.Compression.ZipFile.Open(oszB, System.IO.Compression.ZipArchiveMode.Create))
                    System.IO.Compression.ZipFileExtensions.CreateEntryFromFile(zip, mapBFile, "b.osu");

                // Named after the skin.ini Name below: SkinImporter appends "[archive]" to the name when they
                // differ (SkinImporter.cs:149-153), and the golden should carry just the skin's own name.
                string osk = Path.Combine(Environment.CurrentDirectory, "Oracle Skin.osk");
                using (var zip = System.IO.Compression.ZipFile.Open(osk, System.IO.Compression.ZipArchiveMode.Create))
                    writeEntry(zip, "skin.ini", "[General]\nName: Oracle Skin\nAuthor: oracle\n");

                importA = BeatmapManager.Import(new ImportTask(oszA));
                importB = BeatmapManager.Import(new ImportTask(oszB));
                importSkin = SkinManager.Import(new ImportTask(osk));
            }

            private static void writeEntry(System.IO.Compression.ZipArchive zip, string name, string contents)
            {
                var entry = zip.CreateEntry(name);
                using var stream = entry.Open();
                byte[] bytes = Encoding.UTF8.GetBytes(contents);
                stream.Write(bytes, 0, bytes.Length);
            }

            protected override void Update()
            {
                base.Update();
                if (ran) return;
                frames++;
                if (frames > 200000 || (DateTime.UtcNow - wallStart).TotalSeconds > 100)
                {
                    Failure = "imports did not finish";
                    ran = true;
                    Exit();
                    return;
                }

                if (importA is { IsCompleted: true } && importB is { IsCompleted: true } && importSkin is { IsCompleted: true })
                {
                    if (importA.IsFaulted) Failure = importA.Exception?.ToString();
                    else if (importB.IsFaulted) Failure = importB.Exception?.ToString();
                    else if (importSkin.IsFaulted) Failure = importSkin.Exception?.ToString();

                    ran = true;
                    if (Failure == null)
                    {
                        try { runSequence(); }
                        catch (Exception e) { Failure = e.ToString(); }
                    }

                    Exit();
                }
            }

            private bool isVideo(string filename) => SupportedExtensions.VIDEO_EXTENSIONS.Any(ex => filename.EndsWith(ex, StringComparison.OrdinalIgnoreCase));

            private State snapshot(RealmAccess realm)
            {
                var st = new State();
                realm.Run(r =>
                {
                    foreach (var (key, md5) in new[] { ("a", md5A), ("b", md5B) })
                    {
                        var set = r.All<BeatmapSetInfo>().ToList().FirstOrDefault(s => s.Beatmaps.Any(b => b.MD5Hash == md5));
                        if (set == null) throw new InvalidOperationException($"seeded set for {md5} is missing after import");

                        if (set.DeletePending)
                        {
                            st.SetsPending.Add(key);
                        }
                        else
                        {
                            st.SetsVisible.Add(new SetState
                            {
                                Key = key,
                                Pending = false,
                                Difficulties = set.Beatmaps.OrderBy(b => b.MD5Hash, StringComparer.Ordinal)
                                    .Select(b => new DiffState { Md5 = b.MD5Hash ?? "", Hidden = b.Hidden, Offset = b.UserSettings?.Offset ?? 0 }).ToList(),
                                Videos = set.Files.Select(f => f.Filename).Where(isVideo).OrderBy(x => x, StringComparer.Ordinal).ToList(),
                            });
                        }
                    }

                    foreach (var skin in r.All<SkinInfo>().Where(s => s.Name == "Oracle Skin"))
                    {
                        if (skin.DeletePending) st.SkinsPending.Add(skin.Name);
                        else st.SkinsVisible.Add(skin.Name);
                    }

                    foreach (var score in r.All<ScoreInfo>().ToList().Where(s => s.BeatmapInfo != null && s.BeatmapInfo.MD5Hash == md5A))
                    {
                        string id = $"{md5A}:{score.Date.ToUnixTimeMilliseconds()}:{score.TotalScore}";
                        if (score.DeletePending) st.ScoresPending.Add(id);
                        else st.ScoresVisible.Add(id);
                    }

                    foreach (var c in r.All<BeatmapCollection>().OrderBy(c => c.Name, StringComparer.Ordinal))
                        st.Collections.Add(new { name = c.Name, md5s = c.BeatmapMD5Hashes.OrderBy(x => x, StringComparer.Ordinal).ToArray() });

                    foreach (var p in r.All<ModPreset>().OrderBy(p => p.Name, StringComparer.Ordinal))
                    {
                        var item = (object)new { name = p.Name, mods = p.Mods.Select(m => m.Acronym).ToArray() };
                        if (p.DeletePending) st.PresetsPending.Add(item);
                        else st.PresetsVisible.Add(item);
                    }
                });
                st.SkinsVisible.Sort(StringComparer.Ordinal);
                st.SkinsPending.Sort(StringComparer.Ordinal);
                st.ScoresVisible.Sort(StringComparer.Ordinal);
                st.ScoresPending.Sort(StringComparer.Ordinal);
                st.SetsPending.Sort(StringComparer.Ordinal);
                return st;
            }

            private object stateJson(State st) => new
            {
                sets_visible = st.SetsVisible.Select(s => new
                {
                    key = s.Key,
                    difficulties = s.Difficulties.Select(d => new { md5 = d.Md5, hidden = d.Hidden, offset_ms = d.Offset }).ToArray(),
                    videos = s.Videos.ToArray(),
                }).ToArray(),
                sets_pending = st.SetsPending.ToArray(),
                skins_visible = st.SkinsVisible.ToArray(),
                skins_pending = st.SkinsPending.ToArray(),
                scores_visible = st.ScoresVisible.ToArray(),
                scores_pending = st.ScoresPending.ToArray(),
                collections = st.Collections.ToArray(),
                presets_visible = st.PresetsVisible.ToArray(),
                presets_pending = st.PresetsPending.ToArray(),
            };

            private string? lastNotificationText()
            {
                if (notifications.Count == 0) return null;
                return notifications[^1] switch
                {
                    ProgressNotification pn => pn.State == ProgressNotificationState.Completed ? pn.CompletionText.ToString() : pn.Text.ToString(),
                    ProgressCompletionNotification pc => pc.Text.ToString(),
                    var other => other.ToString(),
                };
            }

            private void seed()
            {
                var realm = realmAccess();
                realm.Write(r =>
                {
                    var setA = r.All<BeatmapSetInfo>().ToList().First(s => s.Beatmaps.Any(b => b.MD5Hash == md5A));
                    var setB = r.All<BeatmapSetInfo>().ToList().First(s => s.Beatmaps.Any(b => b.MD5Hash == md5B));
                    var beatmapA = setA.Beatmaps.First(b => b.MD5Hash == md5A);
                    var beatmapB = setB.Beatmaps.First(b => b.MD5Hash == md5B);
                    var ruleset = r.All<RulesetInfo>().First(x => x.ShortName == "osu");

                    beatmapB.Hidden = true;
                    if (beatmapA.UserSettings == null) beatmapA.UserSettings = new BeatmapUserSettings();
                    if (beatmapB.UserSettings == null) beatmapB.UserSettings = new BeatmapUserSettings();
                    beatmapA.UserSettings.Offset = 12.5;
                    beatmapB.UserSettings.Offset = -3.0;

                    var date = new DateTimeOffset(2024, 1, 2, 3, 4, 5, TimeSpan.Zero);
                    var scoreSpecs = new (string user, long total, DateTimeOffset at)[]
                    {
                        ("oracle-a", 1234567, date),
                        ("oracle-b", 987654, date.AddDays(1)),
                    };
                    foreach (var (user, total, at) in scoreSpecs)
                    {
                        var score = new ScoreInfo(beatmapA, ruleset, new RealmUser { Username = user, OnlineID = 9001 })
                        {
                            TotalScore = total,
                            Date = at,
                            Rank = ScoreRank.S,
                            MaxCombo = 300,
                            Accuracy = 0.98,
                            Statistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300 },
                            MaximumStatistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300 },
                        };
                        r.Add(score);
                    }

                    r.Add(new BeatmapCollection("Fav", new List<string> { md5A }) { ID = new Guid("00000000-0000-0000-0000-000000000001") });
                    r.Add(new BeatmapCollection("Practice", new List<string>()) { ID = new Guid("00000000-0000-0000-0000-000000000002") });

                    var osu = new OsuRuleset();
                    r.Add(new ModPreset { Name = "HR farm", Description = "", Ruleset = ruleset, Mods = new[] { osu.CreateModFromAcronym("HR")! } });
                    r.Add(new ModPreset { Name = "HD play", Description = "", Ruleset = ruleset, Mods = new[] { osu.CreateModFromAcronym("HD")!, osu.CreateModFromAcronym("DT")! } });
                });
                // The seeded skin becomes the current one, as a player who imported and selected it would have it.
                var skin = importSkin!.Result;
                SkinManager.CurrentSkinInfo.Value = skin;
            }

            private object invokeSettings(object instance, string method)
            {
                var type = instance.GetType();
                const BindingFlags flags = BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Public;
                var realmProp = type.GetProperty("realm", flags) ?? throw new InvalidOperationException($"{type.Name} has no realm property: {string.Join(",", type.GetProperties(flags | BindingFlags.FlattenHierarchy).Select(p => p.Name))}");
                realmProp.SetValue(instance, realmAccess());
                var m = type.GetMethod(method, flags) ?? throw new InvalidOperationException($"{type.Name} has no {method} method: {string.Join(",", type.GetMethods(flags | BindingFlags.FlattenHierarchy).Select(x => x.Name))}");
                // CollectionsSettings.deleteAllCollections is void (it posts the notification itself, through the
                // overlay this host does not provide); ModPresetSettings' two methods return the bool. A void
                // method invokes to null, which the caller reads as "no return value".
                return m.Invoke(instance, null)!;
            }

            private void runSequence()
            {
                var realm = realmAccess();
                BeatmapManager.PostNotification = n => notifications.Add(n);
                SkinManager.PostNotification = n => notifications.Add(n);
                ScoreManager.PostNotification = n => notifications.Add(n);

                seed();

                var steps = new List<object>();
                State prev = snapshot(realm);

                void step(string action, Action run, Func<State, State, int> changed, Func<string?> notification)
                {
                    notifications.Clear();
                    run();
                    State now = snapshot(realm);
                    steps.Add(new
                    {
                        action,
                        count = changed(prev, now),
                        lazer_notification = notification(),
                        state = stateJson(now),
                    });
                    prev = now;
                }

                int visibleVideos(State s) => s.SetsVisible.Sum(x => x.Videos.Count);
                int pendingSets(State s) => s.SetsPending.Count;
                int hiddenCount(State s) => s.SetsVisible.Sum(x => x.Difficulties.Count(d => d.Hidden));
                // ResetAllOffsets rewrites every beatmap (pending sets included); at this step both sets are
                // visible, so the visible nonzero count is the number that changed.
                int nonzeroOffsets(State s) => s.SetsVisible.Sum(x => x.Difficulties.Count(d => d.Offset != 0));

                step("seed", () => { }, (a, b) => 0, () => null);

                step("restore_hidden_difficulties", () => BeatmapManager.RestoreAll(),
                    (a, b) => hiddenCount(a) - hiddenCount(b), () => lastNotificationText());

                step("delete_beatmap_videos", () => BeatmapManager.DeleteAllVideos(),
                    (a, b) => visibleVideos(a) - visibleVideos(b), () => lastNotificationText());

                step("reset_offsets", () => BeatmapManager.ResetAllOffsets(),
                    (a, b) => nonzeroOffsets(a), () => lastNotificationText());

                step("delete_beatmaps", () => BeatmapManager.Delete(),
                    (a, b) => pendingSets(b) - pendingSets(a), () => lastNotificationText());

                step("delete_beatmap_videos_pending", () => BeatmapManager.DeleteAllVideos(),
                    (a, b) => visibleVideos(a) - visibleVideos(b), () => lastNotificationText());

                step("restore_beatmaps", () => BeatmapManager.UndeleteAll(),
                    (a, b) => pendingSets(a) - pendingSets(b), () => lastNotificationText());

                step("delete_beatmap_videos_restored", () => BeatmapManager.DeleteAllVideos(),
                    (a, b) => visibleVideos(a) - visibleVideos(b), () => lastNotificationText());

                // CollectionsSettings.deleteAllCollections is void: whether anything was deleted is the realm
                // diff (its own anyDeleted bool only picks the notification text, taken from the same strings).
                bool collectionsDeleted = false;
                step("delete_collections", () =>
                    {
                        collectionsDeleted = realmAccess().Run(r => r.All<BeatmapCollection>().Any());
                        invokeSettings(new CollectionsSettings(), "deleteAllCollections");
                    },
                    (a, b) => a.Collections.Count - b.Collections.Count,
                    () => (collectionsDeleted ? MaintenanceSettingsStrings.DeletedAllCollections : MaintenanceSettingsStrings.NoCollectionsFoundToDelete).ToString());

                bool presetsDeleted = false;
                step("delete_mod_presets", () => presetsDeleted = (bool)invokeSettings(new ModPresetSettings(), "deleteAllModPresets"),
                    (a, b) => b.PresetsPending.Count - a.PresetsPending.Count,
                    () => (presetsDeleted ? MaintenanceSettingsStrings.DeletedAllModPresets : MaintenanceSettingsStrings.NoModPresetsFoundToDelete).ToString());

                step("delete_mod_presets_again", () => presetsDeleted = (bool)invokeSettings(new ModPresetSettings(), "deleteAllModPresets"),
                    (a, b) => b.PresetsPending.Count - a.PresetsPending.Count,
                    () => (presetsDeleted ? MaintenanceSettingsStrings.DeletedAllModPresets : MaintenanceSettingsStrings.NoModPresetsFoundToDelete).ToString());

                bool presetsRestored = false;
                step("restore_mod_presets", () => presetsRestored = (bool)invokeSettings(new ModPresetSettings(), "undeleteModPresets"),
                    (a, b) => a.PresetsPending.Count - b.PresetsPending.Count,
                    () => (presetsRestored ? MaintenanceSettingsStrings.RestoredAllDeletedModPresets : MaintenanceSettingsStrings.NoModPresetsFoundToRestore).ToString());

                step("restore_mod_presets_again", () => presetsRestored = (bool)invokeSettings(new ModPresetSettings(), "undeleteModPresets"),
                    (a, b) => a.PresetsPending.Count - b.PresetsPending.Count,
                    () => (presetsRestored ? MaintenanceSettingsStrings.RestoredAllDeletedModPresets : MaintenanceSettingsStrings.NoModPresetsFoundToRestore).ToString());

                step("delete_skins", () => SkinManager.Delete(),
                    (a, b) => b.SkinsPending.Count - a.SkinsPending.Count, () => lastNotificationText());

                step("delete_scores", () => ScoreManager.Delete(),
                    (a, b) => b.ScoresPending.Count - a.ScoresPending.Count, () => lastNotificationText());

                var output = new
                {
                    schema = 1,
                    kind = "maintenance",
                    lazer_version = LoadedMap.LazerVersion,
                    maps = new { a_md5 = md5A, b_md5 = md5B },
                    dialog_bodies = new
                    {
                        beatmaps = DeleteConfirmationContentStrings.Beatmaps.ToString(),
                        beatmap_videos = DeleteConfirmationContentStrings.BeatmapVideos.ToString(),
                        offsets = DeleteConfirmationContentStrings.Offsets.ToString(),
                        skins = DeleteConfirmationContentStrings.Skins.ToString(),
                        collections = DeleteConfirmationContentStrings.Collections.ToString(),
                        scores = DeleteConfirmationContentStrings.Scores.ToString(),
                        mod_presets = DeleteConfirmationContentStrings.ModPresets.ToString(),
                    },
                    steps,
                };

                string? dir = Path.GetDirectoryName(outPath);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                File.WriteAllText(outPath, JsonSerializer.Serialize(output, new JsonSerializerOptions { WriteIndented = true }) + "\n", new UTF8Encoding(false));
            }
        }
    }
}
