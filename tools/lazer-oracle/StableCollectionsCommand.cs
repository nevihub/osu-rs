using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;
using osu.Framework;
using osu.Framework.Platform;
using osu.Game;
using osu.Game.Collections;
using osu.Game.Database;
using osu.Game.Online.API;

namespace LazerOracle
{
    /// <summary>
    /// <c>stable-collections &lt;inputs folder&gt; -o out.json</c>: lazers <c>LegacyCollectionImporter</c> over the four fixed
    /// <c>collection.db</c> inputs in <c>reference/oracle-inputs/stable-import/</c> (made by <c>make_collection_inputs.py</c> there).
    /// For every input it prints what the private <c>readCollections</c> returns (invoked by reflection, the same private-member
    /// reflection the maintenance command uses for its settings classes). For the normal input it also seeds a scratch Realm with the
    /// collections "Favourites" (holding one md5 that is also in the file and one that is not) and "Other", runs the public
    /// <c>Import(stream)</c>, and prints every collection in the Realm afterwards in stored order. The seeded collections carry fixed
    /// GUIDs; collections the file creates get a fresh GUID inside lazers <see cref="BeatmapCollection"/> constructor, so their
    /// <c>id</c> is printed as <c>null</c> to keep two runs byte-identical (only the seeded ids are fixed, and only they survive a merge).
    /// Golden: <c>reference/golden/stable-import/collections.json</c>.
    /// </summary>
    public static class StableCollectionsCommand
    {
        // Must match make_collection_inputs.py in reference/oracle-inputs/stable-import/.
        private const string SHARED_MD5 = "0123456789abcdef0123456789abcdef";
        private const string SEED_ONLY_MD5 = "99999999999999999999999999999999";
        private const string OTHER_MD5 = "55555555555555555555555555555555";

        private static readonly string[] INPUT_FILES =
        {
            "collection-normal.db",
            "collection-truncated.db",
            "collection-empty.db",
            "collection-null-name.db",
        };

        private static readonly Guid SEEDED_FAVOURITES_ID = new Guid("11111111-1111-1111-1111-111111111111");
        private static readonly Guid SEEDED_OTHER_ID = new Guid("22222222-2222-2222-2222-222222222222");

        public static void Run(string inputsDir, string outPath)
        {
            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-stable-collections-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            string absInputs = Path.GetFullPath(inputsDir, oldCwd);
            CollectionsGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new CollectionsGame(absInputs, absOut);
                using var host = new HeadlessGameHost("lazer-oracle-stable-collections-" + Guid.NewGuid().ToString("N"), new HostOptions(), realtime: false);
                host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("stable-collections failed: " + game.Failure);
            if (!File.Exists(absOut))
                throw new InvalidOperationException("stable-collections: the host ended without writing the output");
        }

        private static string exceptionTypeName(Exception e)
        {
            if (e is TargetInvocationException tie && tie.InnerException != null)
                return tie.InnerException.GetType().Name;
            return e.GetType().Name;
        }

        private partial class CollectionsGame : OsuGameBase
        {
            private readonly string inputsDir;
            private readonly string outPath;
            private bool started;
            private Task? importTask;
            private Stream? importStream;
            private long frames;
            private readonly DateTime wallStart = DateTime.UtcNow;

            public string? Failure;

            // The same private-field reflection the maintenance command uses to reach the game's RealmAccess.
            private RealmAccess realmAccess() => (RealmAccess)typeof(OsuGameBase).GetField("realm", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(this)!;

            public CollectionsGame(string inputsDir, string outPath)
            {
                API = new DummyAPIAccess();
                this.inputsDir = inputsDir;
                this.outPath = outPath;
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();
            }

            protected override void Update()
            {
                base.Update();
                frames++;
                if (frames > 200000 || (DateTime.UtcNow - wallStart).TotalSeconds > 100)
                {
                    Failure = "stable-collections import did not finish";
                    Exit();
                    return;
                }

                if (importTask != null && importTask.IsCompleted)
                {
                    importStream?.Dispose();
                    importStream = null;
                    if (importTask.IsFaulted)
                        Failure = importTask.Exception?.ToString();
                    importTask = null;
                    if (Failure == null)
                    {
                        try { finish(); }
                        catch (Exception e) { Failure = e.ToString(); }
                    }
                    Exit();
                    return;
                }

                if (started) return;
                started = true;

                try
                {
                    startReadsAndImport();
                }
                catch (Exception e)
                {
                    Failure = e.ToString();
                    Exit();
                }
            }

            private readonly List<object> fileEntries = new List<object>();

            private object? readCollections(LegacyCollectionImporter importer, Stream stream)
            {
                // readCollections(Stream, ProgressNotification = null) is private in lazers LegacyCollectionImporter
                // (osu.Game/Database/LegacyCollectionImporter.cs:115); reached by reflection like the maintenance command does.
                var method = typeof(LegacyCollectionImporter).GetMethod("readCollections", BindingFlags.NonPublic | BindingFlags.Instance)
                             ?? throw new InvalidOperationException("LegacyCollectionImporter.readCollections not found");
                return method.Invoke(importer, new object?[] { stream, null });
            }

            private void startReadsAndImport()
            {
                var realm = realmAccess();

                foreach (string fileName in INPUT_FILES)
                {
                    string path = Path.Combine(inputsDir, fileName);
                    try
                    {
                        using var stream = File.OpenRead(path);
                        var importer = new LegacyCollectionImporter(realm);
                        var collections = (List<BeatmapCollection>)readCollections(importer, stream)!;
                        fileEntries.Add(new
                        {
                            file = fileName,
                            collections = collections.Select(c => new { name = c.Name, md5s = c.BeatmapMD5Hashes.ToArray() }).ToArray(),
                        });
                    }
                    catch (Exception e)
                    {
                        fileEntries.Add(new { file = fileName, error = exceptionTypeName(e) });
                    }
                }

                realm.Write(r =>
                {
                    r.Add(new BeatmapCollection("Favourites", new List<string> { SHARED_MD5, SEED_ONLY_MD5 }) { ID = SEEDED_FAVOURITES_ID });
                    r.Add(new BeatmapCollection("Other", new List<string> { OTHER_MD5 }) { ID = SEEDED_OTHER_ID });
                });

                importStream = File.OpenRead(Path.Combine(inputsDir, "collection-normal.db"));
                importTask = new LegacyCollectionImporter(realm).Import(importStream);
            }

            private void finish()
            {
                var realm = realmAccess();
                var after = new List<object>();
                realm.Run(r =>
                {
                    foreach (var c in r.All<BeatmapCollection>().OrderBy(c => c.Name, StringComparer.Ordinal))
                    {
                        // Seeded collections keep their fixed ids through the merge; file-created ones have random ids
                        // (BeatmapCollection constructor), printed as null so runs stay byte-identical.
                        string? id = (c.ID == SEEDED_FAVOURITES_ID || c.ID == SEEDED_OTHER_ID) ? c.ID.ToString() : null;
                        after.Add(new { id, name = c.Name, md5s = c.BeatmapMD5Hashes.ToArray() });
                    }
                });

                var output = new
                {
                    schema = 1,
                    kind = "stable-collections",
                    lazer_version = LoadedMap.LazerVersion,
                    files = fileEntries.ToArray(),
                    after_import = new { collections = after.ToArray() },
                };

                string? dir = Path.GetDirectoryName(outPath);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                File.WriteAllText(outPath, JsonSerializer.Serialize(output, new JsonSerializerOptions { WriteIndented = true }) + "\n", new UTF8Encoding(false));
            }
        }
    }
}
