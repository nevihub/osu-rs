using System;
using System.Collections.Generic;
using System.IO;
using osu.Framework.Testing;
using System.Linq;
using osu.Framework.Allocation;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game;
using osu.Game.Collections;
using osu.Game.Database;
using osu.Game.Overlays;
using osu.Game.Tests.Visual;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `collections-dialog` target's half of UiGame (the rest is in UiTreeCommand.cs): lazers
        // ManageCollectionsDialog shown (Show() at t=0) over a scratch realm seeded with three collections with
        // fixed IDs (00000000-0000-0000-0000-00000000000<i>), so the dump is the same in every run:
        // "Favourites" with 2 beatmap hashes, "Practice" with 0 (its delete button removes it at once) and
        // "To farm" with 1 (its delete button pushes a DeleteCollectionDialog on the DialogOverlay next to it,
        // as in OsuGame where both overlays sit in the same overlay content). The dump root is the holder, so
        // the confirmation dialog is in the dump too. The script (scripts/collections-dialog.json) creates a
        // collection through the new entry, renames one in place, filters by the search box, and deletes both
        // kinds.
        //
        // With --import-collection-db <file> the seeded three are replaced by the StableCollectionsCommand seeds
        // ("Favourites" holding one md5 that is also in the file and one that is not, and "Other", with that
        // command's fixed GUIDs 11111111-.../22222222-...) and lazers real LegacyCollectionImporter.Import runs
        // over the file before the dialog is created, so the dialog lists lazers merged collections exactly as a
        // lazer that imported a stable collection.db shows them. Capture this mode without a script (the merged
        // names and counts are the whole point; the scripted edits stay proven by the seeded capture above).
        // Collections the file creates carry the random GUID of lazers BeatmapCollection constructor (and its
        // UtcNow LastModified): neither reaches the dump, which holds no collection IDs or dates (the dialog
        // shows only names and hash counts), so two runs agree byte for byte apart from wall_ms/host_time.
        private partial class UiGame
        {
            /// <summary>Import mode only: true while the clock is held for the list items (see below).</summary>
            private Func<bool>? collectionsHold;

            internal void SetupCollectionsDialogTarget()
            {
                var realm = (RealmAccess)typeof(OsuGameBase).GetField("realm", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(this)!;
                if (ImportCollectionDb != null)
                {
                    // Must match StableCollectionsCommand.cs (its SHARED_MD5/SEED_ONLY_MD5/OTHER_MD5 and GUIDs) and
                    // reference/oracle-inputs/stable-import/make_collection_inputs.py.
                    realm.Write(r =>
                    {
                        r.RemoveAll<BeatmapCollection>();
                        r.Add(new BeatmapCollection("Favourites", new List<string> { "0123456789abcdef0123456789abcdef", "99999999999999999999999999999999" })
                        {
                            ID = new Guid("11111111-1111-1111-1111-111111111111")
                        });
                        r.Add(new BeatmapCollection("Other", new List<string> { "55555555555555555555555555555555" })
                        {
                            ID = new Guid("22222222-2222-2222-2222-222222222222")
                        });
                    });
                    using (var stream = File.OpenRead(ImportCollectionDb))
                        new LegacyCollectionImporter(realm).Import(stream).GetAwaiter().GetResult();
                }
                else
                {
                    realm.Write(r =>
                    {
                        r.RemoveAll<BeatmapCollection>();
                        r.Add(new BeatmapCollection("Favourites", new System.Collections.Generic.List<string> { "oracle-md5-1", "oracle-md5-2" })
                        {
                            ID = new Guid("00000000-0000-0000-0000-000000000001")
                        });
                        r.Add(new BeatmapCollection("Practice", new System.Collections.Generic.List<string>())
                        {
                            ID = new Guid("00000000-0000-0000-0000-000000000002")
                        });
                        r.Add(new BeatmapCollection("To farm", new System.Collections.Generic.List<string> { "oracle-md5-3" })
                        {
                            ID = new Guid("00000000-0000-0000-0000-000000000003")
                        });
                    });
                }

                var music = new MusicController();
                var dialogs = new DialogOverlay();
                var manage = new ManageCollectionsDialog();
                var holder = new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[]
                    {
                        (typeof(MusicController), music),
                        (typeof(IDialogOverlay), dialogs),
                    },
                    Children = new Drawable[] { music, manage, dialogs },
                };
                Add(holder);
                root = holder;
                ready = () => manage.LoadState >= LoadState.Loaded && dialogs.LoadState >= LoadState.Loaded && settled(holder);
                onStart = () => manage.Show();
                if (ImportCollectionDb != null)
                {
                    // The list items are built in wall time after the dialog first becomes present. Items that land while
                    // PopIn still runs leave layout values that differ between runs (up to 1 px at 600 ms, measured
                    // 2026-12-14), so the stepped clock stands still from the dialog's first present frame until one item
                    // per collection exists.
                    int expected = realm.Run(r => r.All<BeatmapCollection>().Count());
                    bool itemsPending = true;
                    collectionsHold = () =>
                    {
                        if (!itemsPending || !manage.IsPresent) return false;
                        int have = manage.ChildrenOfType<Drawable>().Count(d => d.GetType().Name == "DrawableCollectionListItem");
                        itemsPending = have < expected;
                        FreezeHost!.Frozen = itemsPending;
                        return itemsPending;
                    };
                }
                RootDescription = ImportCollectionDb != null
                    ? $"ManageCollectionsDialog shown over a scratch realm seeded with Favourites (11111111-1111-1111-1111-111111111111) and Other (22222222-2222-2222-2222-222222222222) after lazers LegacyCollectionImporter.Import over {Path.GetFileName(ImportCollectionDb)}, next to lazers DialogOverlay"
                    : "ManageCollectionsDialog shown over three seeded collections with fixed IDs (Favourites with 2 beatmap hashes, Practice with 0, To farm with 1), next to lazers DialogOverlay";
            }
        }
    }
}
