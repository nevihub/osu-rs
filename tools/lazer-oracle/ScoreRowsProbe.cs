using System;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game.Screens.Select;

namespace LazerOracle
{
    /// Real local scores from the song select's scratch Realm. A forced refetch
    /// keeps the previous rows alive during the transition to the next group.
    internal sealed class ScoreRowsProbe
    {
        public readonly BeatmapLeaderboardWedge Wedge;
        private readonly Container scores;
        private readonly Container personalBest;
        private BeatmapLeaderboardScore[]? before;
        private long waitStart;
        private bool finished;

        public ScoreRowsProbe(Drawable root)
        {
            BeatmapLeaderboardWedge? found = null;
            UiTreeDump.Visit(root, d =>
            {
                if (d is BeatmapLeaderboardWedge w)
                    found = w;
            });
            Wedge = found ?? throw new InvalidOperationException("No BeatmapLeaderboardWedge on the song select.");
            scores = readContainer("scoresContainer");
            personalBest = readContainer("personalBestDisplay");
        }

        private Container readContainer(string name) => (Container)(typeof(BeatmapLeaderboardWedge)
            .GetField(name, BindingFlags.Instance | BindingFlags.NonPublic)?.GetValue(Wedge)
            ?? throw new MissingFieldException(nameof(BeatmapLeaderboardWedge), name));

        private BeatmapLeaderboardScore[] rows() => scores.OfType<BeatmapLeaderboardScore>().ToArray();

        public void Update(double time)
        {
            if (time < 1500 || before != null)
                return;

            before = rows();
            if (before.Length != 3 || before.Any(row => row.Alpha < 1))
                throw new InvalidOperationException("Expected three settled local scores before the refresh.");
            waitStart = Environment.TickCount64;
            Wedge.RefetchScores();
        }

        public bool Waiting()
        {
            if (before == null || finished)
                return false;
            if (Environment.TickCount64 - waitStart > 10000)
                throw new TimeoutException("Local scores never finished refreshing.");
            finished = rows().Count(row => !before.Contains(row)) == 3;
            return !finished;
        }

        public string Snapshot() => JsonOut.Str("leaderboard") + ": " + JsonSerializer.Serialize(new
        {
            personal_best = new { alpha = personalBest.Alpha, height = personalBest.DrawHeight },
            rows = rows().Select(row => new
            {
                rank = row.Rank,
                score = row.Score.TotalScore,
                user = row.Score.User.Username,
                alpha = row.Alpha,
                x = row.X,
                y = row.Y,
                alive = row.IsAlive,
                present = row.IsPresent,
            }),
        });
    }
}
