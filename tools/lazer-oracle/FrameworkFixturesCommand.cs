using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using osu.Framework;
using osu.Framework.Allocation;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Colour;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Effects;
using osu.Framework.Graphics.Pooling;
using osu.Framework.Graphics.Shapes;
using osu.Framework.Graphics.Sprites;
using osu.Framework.Graphics.Textures;
using osu.Framework.Graphics.Transforms;
using osu.Framework.Input;
using osu.Framework.Input.Bindings;
using osu.Framework.Input.Events;
using osu.Framework.Input.Handlers;
using osu.Framework.Input.StateChanges;
using osu.Framework.IO.Stores;
using osu.Framework.Platform;
using osu.Framework.Timing;
using osu.Game.Graphics;
using osu.Game.Resources;
using osuTK;
using osuTK.Input;

namespace LazerOracle
{
    /// <summary>
    /// <c>framework-fixtures</c>: builds plain osu-framework trees (Container, Box, FillFlowContainer) from a JSON spec, hosts them in a headless
    /// game, moves a fixture clock to each requested time (forwards and backwards) and writes every drawable's quad, alpha, colour and so on
    /// (the <c>ui-tree</c> line shape, <see cref="UiTreeDump"/>) at each time. The Rust crate <c>osu-ui</c> builds the same spec and must agree.
    /// Spec: crates/osu-ui/tests/fixtures/framework.json (<c>fixtures[]</c>: name, samples (ms, any order), tree, optional rewind, optional probes).
    /// Output: <c>{schema, kind:"ui-framework", framework_version, spec, fixtures:[{name, samples:[{time, nodes:[ui-tree lines], hits?:[[pre-order index of each
    /// drawable whose ReceivePositionalInputAt(probe) is true]]}]}]}</c>.
    /// No osu.Game screen is involved: this is osu-framework alone (plus lazer's fonts and textures, which the game's resource store gets).
    /// Extra spec for the lazer-drawing fixtures: node types <c>Sprite</c> (<c>texture</c>: a lookup name in the textures store, <c>texture_rectangle</c>,
    /// <c>texture_relative_size_axes</c>, <c>edge_smoothness</c>) and <c>SpriteText</c> (<c>text</c>, <c>font</c> {typeface, weight, size, italics,
    /// fixed_width}, <c>shadow</c>, <c>shadow_colour</c>, <c>shadow_offset</c>, <c>spacing</c>, <c>multiline</c>, <c>truncate</c>, <c>ellipsis</c>,
    /// <c>use_full_glyph_height</c>, <c>max_width</c>, <c>width</c>, <c>height</c>, <c>padding</c>); containers take <c>edge_effect</c> and
    /// <c>masking_smoothness</c>. Input fixtures (<c>"input": true</c>, <c>inputs</c>: one list of scripted inputs per sample) make the root an
    /// InputManager; a node with <c>probe</c> logs every event it is offered (<c>events</c> of the sample, <c>state</c>: focused / hovered / dragged), a
    /// <c>KeyBindingContainer</c> node has <c>key_bindings</c>.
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


        /// <summary>A composite with <c>AutoSizeDuration</c> / <c>AutoSizeEasing</c> (<c>protected set</c> on CompositeDrawable, set from a spec's <c>auto_size_duration</c>).</summary>
        private interface IAutoSizeAnim
        {
            void SetAutoSizeAnim(float duration, Easing easing);
        }

        private sealed partial class AutoSizeContainer : Container, IAutoSizeAnim
        {
            public void SetAutoSizeAnim(float duration, Easing easing)
            {
                AutoSizeDuration = duration;
                AutoSizeEasing = easing;
            }
        }

        private sealed partial class AutoSizeFlow : FillFlowContainer, IAutoSizeAnim
        {
            public void SetAutoSizeAnim(float duration, Easing easing)
            {
                AutoSizeDuration = duration;
                AutoSizeEasing = easing;
            }
        }

        /// <summary>A container that adds its children in a <c>[BackgroundDependencyLoader]</c> method, as lazer's screens and drawables do (spec <c>load_script</c>).</summary>
        private sealed partial class LoadScriptContainer : Container
        {
            public Action<Container>? Script;

            [BackgroundDependencyLoader]
            private void load()
            {
                Script?.Invoke(this);
            }
        }

        private static readonly System.Reflection.PropertyInfo isMaskedAway = typeof(Drawable).GetProperty("IsMaskedAway", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public)
                                                                              ?? throw new InvalidOperationException("Drawable.IsMaskedAway not found");

        // ---- input fixtures ----

        /// <summary>The trace of the events probes were offered since the last sample.</summary>
        private static readonly List<string> events = new List<string>();

        private enum TestAction
        {
            Action0,
            Action1,
            Action2,
            Action3,
        }

        /// <summary>What a probe handles and takes part in (the fixture spec's <c>probe</c>).</summary>
        private sealed class ProbeConfig
        {
            public readonly HashSet<string> Handles = new HashSet<string>();
            public bool Positional = true, NonPositional = true, RequestsFocus, AcceptsFocus, ChangeFocusOnClick = true, DragBlocksClick = true, KeyBindingHandler;

