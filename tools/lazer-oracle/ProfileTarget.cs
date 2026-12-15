using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Testing;
using osu.Game.Beatmaps;
using osu.Game.Online.API;
using osu.Game.Online.API.Requests;
using osu.Game.Online.API.Requests.Responses;
using osu.Game.Scoring;
using osu.Game.Tests.Visual;
using osu.Game.Users;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `profile` target's half of UiGame (the rest is in UiTreeCommand.cs): lazers UserProfileOverlay
        // shown (ShowUser at t=0) for a fixed fake user, its API requests answered from fixed data through
        // DummyAPIAccess.HandleRequest, so the dump is the same in every run. Capture (see README):
        //   ui-tree profile --only-present --size 1200x2400 --step-ms 4 --times 300,6000 -o <out.json>
        // `TriggerSuccess` on APIRequest<T> is internal (APIRequest.cs), so it is invoked by reflection;
        // the scores request's score type and pagination are private fields, read the same way. The
        // container asks for one more item than a page (limit+1) to know whether more remain
        // (PaginatedProfileSubsection.showMore), so the first best request (offset 0, limit 6) is
        // answered with the five fake best scores plus one probe item the container discards undrawn.
        // ProfileOrder names only top_ranks and historical, so only those two sections are added
        // (UserProfileOverlay.userLoadComplete) and only their requests arrive: GetUserRequest, four
        // GetUserScoresRequest (Pinned, Best, Firsts, Recent) and one GetUserMostPlayedBeatmapsRequest.
        // Pinned, Firsts, Recent and most-played answer empty (their counts are 0). Beatmap-set,
        // kudosu-history and recent-activity requests (not reachable with this ProfileOrder) also answer
        // empty; anything else is left unhandled and fails in the dummy, as a test scene's handler would.
        //
        // The Best rows land through LoadComponentsAsync on a thread-pool thread, in wall time, and only while
        // their section is on screen: a masked-away section does not update its children, so its scheduled row
        // load never runs (measured 2026-12-14: at 1920x1080 the header fills the screen and the rows never
        // come). The capture therefore uses a tall window, 1200x2400, where the whole page is visible. Rows that
        // land while PopIn's transforms still run leave sub-0.001 px layout residue that differs between runs,
        // so the Best request is held and answered at 2000 ms of game time, when the page stands still, and
        // the stepped clock is held from that moment until the five rows and the avatar exist (ProfileHold):
        // the rows' own animations and Triangles then start at exactly 2000 ms in every run. Snapshots: 300 ms
        // (waves and header mid-animation, no rows) and 6000 ms (settled). The scores' ended dates are fixed
        // in 2026; the row's DrawableDate humanises against DateTimeOffset.Now (wall clock, not the stepped
        // clock), so its text is NOT stable between captures on different days and the Rust compare cuts
        // those nodes.
        private partial class UiGame
        {
            private osu.Game.Overlays.UserProfileOverlay? profileOverlay;

            /// <summary>The held answer to the Best scores request (see the class comment).</summary>
            private static Action? heldProfileBest;

            private bool profileRowsLoading;

            /// <summary>Called every frame after the start: answers the held Best request at 2000 ms, then holds the stepped
            /// clock (returns true) until the five rows and the avatar exist.</summary>
            private bool ProfileHold(double t)
            {
                if (t + 1e-6 >= 2000 && heldProfileBest != null)
                {
                    var answer = heldProfileBest;
                    heldProfileBest = null;
                    profileRowsLoading = true;
                    answer();
                }

                if (!profileRowsLoading) return false;
                bool pending = CountProfileBestRows() < 5 || ResultsOracle.AwaitingImages(profileOverlay!);
                FreezeHost!.Frozen = pending;
                profileRowsLoading = pending;
                return pending;
            }

            private int CountProfileBestRows()
            {
                if (profileOverlay == null) return 0;
                return profileOverlay.ChildrenOfType<Drawable>().Count(d => d.GetType().Name == "DrawableProfileWeightedScore");
            }

            private static readonly List<string> profileRequestLog = new List<string>();

            private string ProfileTimeoutNote()
            {
                if (profileOverlay == null) return "";
                var types = profileOverlay.ChildrenOfType<Drawable>().GroupBy(d => d.GetType().Name)
                                          .Where(g => g.Key.Contains("Section") || g.Key.Contains("Score") || g.Key.Contains("Loading") || g.Key.Contains("Header"))
                                          .Select(g => $"{g.Key}x{g.Count()}");
                return $", best rows {CountProfileBestRows()}, state {profileOverlay.State.Value}, requests [{string.Join(" ", profileRequestLog)}], types [{string.Join(" ", types)}]";
            }

            internal void SetupProfileTarget()
            {
                var dummy = (DummyAPIAccess)API;
                dummy.HandleRequest = HandleProfileRequest;
                // OsuGameBase adds only a real APIAccess to the hierarchy; the dummy queues requests on its own scheduler
                // (DummyAPIAccess.Queue), which runs only while it is in the scene, as OsuTestScene has it
                if (dummy.Parent == null) Add(dummy);

                profileOverlay = new osu.Game.Overlays.UserProfileOverlay();
                Add(new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[] { (typeof(osu.Game.Overlays.UserProfileOverlay), profileOverlay) },
                    Child = profileOverlay,
                });
                root = profileOverlay;
                ready = () => profileOverlay!.LoadState >= LoadState.Loaded && settled(profileOverlay);
                // Shown at t=0 (onStart); the system user id 0 is rejected by ShowUser, and the dummy's
                // local user (id 1001) is not the shown one, so no follow state interferes.
                onStart = () => profileOverlay!.ShowUser(new APIUser { Id = ProfileUserId, Username = ProfileUserName });
                RootDescription = "UserProfileOverlay shown (ShowUser at t=0) for the fixed fake user 424242 Test Player (ProfileOrder top_ranks, historical), API answered by DummyAPIAccess from fixed data";
            }

            private const int ProfileUserId = 424242;
            private const string ProfileUserName = "Test Player";

            private static bool HandleProfileRequest(APIRequest request)
            {
                profileRequestLog.Add(request.GetType().Name);
                if (request is GetUserRequest)
                {
                    TriggerProfileSuccess(request, FakeProfileUser());
                    return true;
                }

                if (request is GetUserScoresRequest scores)
                {
                    var type = (ScoreType)GetProfilePrivateField(scores, "type")!;
                    var pagination = (PaginationParameters)GetProfilePrivateField(scores, "pagination")!;
                    var answer = FakeProfileScores(type, pagination.Offset, pagination.Limit);
                    if (type == ScoreType.Best) heldProfileBest = () => TriggerProfileSuccess(request, answer);
                    else TriggerProfileSuccess(request, answer);
                    return true;
                }

                if (request is GetUserMostPlayedBeatmapsRequest)
                {
                    TriggerProfileSuccess(request, new List<APIUserMostPlayedBeatmap>());
                    return true;
                }

                if (request is GetUserBeatmapsRequest)
                {
                    TriggerProfileSuccess(request, new List<APIBeatmapSet>());
                    return true;
                }

                if (request is GetUserKudosuHistoryRequest)
                {
                    TriggerProfileSuccess(request, new List<APIKudosuHistory>());
                    return true;
                }

                if (request is GetUserRecentActivitiesRequest)
                {
                    TriggerProfileSuccess(request, new List<APIRecentActivity>());
                    return true;
                }

                return false;
            }

            /// <summary><c>APIRequest&lt;T&gt;.TriggerSuccess(T)</c> is internal: walk to the declaring type and invoke it.</summary>
            private static void TriggerProfileSuccess(object request, object result)
            {
                for (Type? t = request.GetType(); t != null; t = t.BaseType)
                {
                    var method = t.GetMethods(BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly)
                                  .FirstOrDefault(m => m.Name == "TriggerSuccess" && m.GetParameters().Length == 1);
                    if (method != null)
                    {
                        method.Invoke(request, new[] { result });
                        return;
                    }
                }

                throw new InvalidOperationException($"no TriggerSuccess(T) on {request.GetType().FullName}");
            }

            private static object? GetProfilePrivateField(object target, string name)
            {
                for (Type? t = target.GetType(); t != null; t = t.BaseType)
                {
                    var field = t.GetField(name, BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly);
                    if (field != null) return field.GetValue(target);
                }

                throw new InvalidOperationException($"field {name} not found on {target.GetType().FullName}");
            }

            private static APIUser FakeProfileUser()
            {
                return new APIUser
                {
                    Id = ProfileUserId,
                    Username = ProfileUserName,
                    PlayMode = "osu",
                    ProfileOrder = new[] { "top_ranks", "historical" },
                    ProfileHue = 333,
                    JoinDate = new DateTimeOffset(2020, 1, 1, 0, 0, 0, TimeSpan.Zero),
                    PreviousUsernames = Array.Empty<string>(),
                    Achievements = Array.Empty<APIUserAchievement>(),
                    Groups = Array.Empty<APIUserGroup>(),
                    Badges = Array.Empty<Badge>(),
                    TournamentBanners = Array.Empty<TournamentBanner>(),
                    ScoresBestCount = 60,
                    ScoresFirstCount = 0,
                    ScoresPinnedCount = 0,
                    ScoresRecentCount = 0,
                    BeatmapPlayCountsCount = 0,
                    Statistics = new UserStatistics
                    {
                        IsRanked = true,
                        PP = 12346m,
                        Accuracy = 98.7654,
                        PlayCount = 123456,
                        // 88 fixed non-zero ranks, so the header rank graph has a shape in every run
                        RankHistory = new APIRankHistory
                        {
                            Mode = "osu",
                            Data = Enumerable.Range(0, 88).Select(i => 1000 + i * 7).ToArray(),
                        },
                    },
                    MonthlyPlayCounts = new[]
                    {
                        new APIUserHistoryCount { Date = new DateTime(2026, 1, 1), Count = 10 },
                        // February 2026 is missing on purpose: ChartProfileSubsection.fillZeroValues fills it with 0
                        new APIUserHistoryCount { Date = new DateTime(2026, 3, 1), Count = 30 },
                        new APIUserHistoryCount { Date = new DateTime(2026, 4, 1), Count = 5 },
                    },
                    ReplaysWatchedCounts = Array.Empty<APIUserHistoryCount>(),
                };
            }

            private static List<SoloScoreInfo> FakeProfileScores(ScoreType type, int offset, int limit)
            {
                var scores = new List<SoloScoreInfo>();
                if (type != ScoreType.Best) return scores;

                ScoreRank[] ranks = { ScoreRank.X, ScoreRank.X, ScoreRank.S, ScoreRank.S, ScoreRank.A };
                string[][] modSets =
                {
                    new[] { "HD", "DT" },
                    new[] { "HR" },
                    Array.Empty<string>(),
                    new[] { "HD", "DT" },
                    new[] { "HR" },
                };
                var firstEnded = new DateTimeOffset(2026, 1, 5, 12, 0, 0, TimeSpan.Zero);

                for (int i = offset; i < Math.Min(offset + limit, 60); i++)
                {
                    var beatmap = new APIBeatmap
                    {
                        OnlineID = 1000 + i,
                        DifficultyName = "Insane",
                        RulesetID = 0,
                        Status = BeatmapOnlineStatus.Ranked,
                    };
                    var score = new SoloScoreInfo
                    {
                        BeatmapID = 1000 + i,
                        RulesetID = 0,
                        UserID = ProfileUserId,
                        Passed = true,
                        Accuracy = 0.99 - i * 0.001,
                        MaxCombo = 500,
                        TotalScore = 1_000_000,
                        Rank = i < ranks.Length ? ranks[i] : ranks[i % ranks.Length],
                        PP = 1000.0 - i * 10.0,
                        Preserve = true,
                        Ranked = true,
                        Processed = true,
                        EndedAt = firstEnded.AddDays(i * 3),
                        Mods = (i < modSets.Length ? modSets[i] : modSets[i % modSets.Length]).Select(a => new APIMod { Acronym = a }).ToArray(),
                        Beatmap = beatmap,
                    };
                    // the setter ferries the set into the beatmap (SoloScoreInfo.BeatmapSet)
                    score.BeatmapSet = new APIBeatmapSet
                    {
                        OnlineID = 2000 + i,
                        Title = $"Best Song {i}",
                        Artist = "Some Artist",
                        Status = BeatmapOnlineStatus.Ranked,
                    };
                    scores.Add(score);
                }

                return scores;
            }
        }
    }
}
