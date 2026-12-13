using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Extensions;
using osu.Framework.Input;
using osu.Framework.Input.Bindings;
using osu.Framework.Platform;
using osu.Game;
using osu.Game.Configuration;
using osu.Game.Input.Bindings;
using osu.Game.Localisation;
using osu.Game.Rulesets.Osu;

namespace LazerOracle
{
    /// <summary>
    /// <c>settings-b -o out.json</c>: the second half of the settings overlay (Screenshot format to Keyboard bindings in
    /// <c>docs/PORT-CHECKLIST.md</c>) as lazer defines it: for every row its panel caption, its control kind, the config key behind it,
    /// lazer's default (through <c>OsuConfigManager</c> / <c>FrameworkConfigManager</c> on an empty temp storage, with
    /// <c>OsuGame.GetFrameworkConfigDefaults</c> applied to the framework manager, as a real game start does), the range of a slider or
    /// the item texts and default index of a dropdown, and the default key bindings of the key configuration panel
    /// (<c>GlobalActionContainer.GetDefaultBindingsFor</c> and the osu! ruleset's defaults, in the panel's sections and order).
    /// Rows osu-rs deliberately does not build (Maintenance, Quick Actions, the installation folder button) are listed with control
    /// <c>buttons</c>: their texts are lazer's own localisation strings, the mapping is the one in lazer's section classes.
    /// </summary>
    public static class SettingsBCommand
    {
        private static string describe(object enumValue)
        {
            var m = typeof(ExtensionMethods).GetMethod("GetLocalisableDescription")!;
            object? text = m.MakeGenericMethod(enumValue.GetType()).Invoke(null, new[] { enumValue });
            return text?.ToString() ?? enumValue.ToString()!;
        }

        private static double numProp(object bindable, string name) => Convert.ToDouble(bindable.GetType().GetProperty(name)!.GetValue(bindable));

        public static void Run(string outPath)
        {
            string root = Path.Combine(Path.GetTempPath(), "lazer-oracle-settings-b-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            try
            {
                var osu = new OsuConfigManager(new DesktopStorage(Path.Combine(root, "osu"), null));

                // lazer: OsuGame.GetFrameworkConfigDefaults (the game start's overrides of the framework defaults: volumes 0.6, experimental WASAPI on).
                var game = RuntimeHelpers.GetUninitializedObject(typeof(OsuGame));
                var overrides = (IDictionary<FrameworkSetting, object>)typeof(OsuGame)
                    .GetMethod("GetFrameworkConfigDefaults", BindingFlags.NonPublic | BindingFlags.Instance)!
                    .Invoke(game, null)!;
                var framework = new FrameworkConfigManager(new DesktopStorage(Path.Combine(root, "fw"), null), overrides);

                var lines = new List<string>();

                void checkbox(string id, string caption, string configKey, bool value, string? hint = null)
                    => lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("id", id);
                        w.WriteString("caption", caption);
                        w.WriteString("control", "checkbox");
                        w.WriteString("config_key", configKey);
                        w.WriteBoolean("default", value);
                        if (hint != null) w.WriteString("hint", hint);
                        w.WriteEndObject();
                    }));

