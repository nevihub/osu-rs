using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Colour;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Shapes;
using osu.Framework.Graphics.Transforms;
using osu.Framework.Platform;
using osu.Framework.Timing;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// <c>framework-fixtures</c>: builds plain osu-framework trees (Container, Box, FillFlowContainer) from a JSON spec, hosts them in a headless
    /// game, moves a fixture clock to each requested time (forwards and backwards) and writes every drawable's quad, alpha, colour and so on
    /// (the <c>ui-tree</c> line shape, <see cref="UiTreeDump"/>) at each time. The Rust crate <c>osu-ui</c> builds the same spec and must agree.
    /// Spec: crates/osu-ui/tests/fixtures/framework.json (<c>fixtures[]</c>: name, samples (ms, any order), tree, optional rewind, optional probes).
    /// Output: <c>{schema, kind:"ui-framework", framework_version, spec, fixtures:[{name, samples:[{time, nodes:[ui-tree lines], hits?:[[pre-order index of each
    /// drawable whose ReceivePositionalInputAt(probe) is true]]}]}]}</c>.
    /// No osu.Game screen is involved: this is osu-framework alone.
    /// </summary>
    public static class FrameworkFixturesCommand
    {
        public static void Run(string specPath, string outPath)
        {
            using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(specPath), new JsonDocumentOptions { CommentHandling = JsonCommentHandling.Skip });
            JsonElement[] fixtures = doc.RootElement.GetProperty("fixtures").EnumerateArray().ToArray();

            string scratch = Path.Combine(Path.GetTempPath(), "lazer-oracle-fw-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(scratch);
            string oldCwd = Environment.CurrentDirectory;
            string absOut = Path.GetFullPath(outPath, oldCwd);
            string absSpec = Path.GetFullPath(specPath, oldCwd);
            FixtureGame game;

            try
            {
                Environment.CurrentDirectory = scratch;
                game = new FixtureGame(fixtures);
                using var host = new HeadlessGameHost("lazer-oracle-fw-" + Guid.NewGuid().ToString("N"), new HostOptions(), realtime: false);
                host.Run(game);
            }
            finally
            {
                Environment.CurrentDirectory = oldCwd;
                try { Directory.Delete(scratch, true); } catch { }
            }

            if (game.Failure != null)
                throw new InvalidOperationException("framework-fixtures failed: " + game.Failure);

            if (game.Results.Count != fixtures.Length)
                throw new InvalidOperationException($"framework-fixtures: the host ended after {game.Results.Count} of {fixtures.Length} fixtures");

            JsonOut.WriteFile(absOut, new (string, string)[]
            {
                ("schema", "1"),
                ("kind", JsonOut.Str("ui-framework")),
                ("framework_version", JsonOut.Str(typeof(osu.Framework.Game).Assembly.GetName().Version?.ToString() ?? "")),
                ("spec", JsonOut.Str(Path.GetFileName(absSpec))),
            }, "fixtures", game.Results);
        }

        // RemoveCompletedTransforms is `public virtual bool { get; internal set; }`: a getter-only override keeps finished transforms
        // (so a backwards clock seek rewinds them); CompositeDrawable.AddInternal copies the parent's value to every child it gets.
        private sealed partial class RewindContainer : Container
        {
            public override bool RemoveCompletedTransforms => false;
        }

        private sealed partial class FixtureGame : osu.Framework.Game
        {
            private readonly JsonElement[] fixtures;
            public readonly List<string> Results = new List<string>();
            public string? Failure;

            private int index;
            private int phase; // 0 build, 1 wait for load, 2 sampling
            private Container? root;
            private ManualClock? manual;
            private FramedClock? framed;
            private double[] samples = Array.Empty<double>();
            private int sampleIndex;
            private readonly List<string> sampleJson = new List<string>();
            private readonly List<(Drawable, JsonElement)> built = new List<(Drawable, JsonElement)>();

            public FixtureGame(JsonElement[] fixtures)
            {
                this.fixtures = fixtures;
            }

            protected override void Update()
            {
                base.Update();

                if (Failure != null)
                    return;

                try
                {
                    step();
                }
                catch (Exception e)
                {
                    Failure = $"fixture {index} ({(index < fixtures.Length ? fixtures[index].GetProperty("name").GetString() : "?")}): {e}";
                    Host.Exit();
                }
            }

            private void step()
            {
                if (index >= fixtures.Length)
                {
                    Host.Exit();
                    return;
                }

                JsonElement fx = fixtures[index];

                switch (phase)
                {
                    case 0:
                    {
                        bool rewind = fx.TryGetProperty("rewind", out var rw) && rw.GetBoolean();
                        samples = fx.GetProperty("samples").EnumerateArray().Select(s => s.GetDouble()).ToArray();
                        sampleIndex = 0;
                        sampleJson.Clear();
                        built.Clear();
                        manual = new ManualClock { CurrentTime = 0, Rate = 1, IsRunning = true };
                        framed = new FramedClock(manual);
                        root = (Container)build(fx.GetProperty("tree"), rewind, true);
                        root.Clock = framed;
                        Add(root);
                        phase = 1;
                        break;
                    }

                    case 1:
                        // transforms must be added once the tree is loaded and has a clock (else the framework applies them at once)
                        if (root!.LoadState < LoadState.Loaded)
                            break;

                        foreach (var (d, spec) in built)
                            if (spec.TryGetProperty("transforms", out var tf))
                                applyTransforms(d, tf);

                        phase = 2;
                        manual!.CurrentTime = samples[0];
                        break;

                    case 2:
                        manual!.CurrentTime = samples[sampleIndex];
                        break;
                }
            }

            protected override void UpdateAfterChildren()
            {
                base.UpdateAfterChildren();

                if (Failure != null || phase != 2 || index >= fixtures.Length)
                    return;

                try
                {
                    var lines = new List<string>();
                    UiTreeDump.Dump(root!, 1000, false, lines);
                    sampleJson.Add("{\"time\":" + JsonSerializer.Serialize(samples[sampleIndex]) + ",\"nodes\":[" + string.Join(",", lines) + "]" + hits(fixtures[index]) + "}");
                    sampleIndex++;

                    if (sampleIndex >= samples.Length)
                    {
                        string name = fixtures[index].GetProperty("name").GetString()!;
                        Results.Add("{\"name\":" + JsonOut.Str(name) + ",\"samples\":[" + string.Join(",", sampleJson) + "]}");
                        Remove(root!, true);
                        root = null;
                        index++;
                        phase = 0;
                    }
                }
                catch (Exception e)
                {
                    Failure = $"fixture {index}: {e}";
                    Host.Exit();
                }
            }

            /// <summary>For each probe point of the fixture: the pre-order indices of the drawables whose ReceivePositionalInputAt is true.</summary>
            private string hits(JsonElement fx)
            {
                if (!fx.TryGetProperty("probes", out var probes))
                    return "";

                var order = new List<Drawable>();
                collect(root!, order);
                var sb = new StringBuilder(",\"hits\":[");
                bool firstProbe = true;

                foreach (JsonElement p in probes.EnumerateArray())
                {
                    sb.Append(firstProbe ? "[" : ",[");
                    firstProbe = false;
                    Vector2 pos = vec(p);
                    bool first = true;

                    for (int i = 0; i < order.Count; i++)
                    {
                        if (!order[i].ReceivePositionalInputAt(pos))
                            continue;

                        sb.Append(first ? "" : ",").Append(i);
                        first = false;
                    }

                    sb.Append(']');
                }

                return sb.Append(']').ToString();
            }

            private static void collect(Drawable d, List<Drawable> order)
            {
                order.Add(d);

                if (d is Container<Drawable> c)
                {
                    foreach (var k in c.Children)
                        collect(k, order);
                }
            }

            // ---- spec -> drawables ----

            private static float f(JsonElement e) => (float)e.GetDouble();

            private static Vector2 vec(JsonElement e) => new Vector2(f(e[0]), f(e[1]));

            // [top, right, bottom, left]
            private static MarginPadding mp(JsonElement e) => new MarginPadding { Top = f(e[0]), Right = f(e[1]), Bottom = f(e[2]), Left = f(e[3]) };

            private static Colour4 c4(JsonElement e) => new Colour4(f(e[0]), f(e[1]), f(e[2]), f(e[3]));

            private static ColourInfo colour(JsonElement e)
            {
                if (e.ValueKind == JsonValueKind.Array)
                    return c4(e);

                if (e.TryGetProperty("horizontal", out var h))
                    return ColourInfo.GradientHorizontal((SRGBColour)c4(h[0]), (SRGBColour)c4(h[1]));

                if (e.TryGetProperty("vertical", out var v))
                    return ColourInfo.GradientVertical((SRGBColour)c4(v[0]), (SRGBColour)c4(v[1]));

                throw new ArgumentException("colour must be [r,g,b,a] or {horizontal|vertical:[c1,c2]}");
            }

            private static Easing easing(JsonElement st) => st.TryGetProperty("easing", out var e) ? Enum.Parse<Easing>(e.GetString()!) : Easing.None;

            private static double dur(JsonElement st) => st.TryGetProperty("duration", out var e) ? e.GetDouble() : 0;

            private Drawable build(JsonElement s, bool rewind, bool isRoot)
            {
                string type = s.GetProperty("type").GetString()!;
                Drawable d = type switch
                {
                    "Container" => isRoot && rewind ? new RewindContainer() : new Container(),
                    "Box" => new Box(),
                    "FillFlowContainer" => new FillFlowContainer(),
                    _ => throw new ArgumentException($"unknown drawable type {type}"),
                };

                // Relative axes first: setting them converts Size/Position, and before a Size is set that conversion has nothing to convert.
                if (s.TryGetProperty("relative_size_axes", out var rsa)) d.RelativeSizeAxes = Enum.Parse<Axes>(rsa.GetString()!);
                if (s.TryGetProperty("relative_position_axes", out var rpa)) d.RelativePositionAxes = Enum.Parse<Axes>(rpa.GetString()!);
                if (s.TryGetProperty("fill_mode", out var fm)) d.FillMode = Enum.Parse<FillMode>(fm.GetString()!);
                if (s.TryGetProperty("fill_aspect_ratio", out var far)) d.FillAspectRatio = f(far);

                if (s.TryGetProperty("name", out var nm)) d.Name = nm.GetString()!;
                if (s.TryGetProperty("size", out var sz)) d.Size = vec(sz);
                if (s.TryGetProperty("position", out var pos)) d.Position = vec(pos);
                if (s.TryGetProperty("anchor", out var an)) d.Anchor = Enum.Parse<Anchor>(an.GetString()!);
                if (s.TryGetProperty("origin", out var og)) d.Origin = Enum.Parse<Anchor>(og.GetString()!);
                if (s.TryGetProperty("origin_position", out var op)) d.OriginPosition = vec(op);
                if (s.TryGetProperty("relative_anchor_position", out var rap)) d.RelativeAnchorPosition = vec(rap);
                if (s.TryGetProperty("scale", out var sc)) d.Scale = vec(sc);
                if (s.TryGetProperty("rotation", out var ro)) d.Rotation = f(ro);
                if (s.TryGetProperty("shear", out var sh)) d.Shear = vec(sh);
                if (s.TryGetProperty("margin", out var mg)) d.Margin = mp(mg);
                if (s.TryGetProperty("colour", out var co)) d.Colour = colour(co);
                if (s.TryGetProperty("alpha", out var al)) d.Alpha = f(al);
                if (s.TryGetProperty("always_present", out var ap)) d.AlwaysPresent = ap.GetBoolean();
                if (s.TryGetProperty("depth", out var dp)) d.Depth = f(dp);
                if (s.TryGetProperty("lifetime_start", out var ls)) d.LifetimeStart = ls.GetDouble();
                if (s.TryGetProperty("lifetime_end", out var le)) d.LifetimeEnd = le.GetDouble();
                if (s.TryGetProperty("bypass_auto_size_axes", out var bp)) d.BypassAutoSizeAxes = Enum.Parse<Axes>(bp.GetString()!);

                if (s.TryGetProperty("blending", out var bl))
                {
                    d.Blending = bl.GetString() switch
                    {
                        "additive" => BlendingParameters.Additive,
                        "mixture" => BlendingParameters.Mixture,
                        "none" => BlendingParameters.None,
                        var other => throw new ArgumentException($"unknown blending {other}"),
                    };
                }

                if (d is Container<Drawable> c)
                {
                    if (s.TryGetProperty("padding", out var pd)) c.Padding = mp(pd);
                    if (s.TryGetProperty("relative_child_size", out var rcs)) c.RelativeChildSize = vec(rcs);
                    if (s.TryGetProperty("relative_child_offset", out var rco)) c.RelativeChildOffset = vec(rco);
                    if (s.TryGetProperty("masking", out var mk)) c.Masking = mk.GetBoolean();
                    if (s.TryGetProperty("corner_radius", out var cr)) c.CornerRadius = f(cr);
                    if (s.TryGetProperty("corner_exponent", out var ce)) c.CornerExponent = f(ce);
                    if (s.TryGetProperty("border_thickness", out var bt)) c.BorderThickness = f(bt);
                    if (s.TryGetProperty("border_colour", out var bc)) c.BorderColour = colour(bc);
                    if (s.TryGetProperty("auto_size_axes", out var asa)) c.AutoSizeAxes = Enum.Parse<Axes>(asa.GetString()!);

                    if (d is FillFlowContainer ff)
                    {
                        if (s.TryGetProperty("direction", out var dir)) ff.Direction = Enum.Parse<FillDirection>(dir.GetString()!);
                        if (s.TryGetProperty("spacing", out var spc)) ff.Spacing = vec(spc);
                        if (s.TryGetProperty("maximum_size", out var mxs)) ff.MaximumSize = vec(mxs);
                    }

                    if (s.TryGetProperty("children", out var kids))
                    {
                        foreach (JsonElement k in kids.EnumerateArray())
                            c.Add(build(k, rewind, false));
                    }
                }

                // children first (post-order); transforms of different drawables do not depend on each other, so the order is free
                built.Add((d, s));
                return d;
            }

            // ---- transforms ----

            private static TransformSequence<Drawable>.Generator generator(JsonElement st)
            {
                string op = st.GetProperty("op").GetString()!;
                double d = dur(st);
                Easing e = easing(st);

                switch (op)
                {
                    case "FadeTo": { float v = f(st.GetProperty("value")); return o => o.FadeTo(v, d, e); }
                    case "FadeIn": return o => o.FadeIn(d, e);
                    case "FadeOut": return o => o.FadeOut(d, e);
                    case "FadeInFromZero": return o => o.FadeInFromZero(d, e);
                    case "FadeOutFromOne": return o => o.FadeOutFromOne(d, e);
                    case "FadeColour": { ColourInfo v = colour(st.GetProperty("value")); return o => o.FadeColour(v, d, e); }
                    case "RotateTo": { float v = f(st.GetProperty("value")); return o => o.RotateTo(v, d, e); }
                    case "ScaleTo": { Vector2 v = vec(st.GetProperty("value")); return o => o.ScaleTo(v, d, e); }
                    case "ResizeTo": { Vector2 v = vec(st.GetProperty("value")); return o => o.ResizeTo(v, d, e); }
                    case "ResizeWidthTo": { float v = f(st.GetProperty("value")); return o => o.ResizeWidthTo(v, d, e); }
                    case "ResizeHeightTo": { float v = f(st.GetProperty("value")); return o => o.ResizeHeightTo(v, d, e); }
                    case "MoveTo": { Vector2 v = vec(st.GetProperty("value")); return o => o.MoveTo(v, d, e); }
                    case "MoveToX": { float v = f(st.GetProperty("value")); return o => o.MoveToX(v, d, e); }
                    case "MoveToY": { float v = f(st.GetProperty("value")); return o => o.MoveToY(v, d, e); }
                    case "MoveToOffset": { Vector2 v = vec(st.GetProperty("value")); return o => o.MoveToOffset(v, d, e); }
                    default: throw new ArgumentException($"unknown transform op {op}");
                }
            }

            private static void applyTransforms(Drawable target, JsonElement steps)
            {
                TransformSequence<Drawable>? seq = null;

                foreach (JsonElement st in steps.EnumerateArray())
                {
                    string op = st.GetProperty("op").GetString()!;

                    switch (op)
                    {
                        case "Delay":
                            seq = seq == null ? target.Delay(dur(st)) : seq.Delay(dur(st));
                            break;

                        case "Then":
                            seq = seq!.Then(st.TryGetProperty("delay", out var dl) ? dl.GetDouble() : 0);
                            break;

                        case "Loop":
                        {
                            double pause = st.TryGetProperty("pause", out var p) ? p.GetDouble() : 0;

                            if (st.TryGetProperty("ops", out var ops))
                            {
                                var gens = ops.EnumerateArray().Select(generator).ToArray();

                                seq = st.TryGetProperty("iterations", out var it)
                                    ? seq!.Loop(pause, it.GetInt32(), gens)
                                    : seq!.Loop(pause, gens);
                            }
                            else
                            {
                                seq = st.TryGetProperty("iterations", out var it) ? seq!.Loop(pause, it.GetInt32()) : seq!.Loop(pause);
                            }

                            break;
                        }

                        default:
                        {
                            var gen = generator(st);
                            seq = seq == null ? gen(target) : seq.Append(gen);
                            break;
                        }
                    }
                }
            }
        }
    }
}
