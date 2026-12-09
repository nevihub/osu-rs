using System;
using osu.Framework.Graphics;
using osu.Game.Configuration;
using osu.Game.Graphics.Cursor;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `menu-cursor` target's half of UiGame (the rest is in UiTreeCommand.cs): lazer's MenuCursorContainer
        // alone, as OsuGameBase's GlobalCursorDisplay hosts it in the game, driven by a mouse script.
        // ORACLE_MENU_CURSOR_SIZE sets OsuSetting.MenuCursorSize (default 1.5), ORACLE_CURSOR_ROTATION=off turns
        // OsuSetting.CursorRotation off.
        private partial class UiGame
        {
            internal void SetupMenuCursorTarget()
            {
                float size = float.Parse(Environment.GetEnvironmentVariable("ORACLE_MENU_CURSOR_SIZE") ?? "1.5", System.Globalization.CultureInfo.InvariantCulture);
                bool rotate = !string.Equals(Environment.GetEnvironmentVariable("ORACLE_CURSOR_ROTATION"), "off", StringComparison.OrdinalIgnoreCase);
                LocalConfig.SetValue(OsuSetting.MenuCursorSize, size);
                LocalConfig.SetValue(OsuSetting.CursorRotation, rotate);
                var cursor = new MenuCursorContainer { RelativeSizeAxes = Axes.Both };
                Add(cursor);
                root = cursor;
                ready = () => cursor.LoadState >= LoadState.Loaded && settled(cursor);
                onStart = () => SeedFrameworkRng(20261204);
                RootDescription = $"MenuCursorContainer alone (MenuCursorSize {size}, CursorRotation {(rotate ? "on" : "off")}); drive it with a mouse script";
            }
        }
    }
}