            public static ProbeConfig Parse(JsonElement e)
            {
                var c = new ProbeConfig();
                if (e.TryGetProperty("handles", out var h)) foreach (var x in h.EnumerateArray()) c.Handles.Add(x.GetString()!);
                if (e.TryGetProperty("positional", out var p)) c.Positional = p.GetBoolean();
                if (e.TryGetProperty("non_positional", out var np)) c.NonPositional = np.GetBoolean();
                if (e.TryGetProperty("requests_focus", out var rf)) c.RequestsFocus = rf.GetBoolean();
                if (e.TryGetProperty("accepts_focus", out var af)) c.AcceptsFocus = af.GetBoolean();
                if (e.TryGetProperty("change_focus_on_click", out var cf)) c.ChangeFocusOnClick = cf.GetBoolean();
                if (e.TryGetProperty("drag_blocks_click", out var db)) c.DragBlocksClick = db.GetBoolean();
                if (e.TryGetProperty("key_binding_handler", out var kb)) c.KeyBindingHandler = kb.GetBoolean();
                return c;
            }
        }

        private static string num(float v) => JsonSerializer.Serialize((double)v);

        private static string vs(Vector2 v) => "[" + num(v.X) + "," + num(v.Y) + "]";

        private static string nameOf(Drawable? d) => d == null ? "null" : JsonOut.Str(d.Name);

        /// <summary>One trace entry; <c>blocking</c> events return whether the probe is configured to handle them, the others report false.</summary>
        private static bool log(Drawable d, ProbeConfig c, string ev, bool blocking, string details)
        {
            bool handled = blocking && c.Handles.Contains(ev);
            events.Add("{\"kind\":\"event\",\"target\":" + JsonOut.Str(d.Name) + ",\"event\":\"" + ev + "\",\"handled\":" + (handled ? "true" : "false") + details + "}");
            return handled;
        }

        private static string pos(UIEvent e) => ",\"pos\":" + vs(e.ScreenSpaceMousePosition);

        private static string btn(MouseButtonEvent e) => ",\"button\":\"" + e.Button + "\"" + pos(e) + ",\"down_pos\":" + vs(e.ScreenSpaceMouseDownPosition);

        private static class Probes
        {
            public static bool MouseMove(Drawable d, ProbeConfig c, MouseMoveEvent e) => log(d, c, "MouseMove", true, pos(e) + ",\"last\":" + vs(e.ScreenSpaceLastMousePosition));
            public static bool Hover(Drawable d, ProbeConfig c, HoverEvent e) => log(d, c, "Hover", true, pos(e));
            public static void HoverLost(Drawable d, ProbeConfig c, HoverLostEvent e) => log(d, c, "HoverLost", false, pos(e));
            public static bool MouseDown(Drawable d, ProbeConfig c, MouseDownEvent e) => log(d, c, "MouseDown", true, btn(e));
            public static void MouseUp(Drawable d, ProbeConfig c, MouseUpEvent e) => log(d, c, "MouseUp", false, btn(e));
            public static bool Click(Drawable d, ProbeConfig c, ClickEvent e) => log(d, c, "Click", true, btn(e));
            public static bool DoubleClick(Drawable d, ProbeConfig c, DoubleClickEvent e) => log(d, c, "DoubleClick", true, btn(e));
            public static bool DragStart(Drawable d, ProbeConfig c, DragStartEvent e) => log(d, c, "DragStart", true, btn(e));
            public static void Drag(Drawable d, ProbeConfig c, DragEvent e) => log(d, c, "Drag", false, btn(e) + ",\"last\":" + vs(e.ScreenSpaceLastMousePosition));
            public static void DragEnd(Drawable d, ProbeConfig c, DragEndEvent e) => log(d, c, "DragEnd", false, btn(e));
            public static bool Scroll(Drawable d, ProbeConfig c, ScrollEvent e) => log(d, c, "Scroll", true, ",\"delta\":" + vs(e.ScrollDelta) + ",\"precise\":" + (e.IsPrecise ? "true" : "false"));
            public static void Focus(Drawable d, ProbeConfig c, FocusEvent e) => log(d, c, "Focus", false, ",\"other\":" + nameOf(e.PreviouslyFocused));
            public static void FocusLost(Drawable d, ProbeConfig c, FocusLostEvent e) => log(d, c, "FocusLost", false, ",\"other\":" + nameOf(e.NextFocused));
            public static bool KeyDown(Drawable d, ProbeConfig c, KeyDownEvent e) => log(d, c, "KeyDown", true, ",\"key\":\"" + e.Key + "\",\"repeat\":" + (e.Repeat ? "true" : "false"));
            public static void KeyUp(Drawable d, ProbeConfig c, KeyUpEvent e) => log(d, c, "KeyUp", false, ",\"key\":\"" + e.Key + "\"");

            public static bool Pressed(Drawable d, ProbeConfig c, KeyBindingPressEvent<TestAction> e) =>
                c.KeyBindingHandler && log(d, c, "KeyBindingPress", true, ",\"action\":" + (int)e.Action + ",\"repeat\":" + (e.Repeat ? "true" : "false"));

            public static void Released(Drawable d, ProbeConfig c, KeyBindingReleaseEvent<TestAction> e)
            {
                if (c.KeyBindingHandler)
                    log(d, c, "KeyBindingRelease", false, ",\"action\":" + (int)e.Action);
            }

            public static bool BindingScroll(Drawable d, ProbeConfig c, KeyBindingScrollEvent<TestAction> e) =>
                c.KeyBindingHandler && log(d, c, "KeyBindingScroll", true, ",\"action\":" + (int)e.Action + ",\"amount\":" + num(e.ScrollAmount) + ",\"precise\":" + (e.IsPrecise ? "true" : "false"));
        }

        private sealed partial class ProbeBox : Box, IKeyBindingHandler<TestAction>, IScrollBindingHandler<TestAction>
        {
            private readonly ProbeConfig c;

            public ProbeBox(ProbeConfig c) => this.c = c;

