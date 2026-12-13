using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using System.Threading.Tasks;
using osu.Framework.Bindables;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game.Users.Drawables;
using osu.Game.Beatmaps;
using osu.Game.Database;
using osu.Game.Graphics.Sprites;
using osu.Game.Models;
using osu.Game.Online.API.Requests.Responses;
using osu.Game.Rulesets;
using osu.Game.Rulesets.Scoring;
using osu.Game.Scoring;
using osu.Game.Screens.Play;
using osu.Game.Screens.Ranking;
using osu.Game.Screens.Ranking.Statistics;

namespace LazerOracle
{
    /// <summary>
    /// The `results` target's second score (ORACLE_RESULTS_SECOND=1): a <c>SoloResultsScreen</c> whose leaderboard fetch
    /// returns one more made-up score, so the screen has a contracted panel a script can click to expand it (the real
    /// fetch goes through the online leaderboard, which the oracle host does not have). The screen's own score is the
    /// oracle's made-up play; this one is weaker, older in the list by total score, and carries position 2.
    /// </summary>
    public partial class OracleResultsScreen : SoloResultsScreen
    {
        private readonly ScoreInfo secondScore;

        public OracleResultsScreen(ScoreInfo score, ScoreInfo secondScore)
            : base(score)
        {
            this.secondScore = secondScore;
        }

        protected override Task<ScoreInfo[]> FetchScores() => Task.FromResult(new[] { secondScore });
    }

    /// <summary>Helpers for the `results` target's extra captures (see <c>UiTreeCommand.cs</c>, case "results").</summary>
    public static class ResultsOracle
    {
        // A pre-constructed Content may still be waiting for its 200/300 ms visible-time threshold.
        private static readonly FieldInfo loadTriggered = typeof(DelayedLoadWrapper)
            .GetField("DelayedLoadTriggered", BindingFlags.NonPublic | BindingFlags.Instance)
            ?? throw new MissingFieldException(nameof(DelayedLoadWrapper), "DelayedLoadTriggered");
        // ClickableAvatar then starts a second async load for the actual DrawableAvatar.
        public static bool AwaitingImages(Drawable root)
        {
            bool pending = false;
            UiTreeDump.Visit(root, d =>
            {
                if (d is not DelayedLoadWrapper w || w.Parent is not (UpdateableAvatar or osu.Game.Users.CoverBackground)
                    || !(bool)loadTriggered.GetValue(w)! || !w.IsAlive || !w.IsPresent)
                    return;

                if (!w.DelayedLoadCompleted)
                    pending = true;
                else if (w.Content is ClickableAvatar avatar && avatar.IsAlive && avatar.IsPresent)
                {
                    bool ready = false;
                    UiTreeDump.Visit(avatar, child => ready |= child is DrawableAvatar && child.LoadState == LoadState.Loaded);
                    pending |= !ready;
                }
            });
            return pending;
        }

        // StatisticsPanel.populateStatistics and PerformanceBreakdownChart.setPerformance
        // each hide their own spinner when the asynchronous work is complete. Use their
        // visibility state, which changes before the visual fade-out starts.
        public static bool AwaitingStatistics(Drawable root)
        {
            bool pending = false;
            UiTreeDump.Visit(root, d =>
            {
                if (d is not StatisticsPanel panel || !panel.IsPresent || panel.State.Value != Visibility.Visible)
                    return;

                UiTreeDump.Visit(panel, child =>
                {
                    if (child is osu.Game.Graphics.UserInterface.LoadingSpinner spinner &&
                        spinner.State.Value == Visibility.Visible)
                        pending = true;
                });
            });
            return pending;
        }

        /// <summary>The fixed hash the made-up score carries when ORACLE_RESULTS_LOCAL=1 (its realm twin shares it).</summary>
        public const string LOCAL_HASH = "oracle-replay-hash";

        /// <summary>The second made-up score of ORACLE_RESULTS_SECOND=1: "second", B rank, position 2, weaker than the main play.</summary>
        public static ScoreInfo SecondScore(ScoreInfo main)
        {
            var score = new ScoreInfo(main.BeatmapInfo, main.Ruleset)
            {
                ID = Guid.Parse("22222222-2222-2222-2222-222222222222"),
                Accuracy = 0.9423,
                TotalScore = 987654,
                MaxCombo = 280,
                Rank = ScoreRank.B,
                Position = 2,
                Date = UiTreeCommand.FIXED_DATE,
                User = new APIUser { Username = "second", Id = UiTreeCommand.ResultsPanels ? 0 : 3 },
                Statistics = new Dictionary<HitResult, int> { [HitResult.Great] = 250, [HitResult.Ok] = 30, [HitResult.Meh] = 10, [HitResult.Miss] = 5, [HitResult.LargeTickHit] = 40, [HitResult.SliderTailHit] = 15 },
                MaximumStatistics = new Dictionary<HitResult, int> { [HitResult.Great] = 295, [HitResult.LargeTickHit] = 45, [HitResult.SliderTailHit] = 18 },
                Mods = new[] { (osu.Game.Rulesets.Mods.Mod)new osu.Game.Rulesets.Osu.OsuRuleset().CreateModFromAcronym("HD")! },
            };
            return score;
        }