                void slider(string id, string caption, string configKey, object bindable, string numberType)
                    => lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("id", id);
                        w.WriteString("caption", caption);
                        w.WriteString("control", "slider");
                        w.WriteString("config_key", configKey);
                        w.WriteString("number_type", numberType);
                        w.WritePropertyName("default");
                        object v = bindable.GetType().GetProperty("Value")!.GetValue(bindable)!;
                        if (v is float f) w.WriteNumberValue((double)f); else w.WriteNumberValue(Convert.ToDouble(v));
                        w.Double("min", numProp(bindable, "MinValue"));
                        w.Double("max", numProp(bindable, "MaxValue"));
                        w.Double("precision", numProp(bindable, "Precision"));
                        w.WriteEndObject();
                    }));

                void enumDropdown<T>(string id, string caption, string configKey, T value) where T : struct, Enum
                    => lines.Add(JsonOut.Compact(w =>
                    {
                        var values = Enum.GetValues<T>();
                        w.WriteStartObject();
                        w.WriteString("id", id);
                        w.WriteString("caption", caption);
                        w.WriteString("control", "dropdown-enum");
                        w.WriteString("config_key", configKey);
                        w.WriteString("default", value.ToString());
                        w.Int("default_index", Array.IndexOf(values, value));
                        w.WriteStartArray("items");
                        foreach (var v in values) w.WriteStringValue(describe(v));
                        w.WriteEndArray();
                        w.WriteStartArray("item_names");
                        foreach (var v in values) w.WriteStringValue(v.ToString());
                        w.WriteEndArray();
                        w.WriteEndObject();
                    }));

                void buttons(string id, string caption, params string[] texts)
                    => lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("id", id);
                        w.WriteString("caption", caption);
                        w.WriteString("control", "buttons");
                        w.WriteStartArray("items");
                        foreach (string t in texts) w.WriteStringValue(t);
                        w.WriteEndArray();
                        w.WriteEndObject();
                    }));

                // Screenshots (Graphics > Screenshots)
                enumDropdown("screenshot_format", GraphicsSettingsStrings.ScreenshotFormat.ToString(), "OsuSetting.ScreenshotFormat",
                    osu.GetBindable<ScreenshotFormat>(OsuSetting.ScreenshotFormat).Value);
                checkbox("screenshot_cursor", GraphicsSettingsStrings.ShowCursorInScreenshots.ToString(), "OsuSetting.ScreenshotCaptureMenuCursor",
                    osu.GetBindable<bool>(OsuSetting.ScreenshotCaptureMenuCursor).Value);

                // Audio > Devices: the output device dropdown holds "" (shown as "Default") first, then the host's device names
                // (AudioDevicesSettings.updateItems); the saved name is appended when it is not in the list. Headless there are no device
                // names to list, so the shape and the Default entry are what is dumped here.
                string audioDevice = framework.GetBindable<string>(FrameworkSetting.AudioDevice).Value;
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", "output_device");
                    w.WriteString("caption", AudioSettingsStrings.OutputDevice.ToString());
                    w.WriteString("control", "dropdown-string");
                    w.WriteString("config_key", "FrameworkSetting.AudioDevice");
                    w.WriteString("default", audioDevice);
                    w.WriteString("first_item", "");
                    w.WriteString("first_item_text", CommonStrings.Default.ToString());
                    w.Int("default_index", 0);
                    w.WriteEndObject();
                }));

                // LegacyAudioCheckbox: the box shows !UseExperimentalWasapi (AudioDevicesSettings.cs LegacyAudioCheckbox.LoadComplete).
                bool experimental = framework.GetBindable<bool>(FrameworkSetting.AudioUseExperimentalWasapi).Value;
                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", "legacy_audio");
                    w.WriteString("caption", AudioSettingsStrings.LegacyAudioLabel.ToString());
                    w.WriteString("control", "checkbox");
                    w.WriteString("config_key", "FrameworkSetting.AudioUseExperimentalWasapi (inverted)");
                    w.WriteBoolean("experimental_wasapi_default", experimental);
                    w.WriteBoolean("default", !experimental);
                    w.WriteString("hint", AudioSettingsStrings.LegacyAudioTooltip.ToString());
                    w.WriteEndObject();
                }));

                // Gameplay > Audio: hitsound stereo separation
                slider("positional", AudioSettingsStrings.PositionalLevel.ToString(), "OsuSetting.PositionalHitsoundsLevel",
                    osu.GetBindable<float>(OsuSetting.PositionalHitsoundsLevel), "float");

                // Audio > Volume: the three framework volumes (AudioManager's bindables bound to the config, defaults overridden by the game to 0.6)
                slider("master_volume", AudioSettingsStrings.MasterVolume.ToString(), "FrameworkSetting.VolumeUniversal",
                    framework.GetBindable<double>(FrameworkSetting.VolumeUniversal), "double");
                slider("inactive_volume", AudioSettingsStrings.MasterVolumeInactive.ToString(), "OsuSetting.VolumeInactive",
                    osu.GetBindable<double>(OsuSetting.VolumeInactive), "double");
                slider("music_volume", AudioSettingsStrings.MusicVolume.ToString(), "FrameworkSetting.VolumeMusic",
                    framework.GetBindable<double>(FrameworkSetting.VolumeMusic), "double");
                slider("effect_volume", AudioSettingsStrings.EffectVolume.ToString(), "FrameworkSetting.VolumeEffect",
                    framework.GetBindable<double>(FrameworkSetting.VolumeEffect), "double");
                slider("hitsound_volume", AudioSettingsStrings.HitsoundVolume.ToString(), "OsuSetting.HitsoundVolume",
                    osu.GetBindable<double>(OsuSetting.HitsoundVolume), "double");

                // Audio > Offset Adjustment
                slider("audio_offset", AudioSettingsStrings.AudioOffset.ToString(), "OsuSetting.AudioOffset",
                    osu.GetBindable<double>(OsuSetting.AudioOffset), "double");
                checkbox("auto_offset", AudioSettingsStrings.AdjustBeatmapOffsetAutomatically.ToString(), "OsuSetting.AutomaticallyAdjustBeatmapOffset",
                    osu.GetBindable<bool>(OsuSetting.AutomaticallyAdjustBeatmapOffset).Value,
                    AudioSettingsStrings.AdjustBeatmapOffsetAutomaticallyTooltip.ToString());

                // User Interface > Main Menu
                checkbox("menu_tips", UserInterfaceStrings.ShowMenuTips.ToString(), "OsuSetting.MenuTips",
                    osu.GetBindable<bool>(OsuSetting.MenuTips).Value);
                checkbox("menu_voice", UserInterfaceStrings.InterfaceVoices.ToString(), "OsuSetting.MenuVoice",
                    osu.GetBindable<bool>(OsuSetting.MenuVoice).Value);
                enumDropdown("seasonal", UserInterfaceStrings.SeasonalBackgrounds.ToString(), "OsuSetting.SeasonalBackgroundMode",
                    osu.GetBindable<SeasonalBackgroundMode>(OsuSetting.SeasonalBackgroundMode).Value);

                // User Interface > Song Select
                checkbox("show_converted", UserInterfaceStrings.ShowConvertedBeatmaps.ToString(), "OsuSetting.ShowConvertedBeatmaps",
                    osu.GetBindable<bool>(OsuSetting.ShowConvertedBeatmaps).Value);
                enumDropdown("random_algorithm", UserInterfaceStrings.RandomSelectionAlgorithm.ToString(), "OsuSetting.RandomSelectAlgorithm",
                    osu.GetBindable<RandomSelectAlgorithm>(OsuSetting.RandomSelectAlgorithm).Value);

                // General > Language: the metadata switch (FrameworkSetting.ShowUnicode)
                checkbox("show_unicode", GeneralSettingsStrings.PreferOriginalMetadataLanguage.ToString(), "FrameworkSetting.ShowUnicode",
                    framework.GetBindable<bool>(FrameworkSetting.ShowUnicode).Value);

                // General > Installation and Quick Actions, Maintenance: button rows (lazer's own section classes' texts, in order).
                buttons("installation", GeneralSettingsStrings.InstallationHeader.ToString(),
                    GeneralSettingsStrings.OpenOsuFolder.ToString(),
                    GeneralSettingsStrings.ChangeFolderLocation.ToString() + "...",
                    GeneralSettingsStrings.ChangeFolderLocationTooltip.ToString());
                buttons("quick_actions", GeneralSettingsStrings.QuickActionsHeader.ToString(),
                    GeneralSettingsStrings.RunSetupWizard.ToString() + "...",
                    GeneralSettingsStrings.LearnMoreAboutLazer.ToString(),
                    GeneralSettingsStrings.ReportIssue.ToString(),
                    GeneralSettingsStrings.ExportLogs.ToString());
                buttons("maintenance", MaintenanceSettingsStrings.MaintenanceSectionHeader.ToString(),
                    CommonStrings.General.ToString(),
                    DebugSettingsStrings.ImportFiles.ToString() + "...",
                    DebugSettingsStrings.RunLatencyCertifier.ToString() + "...",
                    CommonStrings.Beatmaps.ToString(),
                    MaintenanceSettingsStrings.DeleteAllBeatmaps.ToString(),
                    MaintenanceSettingsStrings.DeleteAllBeatmapVideos.ToString(),
                    MaintenanceSettingsStrings.ResetAllOffsets.ToString(),
                    MaintenanceSettingsStrings.RestoreAllHiddenDifficulties.ToString(),
                    MaintenanceSettingsStrings.RestoreAllRecentlyDeletedBeatmaps.ToString(),
                    CommonStrings.Skins.ToString(),
                    MaintenanceSettingsStrings.DeleteAllSkins.ToString(),
                    CommonStrings.Collections.ToString(),
                    MaintenanceSettingsStrings.DeleteAllCollections.ToString(),
                    CommonStrings.Scores.ToString(),
                    MaintenanceSettingsStrings.DeleteAllScores.ToString(),
                    CommonStrings.ModPresets.ToString(),
                    MaintenanceSettingsStrings.DeleteAllModPresets.ToString(),
                    MaintenanceSettingsStrings.RestoreAllRecentlyDeletedModPresets.ToString());

                // Key configuration (KeyBindingPanel): the default bindings per section/subsection, readable as the panel shows them.
                var provider = new ReadableKeyCombinationProvider();
                var keyLines = new List<string>();

                void keyRows(string section, string sub, IEnumerable<KeyBinding> bindings)
                {
                    foreach (var group in bindings.GroupBy(b => (Enum)b.Action!))
                    {
                        var readable = group.Select(b => provider.GetReadableString(b.KeyCombination)).Where(s => s.Length > 0).ToList();
                        keyLines.Add(JsonOut.Compact(w =>
                        {
                            w.WriteStartObject();
                            w.WriteString("section", section);
                            w.WriteString("subsection", sub);
                            w.WriteString("action", group.Key.ToString());
                            w.WriteString("name", describe(group.Key));
                            w.WriteStartArray("bindings");
                            foreach (string r in readable) w.WriteStringValue(r);
                            w.WriteEndArray();
                            w.WriteEndObject();
                        }));
                    }
                }

                keyRows(InputSettingsStrings.GlobalKeyBindingHeader.ToString(), CommonStrings.General.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.General));
                keyRows(InputSettingsStrings.GlobalKeyBindingHeader.ToString(), InputSettingsStrings.AudioSection.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.AudioControl));
                keyRows(InputSettingsStrings.GlobalKeyBindingHeader.ToString(), InputSettingsStrings.OverlaysSection.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.Overlays));
                keyRows(GameplaySettingsStrings.GameplaySectionHeader.ToString(), CommonStrings.General.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.InGame));
                keyRows(GameplaySettingsStrings.GameplaySectionHeader.ToString(), InputSettingsStrings.ReplaySection.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.Replay));

                var ruleset = new OsuRuleset();
                keyRows(ruleset.RulesetInfo.Name.ToString(), ruleset.GetVariantName(0).ToString(), ruleset.GetDefaultKeyBindings(0));

                keyRows(InputSettingsStrings.SongSelectSection.ToString(), CommonStrings.General.ToString(),
                    GlobalActionContainer.GetDefaultBindingsFor(GlobalActionCategory.SongSelect));

                var sb = new StringBuilder();
                sb.Append("{\n");
                sb.Append("  \"schema\": 1,\n");
                sb.Append("  \"lazer_version\": ").Append(JsonSerializer.Serialize(LoadedMap.LazerVersion)).Append(",\n");
                sb.Append("  \"settings\": [");
                for (int i = 0; i < lines.Count; i++) sb.Append(i == 0 ? "\n    " : ",\n    ").Append(lines[i]);
                sb.Append(lines.Count == 0 ? "],\n" : "\n  ],\n");
                sb.Append("  \"key_bindings\": [");
                for (int i = 0; i < keyLines.Count; i++) sb.Append(i == 0 ? "\n    " : ",\n    ").Append(keyLines[i]);
                sb.Append(keyLines.Count == 0 ? "]\n}\n" : "\n  ]\n}\n");

                string text = sb.ToString();
                using (JsonDocument.Parse(text)) { }

                string? dir = Path.GetDirectoryName(Path.GetFullPath(outPath));
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                File.WriteAllText(outPath, text, new UTF8Encoding(false));
                Console.WriteLine($"settings-b: {lines.Count} settings, {keyLines.Count} key rows -> {outPath}");
            }
            finally
            {
                try { Directory.Delete(root, true); } catch { }
            }
        }
    }
}