            public override bool HandlePositionalInput => c.Positional;
            public override bool HandleNonPositionalInput => c.NonPositional;
            public override bool RequestsFocus => c.RequestsFocus;
            public override bool AcceptsFocus => c.AcceptsFocus;
            public override bool ChangeFocusOnClick => c.ChangeFocusOnClick;
            public override bool DragBlocksClick => c.DragBlocksClick;

            protected override bool OnMouseMove(MouseMoveEvent e) => Probes.MouseMove(this, c, e);
            protected override bool OnHover(HoverEvent e) => Probes.Hover(this, c, e);
            protected override void OnHoverLost(HoverLostEvent e) => Probes.HoverLost(this, c, e);
            protected override bool OnMouseDown(MouseDownEvent e) => Probes.MouseDown(this, c, e);
            protected override void OnMouseUp(MouseUpEvent e) => Probes.MouseUp(this, c, e);
            protected override bool OnClick(ClickEvent e) => Probes.Click(this, c, e);
            protected override bool OnDoubleClick(DoubleClickEvent e) => Probes.DoubleClick(this, c, e);
            protected override bool OnDragStart(DragStartEvent e) => Probes.DragStart(this, c, e);
            protected override void OnDrag(DragEvent e) => Probes.Drag(this, c, e);
            protected override void OnDragEnd(DragEndEvent e) => Probes.DragEnd(this, c, e);
            protected override bool OnScroll(ScrollEvent e) => Probes.Scroll(this, c, e);
            protected override void OnFocus(FocusEvent e) => Probes.Focus(this, c, e);
            protected override void OnFocusLost(FocusLostEvent e) => Probes.FocusLost(this, c, e);
            protected override bool OnKeyDown(KeyDownEvent e) => Probes.KeyDown(this, c, e);
            protected override void OnKeyUp(KeyUpEvent e) => Probes.KeyUp(this, c, e);
            public bool OnPressed(KeyBindingPressEvent<TestAction> e) => Probes.Pressed(this, c, e);
            public void OnReleased(KeyBindingReleaseEvent<TestAction> e) => Probes.Released(this, c, e);
            public bool OnScroll(KeyBindingScrollEvent<TestAction> e) => Probes.BindingScroll(this, c, e);
        }

        private sealed partial class ProbeContainer : Container, IKeyBindingHandler<TestAction>, IScrollBindingHandler<TestAction>
        {
            private readonly ProbeConfig c;

            public ProbeContainer(ProbeConfig c) => this.c = c;

            public override bool HandlePositionalInput => c.Positional;
            public override bool HandleNonPositionalInput => c.NonPositional;
            public override bool RequestsFocus => c.RequestsFocus;
            public override bool AcceptsFocus => c.AcceptsFocus;
            public override bool ChangeFocusOnClick => c.ChangeFocusOnClick;
            public override bool DragBlocksClick => c.DragBlocksClick;

            protected override bool OnMouseMove(MouseMoveEvent e) => Probes.MouseMove(this, c, e);
            protected override bool OnHover(HoverEvent e) => Probes.Hover(this, c, e);
            protected override void OnHoverLost(HoverLostEvent e) => Probes.HoverLost(this, c, e);
            protected override bool OnMouseDown(MouseDownEvent e) => Probes.MouseDown(this, c, e);
            protected override void OnMouseUp(MouseUpEvent e) => Probes.MouseUp(this, c, e);
            protected override bool OnClick(ClickEvent e) => Probes.Click(this, c, e);
            protected override bool OnDoubleClick(DoubleClickEvent e) => Probes.DoubleClick(this, c, e);
            protected override bool OnDragStart(DragStartEvent e) => Probes.DragStart(this, c, e);
            protected override void OnDrag(DragEvent e) => Probes.Drag(this, c, e);
            protected override void OnDragEnd(DragEndEvent e) => Probes.DragEnd(this, c, e);
            protected override bool OnScroll(ScrollEvent e) => Probes.Scroll(this, c, e);
            protected override void OnFocus(FocusEvent e) => Probes.Focus(this, c, e);
            protected override void OnFocusLost(FocusLostEvent e) => Probes.FocusLost(this, c, e);
            protected override bool OnKeyDown(KeyDownEvent e) => Probes.KeyDown(this, c, e);
            protected override void OnKeyUp(KeyUpEvent e) => Probes.KeyUp(this, c, e);
            public bool OnPressed(KeyBindingPressEvent<TestAction> e) => Probes.Pressed(this, c, e);
            public void OnReleased(KeyBindingReleaseEvent<TestAction> e) => Probes.Released(this, c, e);
            public bool OnScroll(KeyBindingScrollEvent<TestAction> e) => Probes.BindingScroll(this, c, e);
        }

        private sealed partial class ProbeBindingContainer : KeyBindingContainer<TestAction>
        {
            private readonly List<KeyBinding> bindings = new List<KeyBinding>();
            private readonly bool handleRepeats;
            private readonly bool prioritised;

            public ProbeBindingContainer(JsonElement spec)
                : base(
                    spec.TryGetProperty("simultaneous", out var sm) ? Enum.Parse<SimultaneousBindingMode>(sm.GetString()!) : SimultaneousBindingMode.None,
                    spec.TryGetProperty("matching", out var mm) ? Enum.Parse<KeyCombinationMatchingMode>(mm.GetString()!) : KeyCombinationMatchingMode.Any)
            {
                handleRepeats = !spec.TryGetProperty("handle_repeats", out var hr) || hr.GetBoolean();
                prioritised = spec.TryGetProperty("prioritised", out var pr) && pr.GetBoolean();

                foreach (var b in spec.GetProperty("bindings").EnumerateArray())
                {
                    var keys = b.GetProperty("keys").EnumerateArray().Select(k => Enum.Parse<InputKey>(k.GetString()!)).ToArray();
                    bindings.Add(new KeyBinding(new KeyCombination(keys), (TestAction)b.GetProperty("action").GetInt32()));
                }
            }