        /// <summary>ORACLE_RESULTS_LOCAL=1: the realm twin of the made-up score (same <c>Hash</c>), so <c>ScoreDownloadTracker</c> reports locally available.</summary>
        public static void AddLocalScore(RealmAccess realm, Guid beatmapId, string hash)
        {
            realm.Write(r =>
            {
                var beatmap = r.Find<BeatmapInfo>(beatmapId) ?? throw new InvalidOperationException("results local score: the imported beatmap is not in the realm");
                var ruleset = r.All<RulesetInfo>().First(x => x.ShortName == "osu");
                var score = new ScoreInfo(beatmap, ruleset, new RealmUser { Username = "oracle", OnlineID = 2 })
                {
                    Hash = hash,
                    Rank = ScoreRank.A,
                    TotalScore = 1234567,
                    MaxCombo = 321,
                    Accuracy = 0.9654,
                    Date = UiTreeCommand.FIXED_DATE,
                    Statistics = new Dictionary<HitResult, int> { [HitResult.Great] = 300, [HitResult.Ok] = 12, [HitResult.Meh] = 3, [HitResult.Miss] = 2, [HitResult.LargeTickHit] = 50, [HitResult.SliderTailHit] = 15 },
                    MaximumStatistics = new Dictionary<HitResult, int> { [HitResult.Great] = 317, [HitResult.LargeTickHit] = 50, [HitResult.SliderTailHit] = 20 },
                };
                score.BeatmapHash = beatmap.Hash;
                r.Add(score);
            });
        }

        private static readonly CultureInfo CI = CultureInfo.InvariantCulture;

        /// <summary>Membership of the imported difficulty after the real CollectionButton's menu actions.</summary>
        public static string CollectionsExtra(RealmAccess realm, string md5)
        {
            var entries = realm.Realm.All<osu.Game.Collections.BeatmapCollection>().OrderBy(c => c.Name)
                               .AsEnumerable().Select(c => new { id = c.ID, name = c.Name, member = c.BeatmapMD5Hashes.Contains(md5) });
            return JsonSerializer.Serialize(new { md5, entries });
        }

        /// <summary>
        /// The performance chart's numbers at this snapshot (ORACLE_RESULTS_IMPORT=1): its texts in tree order (row name and
        /// percent alternating, then "Achieved PP", its value, "Maximum", its value) and every <c>Bar.Length</c>. Null until
        /// the chart exists, empty lists while its calculation has not landed.
        /// </summary>
        public static string PpChartExtra(Drawable screen)
        {
            Drawable? chart = null;
            UiTreeDump.Visit(screen, d =>
            {
                if (chart == null && d.GetType().Name == "PerformanceBreakdownChart")
                    chart = d;
            });

            if (chart == null)
                return "null";

            var texts = new List<string>();
            var bars = new List<double>();
            UiTreeDump.Visit(chart, d =>
            {
                if (d is OsuSpriteText t)
                    texts.Add(t.Text.ToString());
                else if (UiTreeDump.TypeName(d.GetType()) == "Bar")
                    bars.Add((double)(float)d.GetType().GetProperty("Length")!.GetValue(d)!);
            });

            string F(double v) => v.ToString("R", CI);
            return "{\"texts\": [" + string.Join(", ", texts.Select(t => JsonSerializer.Serialize(t))) + "], \"bars\": [" + string.Join(", ", bars.Select(F)) + "]}";
        }

        /// <summary>
        /// The player loader's track adjustments at this snapshot: the volume bindable's value and both audio filters'
        /// cutoffs (null when the filter is gone, as lazer removes them on suspend/exit). Read by reflection from
        /// <c>PlayerLoader</c>'s private fields; nothing is changed.
        /// </summary>
        public static string LoaderTrackExtra(object loader)
        {
            const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
            var type = typeof(PlayerLoader);

            double volume = ((BindableDouble)type.GetField("volumeAdjustment", any)!.GetValue(loader)!).Value;
            string Filter(string name)
            {
                var filter = type.GetField(name, any)!.GetValue(loader);
                if (filter == null)
                    return "null";
                int cutoff = (int)filter.GetType().GetProperty("Cutoff")!.GetValue(filter)!;
                bool attached = (bool)filter.GetType().GetProperty("IsAttached")!.GetValue(filter)!;
                return "{\"cutoff\": " + cutoff.ToString(CI) + ", \"attached\": " + (attached ? "true" : "false") + "}";
            }

            return "{\"volume\": " + volume.ToString("R", CI)
                   + ", \"low_pass\": " + Filter("lowPassFilter")
                   + ", \"high_pass\": " + Filter("highPassFilter") + "}";
        }
    }

    public static partial class UiTreeCommand
    {
        private partial class UiGame
        {
            /// <summary>The scratch realm of this run (as <c>addLocalScores</c> reaches it).</summary>
            private RealmAccess scratchRealm() => (RealmAccess)typeof(osu.Game.OsuGameBase).GetField("realm", BindingFlags.NonPublic | BindingFlags.Instance)!.GetValue(this)!;
        }
    }
}
