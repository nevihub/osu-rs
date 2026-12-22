using System;
using System.Collections.Generic;
using Size = System.Drawing.Size;
using System.IO;
using osu.Framework;
using osu.Framework.Configuration;
using osu.Framework.Graphics.Rendering;
using osu.Framework.Input.Handlers;
using osu.Framework.Platform;
using SixLabors.ImageSharp;
using SixLabors.ImageSharp.PixelFormats;

namespace LazerOracle
{
    /// <summary>What <c>ui-tree</c> needs from a host: a game clock that moves by fixed steps and can be frozen.</summary>
    internal interface IUiStepHost
    {
        /// <summary>While true the game clock does not move (async loads run in real time).</summary>
        bool Frozen { get; set; }

        osu.Framework.Timing.IClock StepSource { get; }

        /// <summary>Called once per update frame, after the clock moved.</summary>
        Action<double>? OnStep { get; set; }

        /// <summary>Moves the stepped clock to an absolute time (a scripted `seek`); the next frame's elapsed time spans the jump.</summary>
        void SeekTo(double absoluteMs);

        /// <summary>Number of update frames run so far.</summary>
        long UpdateFrames { get; }

        void Exit();

        /// <summary>The scripted input handler (the only input handler of the host), or null: no input at all. Set before the host runs.</summary>
        ScriptedInputHandler? Input { get; set; }
    }

    /// <summary>
    /// A real-GPU host for <c>ui-tree --pixels</c>: osu-framework's SDL3 window and an explicit renderer,
    /// single-threaded (one update frame, then one draw frame, in turn), no input handlers, no sound device, the same stepped game clock
    /// as the headless host. A capture is requested from inside the update frame that also dumps the tree; the draw frame that follows
    /// reads the swap chain back just before it is presented, so the PNG shows exactly the dumped frame.
    /// </summary>
    internal sealed class UiShotHost : DesktopGameHost, IUiStepHost
    {
        private sealed class StepClock : osu.Framework.Timing.IClock
        {
            private double time;
            public double CurrentTime => time;
            public double Rate => 1;
            public bool IsRunning => true;
            public void Advance(double ms) => time += ms;
            public void Seek(double absoluteMs) => time = absoluteMs;
        }

        private readonly StepClock clock = new StepClock();
        private readonly osu.Framework.Timing.FramedClock framed;
        private readonly double stepMs;
        private readonly Size size;
        private readonly string renderer;
        private readonly string windowMode;

        public Action<double>? OnStep { get; set; }
        public volatile bool Frozen = true;
        bool IUiStepHost.Frozen { get => Frozen; set => Frozen = value; }
        public osu.Framework.Timing.IClock StepSource => clock;

        void IUiStepHost.SeekTo(double absoluteMs) => clock.Seek(absoluteMs);
        public long UpdateFrames { get; private set; }

        /// <summary>Name of the renderer that was set up, e.g. "Veldrid/Direct3D11", for the output file.</summary>
        public string RendererDescription { get; private set; } = "";

        /// <summary>Client size of the window as the renderer saw it at the last capture.</summary>
        public Size LastWindowSize { get; private set; }

        private (string path, long updateFrame)? pending;
        public readonly List<string> Captured = new List<string>();
        public string? CaptureError;
        public int PendingCount => pending == null ? 0 : 1;

        public UiShotHost(string name, double stepMs, Size size, string renderer, string windowMode)
            : base(name, new HostOptions())
        {
            this.stepMs = stepMs;
            this.size = size;
            this.renderer = renderer;
            this.windowMode = windowMode;
            framed = new osu.Framework.Timing.FramedClock(clock);
        }

        protected override osu.Framework.Timing.IFrameBasedClock SceneGraphClock => framed;

        public override IEnumerable<string> UserStoragePaths => new[] { "./headless/" };

        public override bool OpenFileExternally(string filename) => true;

