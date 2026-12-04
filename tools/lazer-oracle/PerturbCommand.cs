using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Rulesets.Osu.Objects;
using osu.Game.Rulesets.Osu.Replays;
using osu.Game.Rulesets.Scoring;

namespace LazerOracle
{
    /// <summary>The profile cannot do anything on this map. Exit code 3, no file written.</summary>
    public sealed class NothingToDoException : Exception
    {
        public NothingToDoException(string message) : base(message) { }
    }

    /// <summary>
    /// <c>perturb</c>: takes an autoplay file and writes the same play with seeded mistakes.
    /// It only edits input (cursor path and button holds). It never predicts a result: the verdicts come from <c>judge</c>.
    ///
    /// How an edit reaches lazer (osu.Game/Rulesets/Replays/FramedReplayInputHandler.SetFrameFromTime):
    /// the replay clock always stops exactly on a frame time, so a button that goes down in the frame at time t is pressed at t,
    /// and the cursor is at that frame's position. A click moved by 20 ms is a press frame 20 ms away, with the cursor on the target.
    /// Between frames lazer interpolates the cursor linearly.
    /// </summary>
    public static class PerturbCommand
    {
        public static readonly string[] PROFILES = { "timing", "aim", "sliders", "spinners", "notelock", "mixed" };

        private sealed class Obj
        {
            public int Index;
            public OsuHitObject H = null!;
            public string Kind = "";
            public double T, End;
            public float X, Y;
            public double Radius;
            public double Great, Ok, Meh, Miss;
            public Hold? Press;
            public bool HasPress => Press != null && !Press.Removed;
        }

        public static void Run(string autoplayPath, string? mapArgument, string? modsArgument, string profile, ulong seed, string outPath)
        {
            bool identity = profile == "identity"; // internal check: no edit, frames must come back unchanged

            if (!identity && !PROFILES.Contains(profile))
                throw new ArgumentException($"Unknown profile {profile}. Profiles: {string.Join(", ", PROFILES)}.");

            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(autoplayPath));
            string fileMd5 = doc.RootElement.GetProperty("map_md5").GetString()!;
            string mods = modsArgument ?? string.Join("+", doc.RootElement.GetProperty("mods").EnumerateArray().Select(m => m.GetString()));

            string mapPath = mapArgument ?? findMapByMd5(autoplayPath, fileMd5);
            LoadedMap map = LoadedMap.Load(mapPath, mods);

            if (map.Md5 != fileMd5)
                throw new InvalidDataException($"{autoplayPath} was made for map {fileMd5}, but {mapPath} has md5 {map.Md5}.");

            OsuBeatmap beatmap = map.GetPlayable();

            var raw = new List<RawFrame>();

            foreach (JsonElement f in doc.RootElement.GetProperty("frames").EnumerateArray())
            {
                raw.Add(new RawFrame
                {
                    Time = f.GetProperty("time").GetDouble(),
                    X = f.GetProperty("x").GetSingle(),
                    Y = f.GetProperty("y").GetSingle(),
                    Left = f.GetProperty("left").GetBoolean(),
                    Right = f.GetProperty("right").GetBoolean(),
                });
            }

            if (raw.Count == 0)
                throw new InvalidDataException("the autoplay file has no frames");

            var model = ReplayModel.FromFrames(raw);
            var objs = buildObjects(beatmap, model);
            var rng = new Rng(seed * 0x9E3779B97F4A7C15UL ^ fnv(profile));
            var edits = new SortedDictionary<string, int>(StringComparer.Ordinal);

            void count(string what) => edits[what] = edits.GetValueOrDefault(what) + 1;

            var p = new Perturber(model, objs, rng, count);

            switch (profile)
            {
                case "timing": p.Timing(1.0); break;
                case "aim": p.Aim(1.0); break;
                case "sliders": p.Sliders(1.0); break;
                case "spinners": p.Spinners(1.0); break;
                case "notelock": p.NoteLock(1.0); break;
                case "mixed":
                    // all of it at a lower rate; timing first (it moves clicks), spinner and slider bodies last
                    p.Timing(0.35);
                    p.NoteLock(0.25);
                    p.Aim(0.25);
                    p.Sliders(0.4);
                    p.Spinners(0.5);
                    break;
            }

            int dropped = model.Normalize();
            if (dropped > 0) edits["press lost to overlap"] = dropped;

            int total = edits.Where(kv => kv.Key != "press lost to overlap").Sum(kv => kv.Value);

