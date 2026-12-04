using System;
using System.Collections.Generic;
using System.Linq;

namespace LazerOracle
{
    /// <summary>Small seeded generator (SplitMix64): the same seed gives the same numbers on every machine and .NET version.</summary>
    public sealed class Rng
    {
        private ulong state;

        public Rng(ulong seed) => state = seed;

        public ulong NextU64()
        {
            ulong z = state += 0x9E3779B97F4A7C15UL;
            z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9UL;
            z = (z ^ (z >> 27)) * 0x94D049BB133111EBUL;
            return z ^ (z >> 31);
        }

        /// <summary>Uniform in [0, 1).</summary>
        public double Next() => (NextU64() >> 11) * (1.0 / (1UL << 53));

        public double Range(double lo, double hi) => lo + (hi - lo) * Next();

        public bool Chance(double p) => Next() < p;

        public int Index(int count) => (int)(Next() * count);

        /// <summary>Picks an index by weight.</summary>
        public int Pick(params double[] weights)
        {
            double total = weights.Sum();
            double x = Next() * total;

            for (int i = 0; i < weights.Length; i++)
            {
                if (x < weights[i]) return i;
                x -= weights[i];
            }

            return weights.Length - 1;
        }
    }

    /// <summary>One cursor sample.</summary>
    public sealed class PathPoint
    {
        public double T;
        public float X, Y;
    }

    /// <summary>A button held down from <see cref="Start"/> until <see cref="End"/> (exclusive).</summary>
    public sealed class Hold
    {
        public int Button; // 0 = left, 1 = right
        public double Start, End;
        public bool Removed;
    }

    public sealed class RawFrame
    {
        public double Time;
        public float X, Y;
        public bool Left, Right;
    }

    /// <summary>
    /// A replay split in two layers that can be edited on their own: the cursor path and the button holds.
    /// <see cref="Synthesize"/> turns the layers back into frames. With no edit the frames come back as they went in.
    /// Frames stay a faithful replay: in time order, positions are the path (lazer interpolates linearly between frames, so a
    /// frame inserted on a straight piece changes nothing), a click lands on a frame at exactly its press time.
    /// </summary>
    public sealed class ReplayModel
    {
        public readonly List<PathPoint> Path = new List<PathPoint>();
        public readonly List<Hold> Holds = new List<Hold>();

        public static ReplayModel FromFrames(IReadOnlyList<RawFrame> frames)
        {
            var m = new ReplayModel();
            Hold?[] open = new Hold?[2];

            foreach (RawFrame f in frames)
            {
                m.Path.Add(new PathPoint { T = f.Time, X = f.X, Y = f.Y });

                bool[] down = { f.Left, f.Right };

                for (int b = 0; b < 2; b++)
                {
                    if (down[b] && open[b] == null)
                    {
                        open[b] = new Hold { Button = b, Start = f.Time, End = double.PositiveInfinity };
                        m.Holds.Add(open[b]!);
                    }
                    else if (!down[b] && open[b] != null)
                    {
                        open[b]!.End = f.Time;
                        open[b] = null;
                    }
                }
            }

            m.Holds.RemoveAll(h => h.End <= h.Start && !double.IsPositiveInfinity(h.End));
            return m;
        }

        // ---- path -----------------------------------------------------------------------------------------------

        private int lowerBound(double t)
        {
            int lo = 0, hi = Path.Count;

            while (lo < hi)
            {
                int mid = (lo + hi) / 2;
                if (Path[mid].T < t) lo = mid + 1; else hi = mid;
            }

            return lo;
        }

        /// <summary>Cursor position at <paramref name="t"/>, interpolated the way lazer does between two frames.</summary>
        public (float x, float y) PosAt(double t)
        {
            int i = lowerBound(t); // first point with T >= t

            if (i < Path.Count && Path[i].T == t)
            {
                // Several frames at one time: the last one wins, as in lazer (the later frame overrides).
                int j = i;
                while (j + 1 < Path.Count && Path[j + 1].T == t) j++;
                return (Path[j].X, Path[j].Y);
            }

            if (i == 0) return (Path[0].X, Path[0].Y);
            if (i == Path.Count) return (Path[^1].X, Path[^1].Y);

            PathPoint a = Path[i - 1], b = Path[i];
            double k = (t - a.T) / (b.T - a.T);
            return ((float)(a.X + (b.X - a.X) * k), (float)(a.Y + (b.Y - a.Y) * k));
        }