        public override bool PresentFileExternally(string filename) => true;

        public override void OpenUrlExternally(string url) { }

        protected override Clipboard CreateClipboard() => new HeadlessClipboard();

        public ScriptedInputHandler? Input { get; set; }

        // No input from the OS: the cursor of the OS must not hover or press anything in the hosted screen. A scripted run has one handler of its own.
        protected override IEnumerable<InputHandler> CreateAvailableInputHandlers() => Input != null ? new InputHandler[] { Input } : Array.Empty<InputHandler>();

        /// <summary>
        /// The window is hidden and has no mouse over it, so the SDL window says "cursor not in window", which makes the framework ignore presses and scrolls and
        /// hover nothing; and its focus is false, which lazer reads through <c>GameHost.IsActive</c> (the pause overlay's loop is muted while the window is inactive).
        /// A scripted run says: cursor in window, window active, as when the user plays.
        /// </summary>
        private void pretendMouseAndFocus()
        {
            if (Input == null || Window == null) return;

            for (Type? t = Window.GetType(); t != null; t = t.BaseType)
            {
                var cursor = t.GetField("cursorInWindow", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);

                if (cursor?.GetValue(Window) is osu.Framework.Bindables.Bindable<bool> b)
                {
                    b.Value = true;
                    break;
                }
            }

            if (IsActive is osu.Framework.Bindables.Bindable<bool> active)
                active.Value = true;
        }

        internal static string NativeRenderer => OperatingSystem.IsMacOS() ? "metal" : OperatingSystem.IsLinux() ? "gl" : "d3d11";

        protected override IWindow CreateWindow(GraphicsSurfaceType preferredSurface)
        {
            // The framework's per-platform hosts use internal SDL3 window classes.
            string platform = OperatingSystem.IsMacOS() ? "MacOS" : OperatingSystem.IsLinux() ? "Linux" : "Windows";
            string typeName = $"osu.Framework.Platform.{platform}.SDL3{platform}Window";
            var type = typeof(GameHost).Assembly.GetType(typeName, throwOnError: true)!;
            object[] args = OperatingSystem.IsLinux()
                ? new object[] { preferredSurface, "lazer-oracle ui-shot", false }
                : new object[] { preferredSurface, "lazer-oracle ui-shot" };
            var window = (IWindow)Activator.CreateInstance(type, args)!;
            if (windowMode == "hidden" && !OperatingSystem.IsWindows())
            {
                // SDL3Window.OnDraw normally reveals even an initially hidden window on the
                // first swap. Keep it hidden from creation on these hosts.
                var baseType = typeof(GameHost).Assembly.GetType("osu.Framework.Platform.SDL3.SDL3Window", true)!;
                var first = baseType.GetField("firstDraw", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)
                            ?? throw new MissingFieldException(baseType.Name, "firstDraw");
                first.SetValue(window, false);
                hiddenDone = true;
            }
            return window;
        }

        protected override void ChooseAndSetupRenderer()
        {
            switch (renderer)
            {
                case "d3d11":
                    SetupRendererAndWindow("veldrid", GraphicsSurfaceType.Direct3D11);
                    RendererDescription = "Veldrid/Direct3D11";
                    break;

                case "metal":
                    if (!OperatingSystem.IsMacOS())
                        throw new PlatformNotSupportedException("ui-tree: Metal requires macOS");
                    SetupRendererAndWindow("veldrid", GraphicsSurfaceType.Metal);
                    RendererDescription = "Veldrid/Metal";
                    break;

                case "vulkan":
                    SetupRendererAndWindow("veldrid", GraphicsSurfaceType.Vulkan);
                    RendererDescription = "Veldrid/Vulkan";
                    break;

                case "gl":
                    SetupRendererAndWindow("gl", GraphicsSurfaceType.OpenGL);
                    RendererDescription = "OpenGL";
                    break;

                default:
                    throw new ArgumentException($"ui-tree: unknown renderer {renderer}. Renderers: d3d11, metal, vulkan, gl.");
            }

            // SDL3Window.initialiseWindowingAfterCreation can write the initial 1366x768
            // size back into the config under Xvfb. Restore the requested capture size.
            if (OperatingSystem.IsLinux())
                Config.SetValue(FrameworkSetting.WindowedSize, size);
        }