            if (!identity && total == 0)
            {
                if (File.Exists(outPath)) File.Delete(outPath);
                throw new NothingToDoException($"profile {profile} found nothing to change on {Path.GetFileName(mapPath)} ({objs.Count(o => o.Kind == "circle")} circles, {objs.Count(o => o.Kind == "slider")} sliders, {objs.Count(o => o.Kind == "spinner")} spinners); no file written");
            }

            List<RawFrame> frames = model.Synthesize();

            for (int i = 1; i < frames.Count; i++)
            {
                if (!(frames[i].Time > frames[i - 1].Time))
                    throw new InvalidOperationException($"perturb: frames out of order at {frames[i].Time}");
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("map_md5", JsonOut.Str(map.Md5)),
                ("mods", JsonOut.StrArray(map.ModCodes)),
                ("profile", JsonOut.Str(profile)),
            };

            var lines = new List<string>(frames.Count);

            foreach (RawFrame f in frames)
            {
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.Double("time", f.Time);
                    w.Float("x", f.X);
                    w.Float("y", f.Y);
                    w.WriteBoolean("left", f.Left);
                    w.WriteBoolean("right", f.Right);
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, header, "frames", lines);
            Console.WriteLine($"perturb: profile {profile}, seed {seed}, {frames.Count} frames -> {outPath}");
            Console.WriteLine("  edits: " + (edits.Count == 0 ? "none" : string.Join(", ", edits.Select(kv => $"{kv.Key} {kv.Value}"))));
        }

        private static ulong fnv(string s)
        {
            ulong h = 0xCBF29CE484222325UL;
            foreach (char c in s) { h ^= c; h *= 0x100000001B3UL; }
            return h;
        }

        /// <summary>The map is looked up by md5 in the repo's reference/maps when --map is not given.</summary>
        private static string findMapByMd5(string autoplayPath, string md5)
        {
            var starts = new[] { Path.GetDirectoryName(Path.GetFullPath(autoplayPath))!, Environment.CurrentDirectory };

            foreach (string start in starts)
            {
                for (string? dir = start; dir != null; dir = Path.GetDirectoryName(dir))
                {
                    string maps = Path.Combine(dir, "reference", "maps");
                    if (!Directory.Exists(maps)) continue;

                    foreach (string f in Directory.GetFiles(maps, "*.osu"))
                    {
                        using var s = File.OpenRead(f);
                        string h = Convert.ToHexString(System.Security.Cryptography.MD5.HashData(s)).ToLowerInvariant();
                        if (h == md5) return f;
                    }
                }
            }

            throw new FileNotFoundException($"no map with md5 {md5} in reference/maps; pass --map <map.osu>");
        }

        private static List<Obj> buildObjects(OsuBeatmap beatmap, ReplayModel model)
        {
            var list = new List<Obj>();
            var used = new HashSet<Hold>();

            for (int i = 0; i < beatmap.HitObjects.Count; i++)
            {
                OsuHitObject h = beatmap.HitObjects[i];
                var o = new Obj { Index = i, H = h, T = h.StartTime, End = h.GetEndTime(), X = h.StackedPosition.X, Y = h.StackedPosition.Y, Radius = h.Radius };

                switch (h)
                {
                    case Slider s:
                        o.Kind = "slider";
                        setWindows(o, s.HeadCircle.HitWindows);
                        break;

                    case Spinner:
                        o.Kind = "spinner";
                        break;

                    default:
                        o.Kind = "circle";
                        setWindows(o, h.HitWindows);
                        break;
                }

                // The click of an object is the hold that goes down at exactly its start time.
                o.Press = model.Live.FirstOrDefault(x => !used.Contains(x) && Math.Abs(x.Start - o.T) < 0.5);
                if (o.Press != null) used.Add(o.Press);
                list.Add(o);
            }

            return list;
        }

        private static void setWindows(Obj o, HitWindows w)
        {
            o.Great = w.WindowFor(HitResult.Great);
            o.Ok = w.WindowFor(HitResult.Ok);
            o.Meh = w.WindowFor(HitResult.Meh);
            o.Miss = w.WindowFor(HitResult.Miss);
        }

        private sealed class Perturber
        {
            private readonly ReplayModel m;
            private readonly List<Obj> objs;
            private readonly Rng rng;
            private readonly Action<string> count;

            public Perturber(ReplayModel m, List<Obj> objs, Rng rng, Action<string> count)
            {
                this.m = m;
                this.objs = objs;
                this.rng = rng;
                this.count = count;
            }