        /// <summary>Removes path points with t0 &lt; T &lt; t1.</summary>
        public void RemovePathBetween(double t0, double t1)
        {
            if (t1 <= t0) return;
            int a = lowerBound(t0);
            while (a < Path.Count && Path[a].T <= t0) a++;
            int b = a;
            while (b < Path.Count && Path[b].T < t1) b++;
            if (b > a) Path.RemoveRange(a, b - a);
        }

        /// <summary>Puts the cursor at (x, y) at time t, replacing any point at exactly t.</summary>
        public void SetPoint(double t, float x, float y)
        {
            int i = lowerBound(t);
            int j = i;
            while (j < Path.Count && Path[j].T == t) j++;
            if (j > i) Path.RemoveRange(i, j - i);
            Path.Insert(i, new PathPoint { T = t, X = x, Y = y });
        }

        /// <summary>The path points with t0 &lt;= T &lt;= t1 (a copy of the list, same point objects).</summary>
        public List<PathPoint> PointsIn(double t0, double t1)
        {
            var r = new List<PathPoint>();
            for (int i = lowerBound(t0); i < Path.Count && Path[i].T <= t1; i++) r.Add(Path[i]);
            return r;
        }

        // ---- holds ----------------------------------------------------------------------------------------------

        public IEnumerable<Hold> Live => Holds.Where(h => !h.Removed);

        public Hold AddHold(int button, double start, double end)
        {
            var h = new Hold { Button = button, Start = start, End = end };
            Holds.Add(h);
            return h;
        }

        /// <summary>True when no hold of <paramref name="button"/> (other than <paramref name="except"/>) touches [from, to].</summary>
        public bool ButtonFree(int button, double from, double to, Hold? except = null)
            => !Live.Any(h => h.Button == button && h != except && h.Start <= to && h.End >= from);

        /// <summary>
        /// Keeps each button's holds apart after edits: a press needs a release in front of it, or lazer would see no press.
        /// Holds that would have to vanish are removed; the count is returned.
        /// </summary>
        public int Normalize()
        {
            int dropped = 0;

            for (int b = 0; b < 2; b++)
            {
                var list = Live.Where(h => h.Button == b).OrderBy(h => h.Start).ThenBy(h => h.End).ToList();

                for (int i = 1; i < list.Count; i++)
                {
                    Hold prev = list[i - 1], cur = list[i];

                    if (cur.Start > prev.End + 1)
                        continue;

                    prev.End = cur.Start - 2;

                    if (prev.End <= prev.Start)
                    {
                        prev.Removed = true;
                        dropped++;
                        // the earlier survivor might now touch cur as well
                        list.RemoveAt(i - 1);
                        i = Math.Max(0, i - 2);
                    }
                }
            }

            return dropped;
        }

        // ---- output ---------------------------------------------------------------------------------------------

        public List<RawFrame> Synthesize()
        {
            var live = Live.Where(h => h.End > h.Start).ToList();
            var times = new SortedSet<double>();

            // keep every path time; with equal times the last point wins (see PosAt)
            foreach (PathPoint p in Path) times.Add(p.T);

            foreach (Hold h in live)
            {
                times.Add(h.Start);
                if (!double.IsPositiveInfinity(h.End)) times.Add(h.End);
            }

            var frames = new List<RawFrame>(times.Count);

            // sweep: edges (time, button, +1 start / -1 end), ends sort before starts at the same time
            var edges = new List<(double t, int b, int d)>();

            foreach (Hold h in live)
            {
                edges.Add((h.Start, h.Button, 1));
                if (!double.IsPositiveInfinity(h.End)) edges.Add((h.End, h.Button, -1));
            }

            edges.Sort((p, q) => p.t != q.t ? p.t.CompareTo(q.t) : p.d.CompareTo(q.d));
            int[] count = new int[2];
            int e = 0;

            foreach (double t in times)
            {
                while (e < edges.Count && edges[e].t <= t)
                {
                    count[edges[e].b] += edges[e].d;
                    e++;
                }

                var (x, y) = PosAt(t);
                frames.Add(new RawFrame { Time = t, X = x, Y = y, Left = count[0] > 0, Right = count[1] > 0 });
            }

            return frames;
        }
    }
}