            public override IEnumerable<IKeyBinding> DefaultKeyBindings => bindings;

            protected override bool HandleRepeats => handleRepeats;

            protected override bool Prioritised => prioritised;
        }

        // ---- lifecycle fixtures: ReceivePositionalInputAt overrides and pools ----

        /// <summary>A container whose ReceivePositionalInputAt is overridden the way lazer's Panel and BeatmapLeaderboardScore do (spec <c>hit</c>).</summary>
        private sealed partial class HitContainer : Container
        {
            /// <summary>"inflate": the DrawRectangle of the target (this when null) grown by Margin; "delegate": the target's own answer.</summary>
            public string Mode = "inflate";

            public string? TargetName;
            public Drawable? Target;
            public MarginPadding Margin;

            public override bool ReceivePositionalInputAt(Vector2 screenSpacePos)
            {
                if (Mode == "delegate")
                    return Target!.ReceivePositionalInputAt(screenSpacePos);

                var t = Target ?? this;
                return t.DrawRectangle.Inflate(Margin).Contains(t.ToLocalSpace(screenSpacePos));
            }
        }

        private sealed partial class FixturePoolable : PoolableDrawable
        {
            public Action<Drawable>? Prepare;
            public Action<Drawable>? Free;

            public void SetChild(Drawable d) => InternalChild = d;

            protected override void PrepareForUse() => Prepare?.Invoke(this);

            protected override void FreeAfterUse() => Free?.Invoke(this);
        }

        private sealed partial class FixturePool : DrawablePool<FixturePoolable>
        {
            private readonly Func<FixturePoolable> create;

            public FixturePool(int initialSize, int? maximumSize, Func<FixturePoolable> create)
                : base(initialSize, maximumSize)
            {
                this.create = create;
            }

            protected override FixturePoolable CreateNewDrawable() => create();
        }

        /// <summary>The root of an input fixture: an InputManager fed by the script instead of a device.</summary>
        private sealed partial class ScriptInputManager : CustomInputManager
        {
            public readonly ScriptHandler Handler = new ScriptHandler();

            protected override void LoadComplete()
            {
                base.LoadComplete();
                AddHandler(Handler);
            }
        }

        private sealed class ScriptHandler : InputHandler
        {
            public override bool IsActive => true;

            public void Enqueue(IInput input) => PendingInputs.Enqueue(input);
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
            private ScriptInputManager? inputManager;
            private JsonElement[] inputs = Array.Empty<JsonElement>();
            private readonly Dictionary<string, Drawable> byName = new Dictionary<string, Drawable>();
            private readonly Dictionary<string, FixturePool> pools = new Dictionary<string, FixturePool>();
            private JsonElement[] ops = Array.Empty<JsonElement>();
            private JsonElement[] late = Array.Empty<JsonElement>();

            public FixtureGame(JsonElement[] fixtures)
            {
                this.fixtures = fixtures;
            }

            protected override void LoadComplete()
            {
                base.LoadComplete();

                // lazer's own resources (fonts, textures), as OsuGameBase adds them
                Resources.AddStore(new DllResourceStore(OsuResources.ResourceAssembly));
                AddFont(Resources, @"Fonts/Torus/Torus-Regular");
                AddFont(Resources, @"Fonts/Torus/Torus-Light");
                AddFont(Resources, @"Fonts/Torus/Torus-SemiBold");
                AddFont(Resources, @"Fonts/Torus/Torus-Bold");
                AddFont(Resources, @"Fonts/Venera/Venera-Light");
                AddFont(Resources, @"Fonts/Venera/Venera-Bold");
                AddFont(Resources, @"Fonts/Venera/Venera-Black");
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
                        events.Clear();
                        manual = new ManualClock { CurrentTime = 0, Rate = 1, IsRunning = true };
                        framed = new FramedClock(manual);
                        bool input = fx.TryGetProperty("input", out var inp) && inp.GetBoolean();
                        inputs = input && fx.TryGetProperty("inputs", out var ins) ? ins.EnumerateArray().ToArray() : Array.Empty<JsonElement>();
                        byName.Clear();
                        pools.Clear();
                        ops = fx.TryGetProperty("ops", out var opsEl) ? opsEl.EnumerateArray().ToArray() : Array.Empty<JsonElement>();
                        late = fx.TryGetProperty("late", out var lateEl) ? lateEl.EnumerateArray().ToArray() : Array.Empty<JsonElement>();
                        root = (Container)build(fx.GetProperty("tree"), rewind, true, input);

                        foreach (var (d, spec) in built)
                        {
                            if (spec.TryGetProperty("name", out var bn) && !byName.ContainsKey(bn.GetString()!))
                                byName[bn.GetString()!] = d;
                        }

                        foreach (var (d, _) in built)
                        {
                            if (d is HitContainer hc && hc.TargetName != null)
                                hc.Target = byName[hc.TargetName];
                        }

                        inputManager = root as ScriptInputManager;
                        root.Clock = framed;
                        Add(root);
                        phase = 1;
                        break;
                    }

                    case 1:
                        // transforms must be added once the tree is loaded and has a clock (else the framework applies them at once)
                        if (root!.LoadState < LoadState.Loaded)
                            break;