            // ---- timing ----------------------------------------------------------------------------------------

            /// <summary>
            /// Moves a click to <paramref name="newStart"/>: the press frame, the cursor on the target at that moment, and the release.
            /// </summary>
            private void shiftPress(Obj o, double newStart)
            {
                Hold h = o.Press!;
                double old = h.Start;
                if (newStart == old) return;

                var (tx, ty) = m.PosAt(old);

                if (newStart > old) m.RemovePathBetween(old, newStart);
                else m.RemovePathBetween(newStart, old);

                m.SetPoint(newStart, tx, ty);

                // a switch from the other button: keep that button down until the new press (no gap in slider tracking)
                if (newStart > old)
                {
                    foreach (Hold other in m.Live)
                        if (other != h && other.Button != h.Button && Math.Abs(other.End - old) <= 1)
                            other.End = newStart;
                }

                if (h.End - old <= 100) h.End = newStart + (h.End - old);
                else if (h.End < newStart + 10) h.End = newStart + 10;

                h.Start = newStart;
            }

            public void Timing(double rate)
            {
                double prev = double.NegativeInfinity;

                foreach (Obj o in objs)
                {
                    if (o.Kind == "spinner" || !o.HasPress) continue;

                    if (!rng.Chance(rate))
                    {
                        prev = Math.Max(prev, o.Press!.Start);
                        continue;
                    }

                    // Even mix over the four outcomes of the click time alone; early and late each half.
                    int cat = rng.Pick(25, 25, 25, 25);
                    double mag = cat switch
                    {
                        0 => rng.Range(0, 0.92 * o.Great),
                        1 => rng.Range(1.08 * o.Great, 0.92 * o.Ok),
                        2 => rng.Range(1.08 * o.Ok, 0.92 * o.Meh),
                        _ => rng.Range(1.08 * o.Meh, Math.Min(0.95 * o.Miss, 1.8 * o.Meh)),
                    };
                    double sign = rng.Chance(0.5) ? -1 : 1;
                    double nt = Math.Round(o.T + sign * mag);

                    if (nt < prev + 6) nt = prev + 6; // clicks stay in order; notelock has its own profile
                    if (o.Kind == "slider") nt = Math.Min(nt, o.End - 2);

                    shiftPress(o, nt);
                    prev = o.Press!.Start;
                    count(cat switch { 0 => "timing great-range", 1 => "timing ok-range", 2 => "timing meh-range", _ => "timing miss-range" });
                }
            }

            // ---- aim -------------------------------------------------------------------------------------------

            public void Aim(double rate)
            {
                foreach (Obj o in objs)
                {
                    if (o.Kind == "spinner" || !o.HasPress) continue;
                    if (!rng.Chance(rate * 0.6)) continue;

                    bool inside = rng.Chance(0.5);
                    double d = (inside ? rng.Range(0.30, 0.96) : rng.Range(1.04, 1.6)) * o.Radius;
                    double a = rng.Range(0, 2 * Math.PI);

                    double t = o.Press!.Start;
                    var (x, y) = m.PosAt(t);
                    m.SetPoint(t, (float)(x + d * Math.Cos(a)), (float)(y + d * Math.Sin(a)));
                    count(inside ? "aim inside radius" : "aim outside radius");
                }
            }

            // ---- sliders ---------------------------------------------------------------------------------------

            /// <summary>The slider's own hold is the only button activity during its body.</summary>
            private bool cleanSlider(Obj o)
            {
                Hold h = o.Press!;
                if (h.End < o.End) return false;

                return !m.Live.Any(x => x != h && x.Start < o.End + 60 && x.End > h.Start);
            }

            private void drift(Obj o, double a, double b, double dist, double angle)
            {
                double ramp = Math.Min(100, (b - a) / 3);
                double t0 = a - ramp, t1 = b + ramp;

                foreach (PathPoint pt in m.PointsIn(t0, t1))
                {
                    double w;
                    if (pt.T < a) w = smooth((pt.T - t0) / ramp);
                    else if (pt.T <= b) w = 1;
                    else w = smooth((t1 - pt.T) / ramp);

                    pt.X += (float)(w * dist * Math.Cos(angle));
                    pt.Y += (float)(w * dist * Math.Sin(angle));
                }
            }

            private static double smooth(double x) { x = Math.Clamp(x, 0, 1); return x * x * (3 - 2 * x); }

            private void gap(Hold h, double a, double b)
            {
                double end = h.End;
                h.End = a;
                if (b < end - 1) m.AddHold(h.Button, b, end);
            }

