using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using osu.Framework.Configuration;
using osu.Framework.Extensions;
using osu.Framework.Extensions.EnumExtensions;
using osu.Framework.Graphics.Video;
using osu.Framework.Input.Handlers.Mouse;
using osu.Framework.Platform;
using osu.Game.Configuration;
using osu.Game.Input;
using osu.Game.Localisation;
using osu.Game.Overlays.Mods.Input;

namespace LazerOracle
{
    /// <summary>
    /// <c>settings-a -o out.json</c>: the first half of the Settings overlay rows, as lazer's own config managers hold them
    /// (a fresh <see cref="OsuConfigManager"/> and <see cref="FrameworkConfigManager"/> over an empty temp storage, so every
    /// value is the default lazer sets in <c>InitialiseDefaults</c>). One line per control: the caption lazer's section shows,
    /// the control kind (checkbox, slider, dropdown or size), the default, the range and precision for a slider, and for a
    /// dropdown every option with the text lazer's dropdown shows for it (<see cref="ExtensionMethods.GetLocalisableDescription{T}"/>:
    /// the localisable description, else the <c>Description</c> attribute, else the enum name). High precision mouse and cursor
    /// sensitivity are the framework mouse handler's own bindables, the ones lazer's MouseSettings binds. Hardware acceleration
    /// is the VideoSettings check box: on unless the decoder bindable's default is <see cref="HardwareVideoDecoder.None"/>.
    /// The ids are osu-rs's settings-model keys, so its test can join on them.
    /// </summary>
    public static class SettingsACommand
    {
        public static void Run(string outPath)
        {
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-settings-a-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                var storage = new NativeStorage(dir);
                var osu = new OsuConfigManager(storage);
                var framework = new FrameworkConfigManager(storage);
                var mouse = new MouseHandler();

                var lines = new List<string>();

                string Bool(string id, string lazer, string caption, bool def) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "checkbox");
                    w.WriteBoolean("default", def);
                    w.WriteEndObject();
                });

                string Slider(string id, string lazer, string caption, string kind, double def, double min, double max, double precision) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "slider");
                    w.WriteString("number_kind", kind);
                    w.Double("default", def);
                    w.Double("min", min);
                    w.Double("max", max);
                    w.Double("precision", precision);
                    w.WriteEndObject();
                });

                string Dropdown<T>(string id, string lazer, string caption, T def) where T : struct, Enum => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "dropdown");
                    w.WriteString("default", def.ToString());
                    w.WriteStartArray("options");
                    foreach (var v in EnumExtensions.GetValuesInOrder<T>())
                    {
                        w.WriteStartObject();
                        w.WriteString("value", v.ToString());
                        w.WriteString("text", v.GetLocalisableDescription().ToString());
                        w.WriteEndObject();
                    }
                    w.WriteEndArray();
                    w.WriteEndObject();
                });

                string Size(string id, string lazer, string caption, System.Drawing.Size def) => JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("lazer", lazer);
                    w.WriteString("caption", caption);
                    w.WriteString("control", "size");
                    w.WriteStartArray("default");
                    w.WriteNumberValue(def.Width);
                    w.WriteNumberValue(def.Height);
                    w.WriteEndArray();
                    w.WriteEndObject();
                });

                bool osuBool(OsuSetting s) => osu.GetBindable<bool>(s).Default;
                double osuDouble(OsuSetting s) => osu.GetBindable<double>(s).Default;
                float osuFloat(OsuSetting s) => osu.GetBindable<float>(s).Default;

                // Graphics > Renderer: Show FPS
                lines.Add(Bool("show_fps", "OsuSetting.ShowFpsDisplay", GraphicsSettingsStrings.ShowFPS.ToString(), osuBool(OsuSetting.ShowFpsDisplay)));
                // Gameplay > Beatmap
                lines.Add(Bool("beatmap_skins", "OsuSetting.BeatmapSkins", SkinSettingsStrings.BeatmapSkins.ToString(), osuBool(OsuSetting.BeatmapSkins)));
                lines.Add(Bool("beatmap_colours", "OsuSetting.BeatmapColours", SkinSettingsStrings.BeatmapColours.ToString(), osuBool(OsuSetting.BeatmapColours)));
                lines.Add(Bool("beatmap_hitsounds", "OsuSetting.BeatmapHitsounds", SkinSettingsStrings.BeatmapHitsounds.ToString(), osuBool(OsuSetting.BeatmapHitsounds)));
                // User Interface > Song Select: Background blur (the check box that turns the blur on)
                lines.Add(Bool("song_select_blur", "OsuSetting.SongSelectBackgroundBlur", GameplaySettingsStrings.BackgroundBlur.ToString(), osuBool(OsuSetting.SongSelectBackgroundBlur)));
                // Gameplay > Background: Background blur (the gameplay slider of the same caption)
                {
                    var b = (osu.Framework.Bindables.BindableDouble)osu.GetBindable<double>(OsuSetting.BlurLevel);
                    lines.Add(Slider("blur", "OsuSetting.BlurLevel", GameplaySettingsStrings.BackgroundBlur.ToString(), "double", b.Default, b.MinValue, b.MaxValue, b.Precision));
                }
                // User Interface > Main Menu: Background source
                lines.Add(Dropdown("background_source", "OsuSetting.MenuBackgroundSource", UserInterfaceStrings.BackgroundSource.ToString(), osu.GetBindable<BackgroundSource>(OsuSetting.MenuBackgroundSource).Default));
                // Gameplay > Input: Disable Windows key during gameplay
                lines.Add(Bool("win_key", "OsuSetting.GameplayDisableWinKey", GameplaySettingsStrings.DisableWinKey.ToString(), osuBool(OsuSetting.GameplayDisableWinKey)));
                // Input > Mouse: Disable clicks during gameplay
                lines.Add(Bool("disable_buttons", "OsuSetting.MouseDisableButtons", MouseSettingsStrings.DisableClicksDuringGameplay.ToString(), osuBool(OsuSetting.MouseDisableButtons)));
                // Input > Mouse: Disable mouse wheel adjusting volume during gameplay
                lines.Add(Bool("mouse_disable_wheel", "OsuSetting.MouseDisableWheel", MouseSettingsStrings.DisableMouseWheelVolumeAdjust.ToString(), osuBool(OsuSetting.MouseDisableWheel)));
                // Input > Mouse: High precision mouse (the mouse handler's relative mode)
                lines.Add(Bool("raw_input", "MouseHandler.UseRelativeMode", MouseSettingsStrings.HighPrecisionMouse.ToString(), mouse.UseRelativeMode.Default));
                // Input > Mouse: Cursor sensitivity (the mouse handler's sensitivity; lazer disables the slider while high precision is off)
                lines.Add(Slider("sensitivity", "MouseHandler.Sensitivity", MouseSettingsStrings.CursorSensitivity.ToString(), "double", mouse.Sensitivity.Default, mouse.Sensitivity.MinValue, mouse.Sensitivity.MaxValue, mouse.Sensitivity.Precision));
                // Input > Mouse: Confine mouse cursor to window
                lines.Add(Dropdown("confine_mouse", "OsuSetting.ConfineMouseMode", MouseSettingsStrings.ConfineMouseMode.ToString(), osu.GetBindable<OsuConfineMouseMode>(OsuSetting.ConfineMouseMode).Default));
                // User Interface > General: Rotate cursor when dragging
                lines.Add(Bool("cursor_rotation", "OsuSetting.CursorRotation", UserInterfaceStrings.CursorRotation.ToString(), osuBool(OsuSetting.CursorRotation)));
                // User Interface > General: Menu cursor size
                {
                    var b = (osu.Framework.Bindables.BindableFloat)osu.GetBindable<float>(OsuSetting.MenuCursorSize);
                    lines.Add(Slider("menu_cursor_size", "OsuSetting.MenuCursorSize", UserInterfaceStrings.MenuCursorSize.ToString(), "float", b.Default, b.MinValue, b.MaxValue, b.Precision));
                }
                // User Interface > Song Select: Mod select hotkey style
                lines.Add(Dropdown("hotkey_style", "OsuSetting.ModSelectHotkeyStyle", UserInterfaceStrings.ModSelectHotkeyStyle.ToString(), osu.GetBindable<ModSelectHotkeyStyle>(OsuSetting.ModSelectHotkeyStyle).Default));
                // User Interface > Song Select: Automatically focus search text box in mod select
                lines.Add(Bool("mod_search_active", "OsuSetting.ModSelectTextSearchStartsActive", UserInterfaceStrings.ModSelectTextSearchStartsActive.ToString(), osuBool(OsuSetting.ModSelectTextSearchStartsActive)));
                // Graphics > Renderer: Frame limiter
                lines.Add(Dropdown("frame_limit", "FrameworkSetting.FrameSync", GraphicsSettingsStrings.FrameLimiter.ToString(), framework.GetBindable<FrameSync>(FrameworkSetting.FrameSync).Default));
                // Graphics > Video Playback: Use hardware acceleration (on unless the decoder default is None)
                {
                    var decoder = framework.GetBindable<HardwareVideoDecoder>(FrameworkSetting.HardwareVideoDecoder).Default;
                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("id", "hw_video");
                        w.WriteString("lazer", "FrameworkSetting.HardwareVideoDecoder");
                        w.WriteString("caption", GraphicsSettingsStrings.UseHardwareAcceleration.ToString());
                        w.WriteString("control", "checkbox");
                        w.WriteBoolean("default", decoder != HardwareVideoDecoder.None);
                        w.WriteString("decoder_default", decoder.ToString());
                        w.WriteEndObject();
                    }));
                }
                // Graphics > Layout: Screen mode
                lines.Add(Dropdown("window_mode", "FrameworkSetting.WindowMode", GraphicsSettingsStrings.ScreenMode.ToString(), framework.GetBindable<WindowMode>(FrameworkSetting.WindowMode).Default));
                // Graphics > Layout: Resolution (the windowed size, and the fullscreen size with its 9999 sentinel for "the display's own")
                {
                    var wdb = framework.GetBindable<System.Drawing.Size>(FrameworkSetting.WindowedSize).Default;
                    var fsb = framework.GetBindable<System.Drawing.Size>(FrameworkSetting.SizeFullscreen).Default;
                    lines.Add(Size("resolution_windowed", "FrameworkSetting.WindowedSize", GraphicsSettingsStrings.Resolution.ToString(), wdb));
                    lines.Add(Size("resolution_fullscreen", "FrameworkSetting.SizeFullscreen", GraphicsSettingsStrings.Resolution.ToString(), fsb));
                }

                var header = new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)) };
                JsonOut.WriteFile(outPath, header, "settings", lines);
                Console.WriteLine($"settings-a: {lines.Count} lines -> {outPath}");
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch { }
            }
        }
    }
}
