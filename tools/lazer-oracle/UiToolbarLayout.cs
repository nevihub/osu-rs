using System;
using HarmonyLib;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Utils;
using osu.Game.Configuration;
using osu.Game.Graphics;
using osu.Game.Graphics.Containers;
using osu.Game.Overlays;
using osu.Game.Overlays.Toolbar;
using osuTK.Graphics;

namespace LazerOracle
{
    /// <summary>
    /// <c>ui-tree toolbar</c>: the parts of lazer's <c>OsuGame</c> that place the toolbar and the settings overlay, with lazer's own Toolbar, MainMenu and the
    /// oracle's settings panel in them: ScreenOffsetContainer (> ScreenContainer > screen stack), overlayOffsetContainer (> overlays), topMostOverlayContent (> Toolbar).
    /// lazer: OsuGame.cs (the AddRange of the layout, UpdateAfterChildren, adjustGlobalScreenOffset, updateBlockingOverlayFade).
    /// shortcut: IOverlayManager is internal to osu.Game, so the settings panel is not registered as a blocking overlay; this layout does what
    /// OsuGame.updateBlockingOverlayFade does (ScreenContainer.FadeColour Gray 0.5, 500 ms OutQuint) when the panel's State changes.
    /// </summary>
    public partial class OracleToolbarLayout : Container
    {
        public const float SIDE_OVERLAY_OFFSET_RATIO = 0.05f;

        public Container ScreenOffsetContainer = null!;
        public Container ScreenContainer = null!;
        public Container OverlayOffsetContainer = null!;
        public Container OverlayContent = null!;
        public Container TopMost = null!;
        public readonly Toolbar Toolbar;
        public readonly OracleSettingsPanel Settings;
        private float horizontalOffsetAdjust;

        public OracleToolbarLayout(Drawable screens, OracleSettingsPanel settings, Toolbar toolbar, Drawable[] floating)
        {
            RelativeSizeAxes = Axes.Both;
            Settings = settings;
            Toolbar = toolbar;
            AddRange(new Drawable[]
            {
                ScreenOffsetContainer = new Container
                {
                    RelativeSizeAxes = Axes.Both,
                    Child = ScreenContainer = new ScalingContainer(ScalingMode.ExcludeOverlays)
                    {
                        RelativeSizeAxes = Axes.Both,
                        Anchor = Anchor.Centre,
                        Origin = Anchor.Centre,
                        Child = screens,
                    },
                },
                OverlayOffsetContainer = new Container
                {
                    RelativeSizeAxes = Axes.Both,
                    Children = new Drawable[]
                    {
                        OverlayContent = new Container { RelativeSizeAxes = Axes.Both },
                        new Container { RelativeSizeAxes = Axes.Both, Child = settings },
                        new Container { RelativeSizeAxes = Axes.Both, Children = floating },
                    }
                },
                TopMost = new Container { RelativeSizeAxes = Axes.Both, Child = toolbar },
            });
        }

        protected override void LoadComplete()
        {
            base.LoadComplete();
            Settings.State.BindValueChanged(s => ScreenContainer.FadeColour(s.NewValue == Visibility.Visible ? OsuColour.Gray(0.5f) : Color4.White, 500, Easing.OutQuint));
        }

        protected override void UpdateAfterChildren()
        {
            base.UpdateAfterChildren();
            float toolbarOffset = Toolbar.Position.Y + Toolbar.DrawHeight;
            ScreenOffsetContainer.Padding = new MarginPadding { Top = toolbarOffset };
            OverlayOffsetContainer.Padding = new MarginPadding { Top = toolbarOffset };

            float adjust = 0f;
            if (Settings.IsLoaded && Settings.State.Value == Visibility.Visible)
                adjust += SettingsPanel.WIDTH * SIDE_OVERLAY_OFFSET_RATIO;
            horizontalOffsetAdjust = (float)Interpolation.DampContinuously(horizontalOffsetAdjust, adjust, 100, Time.Elapsed);
            if (adjust == 0 && Math.Abs(horizontalOffsetAdjust) < 0.2f)
                horizontalOffsetAdjust = 0;
            ScreenOffsetContainer.X = horizontalOffsetAdjust;
            OverlayContent.X = horizontalOffsetAdjust * 1.2f;
        }
    }

    /// <summary>
    /// The toolbar clock reads DateTimeOffset.Now (and flips at wall-clock seconds), so a dump would depend on the wall clock. The clock displays are
    /// pinned: the time of day is TIME plus the game clock's whole seconds, refreshed (as ClockDisplay.Update does, once per change of the second) from
    /// the game clock. LoadComplete's first UpdateDisplay gets TIME.
    /// </summary>
    public static class ToolbarClockPin
    {
        public static readonly DateTimeOffset TIME = new DateTimeOffset(2026, 12, 4, 15, 42, 17, TimeSpan.Zero);
        private static bool installed;
        [ThreadStatic] private static bool fromUpdate;

        public static void Install()
        {
            if (installed) return;
            installed = true;
            var harmony = new Harmony("lazer-oracle.toolbar-clock");
            const System.Reflection.BindingFlags any = System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.DeclaredOnly;
            var pin = new HarmonyMethod(typeof(ToolbarClockPin).GetMethod(nameof(PinNow), System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic)!);
            foreach (var t in new[] { typeof(DigitalClockDisplay), typeof(AnalogClockDisplay) })
                harmony.Patch(t.GetMethod("UpdateDisplay", any)!, pin);
            harmony.Patch(typeof(ClockDisplay).GetMethod("Update", any)!, new HarmonyMethod(typeof(ToolbarClockPin).GetMethod(nameof(UpdatePrefix), System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic)!));
        }

        private static void PinNow(ref DateTimeOffset now)
        {
            if (!fromUpdate) now = TIME;
        }

        private static bool UpdatePrefix(ClockDisplay __instance, ref int? ___lastSecond)
        {
            var now = TIME.AddSeconds((long)(__instance.Clock.CurrentTime / 1000));
            if (now.Second != ___lastSecond)
            {
                ___lastSecond = now.Second;
                fromUpdate = true;
                try { typeof(ClockDisplay).GetMethod("UpdateDisplay", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public)!.Invoke(__instance, new object[] { now }); }
                finally { fromUpdate = false; }
            }

            return false;
        }
    }
}