            public void Sliders(double rate)
            {
                foreach (Obj o in objs)
                {
                    if (o.Kind != "slider" || !o.HasPress || !cleanSlider(o)) continue;

                    Hold h = o.Press!;
                    double s = h.Start, e = o.End, dur = e - s;
                    if (dur < 120 || !rng.Chance(rate)) continue;

                    var slider = (Slider)o.H;
                    var repeats = slider.NestedHitObjects.OfType<SliderRepeat>().Select(r => r.StartTime).ToList();

                    int kind = rng.Pick(20, 15, 20, 20, 12, repeats.Count > 0 ? 13 : 0);
                    double follow = o.Radius;

                    switch (kind)
                    {
                        case 0:
                            break;

                        case 1: // let go early, for good
                            h.End = s + dur * rng.Range(0.15, 0.85);
                            count("slider released early");
                            break;

                        case 2: // let go, take hold again
                        {
                            double a = s + dur * rng.Range(0.15, 0.6);
                            double b = a + rng.Range(70, 260);

                            if (b >= e - 30) { h.End = a; count("slider released early"); }
                            else { gap(h, a, b); count("slider release gap"); }
                            break;
                        }

                        case 3: // cursor drifts out of the follow circle for part of the body
                        {
                            double len = dur * rng.Range(0.25, 0.7);
                            double a = s + dur * 0.1 + rng.Range(0, Math.Max(1, dur * 0.9 - len - dur * 0.1));
                            drift(o, a, a + len, follow * rng.Range(3.0, 4.2), rng.Range(0, 2 * Math.PI));
                            count("slider drift out of follow circle");
                            break;
                        }

                        case 4: // miss the tail
                        {
                            double lead = rng.Range(60, 200);

                            if (rng.Chance(0.5)) { h.End = Math.Max(s + dur * 0.3, e - lead); count("slider tail: released"); }
                            else { drift(o, e - lead, e + 30, follow * rng.Range(3.0, 4.2), rng.Range(0, 2 * Math.PI)); count("slider tail: drifted"); }
                            break;
                        }

                        default: // miss a repeat
                        {
                            double r = repeats[rng.Index(repeats.Count)];
                            double a = Math.Max(s + 10, r - rng.Range(40, 90));
                            double b = Math.Min(e - 10, r + rng.Range(40, 90));

                            if (rng.Chance(0.5)) { gap(h, a, b); count("slider repeat: release gap"); }
                            else { drift(o, a, b, follow * rng.Range(3.0, 4.2), rng.Range(0, 2 * Math.PI)); count("slider repeat: drifted"); }
                            break;
                        }
                    }
                }
            }

            // ---- spinners --------------------------------------------------------------------------------------

            public void Spinners(double rate)
            {
                const double cx = 256, cy = 192;

                foreach (Obj o in objs)
                {
                    if (o.Kind != "spinner" || !o.HasPress) continue;
                    if (!rng.Chance(rate)) continue;

                    int required = ((Spinner)o.H).SpinsRequired;
                    double t0 = o.Press!.Start;
                    var pts = m.PointsIn(t0, o.End + 1).Where(pt => pt.T > t0).ToList();
                    if (pts.Count < 3 || required <= 0) continue;

                    var (sx, sy) = m.PosAt(t0);
                    double th0 = Math.Atan2(sy - cy, sx - cx);

                    // unwrapped angle of every path point
                    var th = new double[pts.Count];
                    double last = th0;

                    for (int i = 0; i < pts.Count; i++)
                    {
                        double a = Math.Atan2(pts[i].Y - cy, pts[i].X - cx);
                        double d = a - last;
                        while (d > Math.PI) d -= 2 * Math.PI;
                        while (d < -Math.PI) d += 2 * Math.PI;
                        th[i] = last + d;
                        last = th[i];
                    }

                    double autoSpins = Math.Abs(th[^1] - th0) / (2 * Math.PI);

                    // progress to aim for, as a fraction of the spins the spinner asks for
                    int cls = rng.Pick(15, 25, 12, 14, 18, 16);
                    double p = cls switch
                    {
                        0 => 0,
                        1 => rng.Range(0.10, 0.60),
                        2 => rng.Range(0.62, 0.74),
                        3 => rng.Range(0.77, 0.88),
                        4 => rng.Range(0.91, 0.99),
                        _ => rng.Range(1.02, 1.3),
                    };

                    double target = p * required;
                    bool slow = rng.Chance(0.5);

                    if (target >= autoSpins * 0.98 && p > 0) continue; // the auto spin cannot be made faster; left as it is

                    double rho(int i) => Math.Sqrt((pts[i].X - cx) * (pts[i].X - cx) + (pts[i].Y - cy) * (pts[i].Y - cy));
                    var angleOf = new double[pts.Count];

                    if (p == 0)
                    {
                        for (int i = 0; i < pts.Count; i++) angleOf[i] = th0;
                        count("spinner not spun");
                    }
                    else if (slow)
                    {
                        double r = target / autoSpins;
                        for (int i = 0; i < pts.Count; i++) angleOf[i] = th0 + r * (th[i] - th0);
                        count("spinner slow");
                    }
                    else
                    {
                        double dir = Math.Sign(th[^1] - th0);
                        double stopAngle = th0 + dir * target * 2 * Math.PI;
                        for (int i = 0; i < pts.Count; i++)
                            angleOf[i] = dir * (th[i] - stopAngle) >= 0 ? stopAngle : th[i];
                        count("spinner stopped part way");
                    }

                    for (int i = 0; i < pts.Count; i++)
                    {
                        double rr = rho(i);
                        pts[i].X = (float)(cx + rr * Math.Cos(angleOf[i]));
                        pts[i].Y = (float)(cy + rr * Math.Sin(angleOf[i]));
                    }
                }
            }

