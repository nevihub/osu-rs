using System;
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
        private partial class UiGame
        {
            internal void SetupCollectionsDialogTarget()
            {
                var realm = (RealmAccess)typeof(OsuGameBase).GetField("realm", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)!.GetValue(this)!;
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
                RootDescription = "ManageCollectionsDialog shown over three seeded collections with fixed IDs (Favourites with 2 beatmap hashes, Practice with 0, To farm with 1), next to lazers DialogOverlay";
            }
        }
    }
}