        protected override void SetupConfig(IDictionary<FrameworkSetting, object> defaultOverrides)
        {
            defaultOverrides[FrameworkSetting.AudioDevice] = "No sound";
            defaultOverrides[FrameworkSetting.WindowedSize] = size;
            defaultOverrides[FrameworkSetting.WindowMode] = osu.Framework.Configuration.WindowMode.Windowed;
            defaultOverrides[FrameworkSetting.FrameSync] = FrameSync.Unlimited;
            defaultOverrides[FrameworkSetting.ExecutionMode] = ExecutionMode.SingleThread;
            defaultOverrides[FrameworkSetting.Renderer] = RendererType.Automatic;
            base.SetupConfig(defaultOverrides);
        }

        protected override void SetupForRun()
        {
            base.SetupForRun();

            var prop = typeof(osu.Framework.Development.DebugUtils).GetProperty("RealtimeClock", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)
                       ?? throw new InvalidOperationException("osu-framework has no DebugUtils.RealtimeClock any more");
            prop.SetValue(null, clock);

            MaximumUpdateHz = MaximumInactiveHz = 0;
            MaximumDrawHz = 0;
        }

        private bool hiddenDone;

        protected override void UpdateFrame()
        {
            if (!Frozen) clock.Advance(stepMs);
            framed.ProcessFrame();
            UpdateFrames++;
            pretendMouseAndFocus();
            OnStep?.Invoke(stepMs);
            base.UpdateFrame();
        }

        protected override void DrawFrame()
        {
            base.DrawFrame();

            // "hidden": the window is shown by the framework after its first drawn frame; hide it again right away
            if (!hiddenDone && windowMode == "hidden" && UpdateFrames > 0 && Window != null)
            {
                hiddenDone = true;
                Window.Hide();
            }
        }

        /// <summary>Asks for a PNG of the frame that is drawn from the tree of the current update frame. Call from inside the update frame.</summary>
        public void RequestCapture(string path)
        {
            if (pending != null)
                throw new InvalidOperationException("ui-shot: a capture is still pending");

            pending = (path, UpdateFrames);
        }

        protected override void Swap()
        {
            if (pending is { } p)
            {
                pending = null;

                try
                {
                    if (p.updateFrame != UpdateFrames)
                        throw new InvalidOperationException($"the frame drawn is not the frame dumped (dumped at update frame {p.updateFrame}, now {UpdateFrames})");

                    // IRenderer.TakeScreenshot is protected internal: the same call GameHost.TakeScreenshotAsync makes, on the draw thread, before the swap
                    var m = Renderer.GetType().GetMethod("TakeScreenshot", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.Instance)
                            ?? throw new InvalidOperationException("renderer has no TakeScreenshot");

                    using var image = (Image<Rgba32>)m.Invoke(Renderer, null)!;
                    LastWindowSize = new Size(image.Width, image.Height);

                    // the back buffer has an undefined alpha channel: the file is opaque
                    image.ProcessPixelRows(rows =>
                    {
                        for (int y = 0; y < rows.Height; y++)
                        {
                            var row = rows.GetRowSpan(y);
                            for (int x = 0; x < row.Length; x++) row[x].A = 255;
                        }
                    });

                    string? dir = Path.GetDirectoryName(p.path);
                    if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                    image.SaveAsPng(p.path);
                    Captured.Add(p.path);
                }
                catch (Exception e)
                {
                    CaptureError ??= e.ToString();
                }
            }

            base.Swap();
        }
    }
}