                        foreach (var (d, spec) in built.ToArray())
                            if (spec.TryGetProperty("transforms", out var tf))
                                applyTransforms(d, tf);

                        // children added after the tree has loaded (the container is Ready or Loaded: the child is loaded at once, alive at the container's next life check)
                        foreach (JsonElement l in late)
                        {
                            var parent = (Container<Drawable>)byName[l.GetProperty("parent").GetString()!];

                            foreach (JsonElement k in l.GetProperty("children").EnumerateArray())
                            {
                                int before = built.Count;
                                var added = build(k, false, false);
                                if (k.TryGetProperty("name", out var ln))
                                    byName[ln.GetString()!] = added;
                                registerNames(before);
                                parent.Add(added);
                            }
                        }

                        phase = 2;
                        manual!.CurrentTime = samples[0];
                        events.Clear();
                        enqueueInputs(0);
                        runOps(0);
                        break;

                    case 2:
                        manual!.CurrentTime = samples[sampleIndex];
                        enqueueInputs(sampleIndex);
                        if (sampleIndex > 0)
                            runOps(sampleIndex);
                        break;
                }
            }

            /// <summary>Makes the named drawables built since <paramref name="from"/> (an index of <c>built</c>) findable by the ops.</summary>
            private void registerNames(int from)
            {
                for (int i = from; i < built.Count; i++)
                {
                    if (built[i].Item2.TryGetProperty("name", out var bn))
                        byName.TryAdd(bn.GetString()!, built[i].Item1);
                }
            }

            /// <summary>The scripted structure changes of a sample (spec <c>ops</c>), done before the frame of that sample.</summary>
            private void runOps(int sample)
            {
                if (sample >= ops.Length)
                    return;

                foreach (JsonElement op in ops[sample].EnumerateArray())
                {
                    switch (op.GetProperty("op").GetString())
                    {
                        case "detach":
                        {
                            var d = byName[op.GetProperty("node").GetString()!];
                            ((Container<Drawable>)d.Parent!).Remove(d, false);
                            break;
                        }

                        // new drawables built and added to a parent (that is loaded: they are loaded at once, and alive after its next life check)
                        case "add":
                        {
                            var parent = (Container<Drawable>)byName[op.GetProperty("parent").GetString()!];

                            foreach (JsonElement k in op.GetProperty("children").EnumerateArray())
                            {
                                int before = built.Count;
                                var added = build(k, false, false);
                                registerNames(before);
                                parent.Add(added);
                            }

                            break;
                        }

                        case "attach":
                            ((Container<Drawable>)byName[op.GetProperty("parent").GetString()!]).Add(byName[op.GetProperty("node").GetString()!]);
                            break;

                        case "pool_get":
                        {
                            var p = pools[op.GetProperty("pool").GetString()!].Get(x =>
                            {
                                if (op.TryGetProperty("setup", out var su))
                                    applyProps(x, su);
                            });

                            byName[op.GetProperty("as").GetString()!] = p;

                            if (op.TryGetProperty("parent", out var pp))
                                ((Container<Drawable>)byName[pp.GetString()!]).Add(p);
                            break;
                        }

                        case "return":
                            ((PoolableDrawable)byName[op.GetProperty("node").GetString()!]).Return();
                            break;

                        case "set":
                            applyProps(byName[op.GetProperty("node").GetString()!], op);
                            break;

                        default: throw new ArgumentException("unknown op " + op);
                    }
                }
            }

            /// <summary>A few properties set from a spec (<c>setup</c> of a pool Get, <c>prepare</c> / <c>free</c> of a pool, the <c>set</c> op).</summary>
            private static void applyProps(Drawable d, JsonElement s)
            {
                if (s.TryGetProperty("name", out var nm)) d.Name = nm.GetString()!;
                if (s.TryGetProperty("alpha", out var al)) d.Alpha = f(al);
                if (s.TryGetProperty("x", out var x)) d.X = f(x);
                if (s.TryGetProperty("y", out var y)) d.Y = f(y);
                if (s.TryGetProperty("position", out var pos)) d.Position = vec(pos);
                if (s.TryGetProperty("rotation", out var ro)) d.Rotation = f(ro);
                if (s.TryGetProperty("scale", out var sc)) d.Scale = vec(sc);
                if (s.TryGetProperty("size", out var sz)) d.Size = vec(sz);
                if (s.TryGetProperty("lifetime_start", out var ls)) d.LifetimeStart = ls.GetDouble();
                if (s.TryGetProperty("lifetime_end", out var le)) d.LifetimeEnd = le.GetDouble();
            }

            /// <summary>Spec <c>DrawablePool</c>: <c>initial</c>, <c>max</c>, <c>name</c>, <c>instance_name</c> (each instance is named that plus its number), <c>template</c> (the one child of every
            /// instance), <c>prepare</c> and <c>free</c> (properties set in PrepareForUse / FreeAfterUse).</summary>
            private Drawable buildPool(JsonElement s, bool rewind)
            {
                string baseName = s.TryGetProperty("instance_name", out var inn) ? inn.GetString()! : "pooled";
                int counter = 0;
                JsonElement template = s.GetProperty("template");
                JsonElement? prepare = s.TryGetProperty("prepare", out var pr) ? pr : null;
                JsonElement? free = s.TryGetProperty("free", out var fr) ? fr : null;

                var pool = new FixturePool(s.GetProperty("initial").GetInt32(), s.TryGetProperty("max", out var mx) ? mx.GetInt32() : null, () =>
                {
                    var p = new FixturePoolable { Name = baseName + counter++ };
                    int before = built.Count;
                    p.SetChild(build(template, rewind, false));
                    built.RemoveRange(before, built.Count - before);
                    if (prepare != null) p.Prepare = d => applyProps(d, prepare.Value);
                    if (free != null) p.Free = d => applyProps(d, free.Value);
                    return p;
                });

                if (s.TryGetProperty("name", out var nm)) pool.Name = nm.GetString()!;
                pools[pool.Name] = pool;
                return pool;
            }

            private void enqueueInputs(int sample)
            {
                if (inputManager == null || sample >= inputs.Length)
                    return;

                foreach (JsonElement op in inputs[sample].EnumerateArray())
                {
                    switch (op.GetProperty("op").GetString())
                    {
                        case "move": inputManager.Handler.Enqueue(new MousePositionAbsoluteInput { Position = vec(op.GetProperty("pos")) }); break;
                        case "down": inputManager.Handler.Enqueue(new MouseButtonInput(Enum.Parse<MouseButton>(op.GetProperty("button").GetString()!), true)); break;
                        case "up": inputManager.Handler.Enqueue(new MouseButtonInput(Enum.Parse<MouseButton>(op.GetProperty("button").GetString()!), false)); break;
                        case "key_down": inputManager.Handler.Enqueue(new KeyboardKeyInput(Enum.Parse<Key>(op.GetProperty("key").GetString()!), true)); break;
                        case "key_up": inputManager.Handler.Enqueue(new KeyboardKeyInput(Enum.Parse<Key>(op.GetProperty("key").GetString()!), false)); break;

                        case "scroll":
                            inputManager.Handler.Enqueue(new MouseScrollRelativeInput { Delta = vec(op.GetProperty("delta")), IsPrecise = op.TryGetProperty("precise", out var pr) && pr.GetBoolean() });
                            break;

                        default: throw new ArgumentException("unknown input op " + op);
                    }
                }
            }

            private string inputSampleJson()
            {
                if (inputManager == null)
                    return "";

                string nm(Drawable? d) => d == null ? "null" : JsonOut.Str(d.Name);
                var sb = new StringBuilder(",\"events\":[").Append(string.Join(",", events)).Append("],\"state\":{\"focused\":").Append(nm(inputManager.FocusedDrawable));
                sb.Append(",\"hovered\":[").Append(string.Join(",", inputManager.HoveredDrawables.Select(h => nm(h)))).Append("],\"dragged\":").Append(nm(inputManager.DraggedDrawable)).Append('}');
                events.Clear();
                return sb.ToString();
            }

            protected override void UpdateAfterChildren()
            {
                base.UpdateAfterChildren();

                if (Failure != null || phase != 2 || index >= fixtures.Length)
                    return;

                try
                {
                    var lines = new List<string>();
                    TextureNames.Rebuild(new[] { ("resources", Textures) });
                    UiTreeDump.Dump(root!, 1000, false, lines);
                    sampleJson.Add("{\"time\":" + JsonSerializer.Serialize(samples[sampleIndex]) + ",\"nodes\":[" + string.Join(",", lines) + "]" + hits(fixtures[index]) + maskedFlags(fixtures[index]) + inputSampleJson() + "}");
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

            /// <summary>For a fixture with <c>"masked": true</c>: <c>IsMaskedAway</c> of every composite (pre-order of <c>Children</c>, leaves are <c>null</c>) as it stands while this frame updates (the result of the last frame's masking pass).</summary>
            private string maskedFlags(JsonElement fx)
            {
                if (!fx.TryGetProperty("masked", out var m) || !m.GetBoolean())
                    return "";

                var order = new List<Drawable>();
                collect(root!, order);
                return ",\"masked\":[" + string.Join(",", order.Select(d => d is CompositeDrawable ? ((bool)isMaskedAway.GetValue(d)!) ? "true" : "false" : "null")) + "]";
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

            private static EdgeEffectParameters edgeEffect(JsonElement ee) => new EdgeEffectParameters
            {
                Type = Enum.Parse<EdgeEffectType>(ee.GetProperty("type").GetString()!),
                Radius = f(ee.GetProperty("radius")),
                Roundness = ee.TryGetProperty("roundness", out var ero) ? f(ero) : 0,
                Offset = ee.TryGetProperty("offset", out var eof) ? vec(eof) : Vector2.Zero,
                Colour = ee.TryGetProperty("colour", out var eco) ? c4(eco) : Colour4.Black,
                Hollow = ee.TryGetProperty("hollow", out var eho) && eho.GetBoolean(),
            };

            private static Easing easing(JsonElement st) => st.TryGetProperty("easing", out var e) ? Enum.Parse<Easing>(e.GetString()!) : Easing.None;

            private static double dur(JsonElement st) => st.TryGetProperty("duration", out var e) ? e.GetDouble() : 0;

            private static Dimension dimension(JsonElement e) => new Dimension(
                e.TryGetProperty("mode", out var m) ? Enum.Parse<GridSizeMode>(m.GetString()!) : GridSizeMode.Distributed,
                e.TryGetProperty("size", out var sz) ? f(sz) : 0,
                e.TryGetProperty("min_size", out var mn) ? f(mn) : 0,
                e.TryGetProperty("max_size", out var mx) ? f(mx) : float.MaxValue);

            /// <summary>The SpriteText properties of a spec (a node, or a part of a text flow).</summary>
            private static void configureText(SpriteText st, JsonElement s)
            {
                if (s.TryGetProperty("font", out var fo))
                {
                    st.Font = OsuFont.GetFont(
                        fo.TryGetProperty("typeface", out var tf) ? Enum.Parse<Typeface>(tf.GetString()!) : Typeface.Torus,
                        fo.TryGetProperty("size", out var fs) ? f(fs) : OsuFont.DEFAULT_FONT_SIZE,
                        fo.TryGetProperty("weight", out var fw) ? Enum.Parse<FontWeight>(fw.GetString()!) : FontWeight.Medium,
                        fo.TryGetProperty("italics", out var fi) && fi.GetBoolean(),
                        fo.TryGetProperty("fixed_width", out var ff) && ff.GetBoolean());
                }

                if (s.TryGetProperty("text", out var tt)) st.Text = tt.GetString()!;
                if (s.TryGetProperty("shadow", out var shd)) st.Shadow = shd.GetBoolean();
                if (s.TryGetProperty("shadow_colour", out var shc)) st.ShadowColour = c4(shc);
                if (s.TryGetProperty("shadow_offset", out var sho)) st.ShadowOffset = vec(sho);
                if (s.TryGetProperty("spacing", out var spg)) st.Spacing = vec(spg);
                if (s.TryGetProperty("multiline", out var ml)) st.AllowMultiline = ml.GetBoolean();
                if (s.TryGetProperty("truncate", out var tr)) st.Truncate = tr.GetBoolean();
                if (s.TryGetProperty("ellipsis", out var el)) st.EllipsisString = el.GetString()!;
                if (s.TryGetProperty("use_full_glyph_height", out var ufh)) st.UseFullGlyphHeight = ufh.GetBoolean();
                if (s.TryGetProperty("max_width", out var mxw)) st.MaxWidth = f(mxw);
                if (s.TryGetProperty("padding", out var stp)) st.Padding = mp(stp);
            }

            private Drawable build(JsonElement s, bool rewind, bool isRoot, bool input = false)
            {
                string type = s.GetProperty("type").GetString()!;

                if (type == "DrawablePool")
                {
                    var pool = buildPool(s, rewind);
                    built.Add((pool, s));
                    return pool;
                }

                ProbeConfig? probe = s.TryGetProperty("probe", out var pb) ? ProbeConfig.Parse(pb) : null;
                Drawable d = type switch
                {
                    "Container" => isRoot && input ? new ScriptInputManager() : isRoot && rewind ? new RewindContainer() : probe != null ? new ProbeContainer(probe) : s.TryGetProperty("auto_size_duration", out _) ? new AutoSizeContainer() : new Container(),
                    "LoadScriptContainer" => new LoadScriptContainer(),
                    "Box" => probe != null ? new ProbeBox(probe) : new Box(),
                    "Sprite" => new Sprite(),
                    "SpriteText" => new SpriteText(),
                    "HitContainer" => new HitContainer(),
                    "FillFlowContainer" => s.TryGetProperty("auto_size_duration", out _) ? new AutoSizeFlow() : new FillFlowContainer(),
                    "GridContainer" => new GridContainer(),
                    "TextFlowContainer" => new TextFlowContainer(),
                    "KeyBindingContainer" => new ProbeBindingContainer(s.GetProperty("key_bindings")),
                    _ => throw new ArgumentException($"unknown drawable type {type}"),
                };

                // an InputManager is born relatively sized: the spec's own size is what counts
                if (d is ScriptInputManager)
                    d.RelativeSizeAxes = Axes.None;

                // Relative axes first: setting them converts Size/Position, and before a Size is set that conversion has nothing to convert.
                if (s.TryGetProperty("relative_size_axes", out var rsa)) d.RelativeSizeAxes = Enum.Parse<Axes>(rsa.GetString()!);
                if (s.TryGetProperty("relative_position_axes", out var rpa)) d.RelativePositionAxes = Enum.Parse<Axes>(rpa.GetString()!);
                if (s.TryGetProperty("fill_mode", out var fm)) d.FillMode = Enum.Parse<FillMode>(fm.GetString()!);
                if (s.TryGetProperty("fill_aspect_ratio", out var far)) d.FillAspectRatio = f(far);

                if (s.TryGetProperty("name", out var nm)) d.Name = nm.GetString()!;
                if (s.TryGetProperty("size", out var sz)) d.Size = vec(sz);
                if (s.TryGetProperty("width", out var wd)) d.Width = f(wd);
                if (s.TryGetProperty("height", out var hg)) d.Height = f(hg);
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

                if (d is Sprite sprite)
                {
                    if (s.TryGetProperty("texture_relative_size_axes", out var tra)) sprite.TextureRelativeSizeAxes = Enum.Parse<Axes>(tra.GetString()!);
                    if (s.TryGetProperty("texture_rectangle", out var trc)) sprite.TextureRectangle = new osu.Framework.Graphics.Primitives.RectangleF(f(trc[0]), f(trc[1]), f(trc[2]), f(trc[3]));
                    if (s.TryGetProperty("edge_smoothness", out var es)) sprite.EdgeSmoothness = vec(es);
                    if (s.TryGetProperty("texture", out var tx)) sprite.Texture = Textures.Get(tx.GetString()!) ?? throw new ArgumentException("no texture " + tx.GetString());
                }

                if (d is SpriteText st)
                    configureText(st, s);

                if (d is HitContainer hit)
                {
                    JsonElement h = s.GetProperty("hit");
                    hit.Mode = h.GetProperty("mode").GetString()!;
                    if (h.TryGetProperty("target", out var ht)) hit.TargetName = ht.GetString();
                    if (h.TryGetProperty("margin", out var hm)) hit.Margin = mp(hm);
                }

                if (d is GridContainer grid)
                {
                    if (s.TryGetProperty("padding", out var gpd)) grid.Padding = mp(gpd);
                    if (s.TryGetProperty("rows", out var rws)) grid.RowDimensions = rws.EnumerateArray().Select(dimension).ToArray();
                    if (s.TryGetProperty("columns", out var cls)) grid.ColumnDimensions = cls.EnumerateArray().Select(dimension).ToArray();

                    // "content": rows of cells; a cell is a node spec or null
                    if (s.TryGetProperty("content", out var cnt))
                    {
                        grid.Content = cnt.EnumerateArray()
                                          .Select(row => row.EnumerateArray().Select(cell => cell.ValueKind == JsonValueKind.Null ? null! : build(cell, rewind, false)).ToArray())
                                          .ToArray();
                    }
                }

                if (d is TextFlowContainer flow)
                {
                    if (s.TryGetProperty("padding", out var tpd)) flow.Padding = mp(tpd);
                    if (s.TryGetProperty("auto_size_axes", out var tas)) flow.AutoSizeAxes = Enum.Parse<Axes>(tas.GetString()!);
                    if (s.TryGetProperty("text_anchor", out var tan)) flow.TextAnchor = Enum.Parse<Anchor>(tan.GetString()!);
                    if (s.TryGetProperty("line_spacing", out var lsp)) flow.LineSpacing = f(lsp);
                    if (s.TryGetProperty("paragraph_spacing", out var psp)) flow.ParagraphSpacing = f(psp);
                    if (s.TryGetProperty("first_line_indent", out var fli)) flow.FirstLineIndent = f(fli);
                    if (s.TryGetProperty("content_indent", out var cin)) flow.ContentIndent = f(cin);

                    // "parts": {"text", + the SpriteText properties}, {"new_line": true}, {"new_paragraph": true}
                    if (s.TryGetProperty("parts", out var prts))
                    {
                        foreach (JsonElement part in prts.EnumerateArray())
                        {
                            if (part.TryGetProperty("new_line", out _)) flow.NewLine();
                            else if (part.TryGetProperty("new_paragraph", out _)) flow.NewParagraph();
                            else flow.AddText(part.GetProperty("text").GetString()!, t => configureText(t, part));
                        }
                    }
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
                    if (s.TryGetProperty("masking_smoothness", out var msm)) c.MaskingSmoothness = f(msm);

                    if (s.TryGetProperty("edge_effect", out var ee))
                    {
                        c.EdgeEffect = new EdgeEffectParameters
                        {
                            Type = Enum.Parse<EdgeEffectType>(ee.GetProperty("type").GetString()!),
                            Radius = f(ee.GetProperty("radius")),
                            Roundness = ee.TryGetProperty("roundness", out var ero) ? f(ero) : 0,
                            Offset = ee.TryGetProperty("offset", out var eof) ? vec(eof) : Vector2.Zero,
                            Colour = ee.TryGetProperty("colour", out var eco) ? c4(eco) : Colour4.Black,
                            Hollow = ee.TryGetProperty("hollow", out var eho) && eho.GetBoolean(),
                        };
                    }

                    if (s.TryGetProperty("auto_size_axes", out var asa)) c.AutoSizeAxes = Enum.Parse<Axes>(asa.GetString()!);

                    if (d is IAutoSizeAnim anim && s.TryGetProperty("auto_size_duration", out var asd))
                        anim.SetAutoSizeAnim(f(asd), s.TryGetProperty("auto_size_easing", out var ase) ? Enum.Parse<Easing>(ase.GetString()!) : Easing.None);

                    if (d is LoadScriptContainer lsc && s.TryGetProperty("load_script", out var script))
                    {
                        lsc.Script = target =>
                        {
                            int before = built.Count;

                            foreach (JsonElement k in script.GetProperty("children").EnumerateArray())
                                target.Add(build(k, rewind, false));

                            registerNames(before);
                        };
                    }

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
                    case "ShearTo": { Vector2 v = vec(st.GetProperty("value")); return o => o.TransformTo(nameof(Drawable.Shear), v, d, e); }
                    case "MarginTo": { MarginPadding v = mp(st.GetProperty("value")); return o => o.TransformTo(nameof(Drawable.Margin), v, d, e); }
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

                        // transforms whose member is not on Drawable: typed on the concrete container, so they cannot join a chain (first step, alone)
                        case "PaddingTo":
                            ((Container)target).TransformTo(nameof(Container.Padding), mp(st.GetProperty("value")), dur(st), easing(st));
                            break;

                        // CompositeDrawable edge effect transforms: typed on the concrete container, first step, alone
                        case "FadeEdgeEffectTo":
                            ((Container)target).FadeEdgeEffectTo(f(st.GetProperty("value")), dur(st), easing(st));
                            break;

                        case "FadeEdgeEffectColourTo":
                            ((Container)target).FadeEdgeEffectTo(c4(st.GetProperty("value")), dur(st), easing(st));
                            break;

                        case "TweenEdgeEffectTo":
                            ((Container)target).TweenEdgeEffectTo(edgeEffect(st.GetProperty("value")), dur(st), easing(st));
                            break;

                        // Container<T>.BorderThickness is public (CompositeDrawable's is protected): the member of the transform's `nameof`
                        case "BorderThicknessTo":
                            ((Container)target).TransformTo(nameof(Container.BorderThickness), f(st.GetProperty("value")), dur(st), easing(st));
                            break;

                        case "SpacingTo":
                            if (target is SpriteText spacingText) spacingText.TransformSpacingTo(vec(st.GetProperty("value")), dur(st), easing(st));
                            else ((FillFlowContainer)target).TransformSpacingTo(vec(st.GetProperty("value")), dur(st), easing(st));
                            break;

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