            // ---- note lock -------------------------------------------------------------------------------------

            private int freeButton(double from, double to, int prefer)
            {
                if (m.ButtonFree(prefer, from, to)) return prefer;
                if (m.ButtonFree(1 - prefer, from, to)) return 1 - prefer;
                return -1;
            }

            public void NoteLock(double rate)
            {
                for (int n = 0; n + 1 < objs.Count; n++)
                {
                    Obj a = objs[n], b = objs[n + 1];
                    if (a.Kind != "circle" || b.Kind != "circle" || !a.HasPress || !b.HasPress) continue;
                    if (n > 0 && objs[n - 1].HasPress && objs[n - 1].Press!.Start > a.Press!.Start - 45) continue;

                    double ta = a.Press!.Start, tb = b.Press!.Start, s = tb - ta;
                    if (s < 20 || s > 280 || !rng.Chance(rate * 0.3)) continue;

                    double dist = Math.Sqrt((a.X - b.X) * (a.X - b.X) + (a.Y - b.Y) * (a.Y - b.Y));
                    int type = rng.Pick(3, 2, 2, dist < 2 * a.Radius ? 4 : 1);
                    bool done = false;

                    switch (type)
                    {
                        case 0: // click n+1 early, while n still waits; then n; then n+1 properly
                        case 1: // same, but n+1 is never clicked again
                        {
                            double tx = ta - rng.Range(4, 30);
                            int btn = freeButton(tx - 3, tx + 28, 1 - a.Press.Button);
                            if (btn < 0 || tx <= (n > 0 && objs[n - 1].HasPress ? objs[n - 1].Press!.Start + 20 : double.NegativeInfinity)) break;

                            var (bx, by) = m.PosAt(tb);
                            m.RemovePathBetween(tx, ta);
                            m.SetPoint(tx, bx, by);
                            m.AddHold(btn, tx, tx + 25);

                            if (type == 1) { b.Press!.Removed = true; count("notelock: n+1 clicked first, then n, n+1 never re-clicked"); }
                            else count("notelock: n+1 clicked first (blocked), then n, then n+1");

                            done = true;
                            break;
                        }

                        case 2: // n is skipped: n+1 is clicked while n still waits for its click
                            if (s >= a.Meh * 0.9) break;
                            a.Press.Removed = true;
                            count("notelock: n skipped, n+1 clicked while n still hittable");
                            done = true;
                            break;

                        default: // double tap on n
                        {
                            double g = rng.Range(25, 80);
                            double t2 = ta + g;
                            if (t2 >= tb - 5) break;

                            int btn = freeButton(t2 - 3, t2 + 28, 1 - a.Press.Button);
                            if (btn < 0) break;

                            var (ax, ay) = m.PosAt(ta);
                            m.RemovePathBetween(ta, t2);
                            m.SetPoint(t2, ax, ay);
                            m.AddHold(btn, t2, t2 + 25);
                            count(dist < a.Radius ? "notelock: double tap on n, n+1 under the cursor" : "notelock: double tap on n");
                            done = true;
                            break;
                        }
                    }

                    if (done) n++;
                }
            }
        }
    }
}
