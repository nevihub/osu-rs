using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Configuration;
using osu.Framework.Localisation;
using osu.Framework.Platform;
using osu.Game.Beatmaps;

namespace LazerOracle
{
    /// <summary>
    /// <c>metadata-language -o out.json</c>: how song select displays a beatmap's title and artist, from
    /// lazer's own objects. Each case builds a real <see cref="BeatmapMetadata"/>, wraps its fields in a
    /// <see cref="RomanisableString"/> exactly as song select does
    /// (<c>new RomanisableString(metadata.TitleUnicode, metadata.Title)</c>, PanelBeatmapSet.cs), and reads
    /// the display string through a real <see cref="LocalisationManager"/>'s localised bindable string -
    /// the same object SpriteText binds its Text to - while the real
    /// <see cref="FrameworkSetting.ShowUnicode"/> config bindable is toggled off, on, off. No display value
    /// is computed here; every string in the output is read back from those objects. The config lives in a
    /// temporary folder; nothing touches user data and no window or audio is created. No locale store is
    /// added: a RomanisableString's value depends only on the parameters' unicode preference.
    /// </summary>
    public static class MetadataLanguageCommand
    {
        // (name, title, titleUnicode, artist, artistUnicode); null and "" are kept distinct on purpose.
        private static readonly (string Name, string? Title, string? TitleUnicode, string? Artist, string? ArtistUnicode)[] cases =
        {
            ("distinct-both", "Asayake", "朝焼け", "Yuunagi", "夕凪"),
            ("title-only", "Asayake", "朝焼け", "Same Artist", "Same Artist"),
            ("artist-only", "Same Title", "Same Title", "Yuunagi", "夕凪"),
            ("missing-original-null", "Asayake", null, "Yuunagi", null),
            ("missing-original-empty", "Asayake", "", "Yuunagi", ""),
            ("equal", "Same Title", "Same Title", "Same Artist", "Same Artist"),
            ("missing-romanised-null", null, "朝焼け", null, "夕凪"),
            ("missing-romanised-empty", "", "朝焼け", "", "夕凪"),
        };

        public static void Run(string outPath)
        {
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-metadata-language-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);

            FrameworkConfigManager? config = null;
            LocalisationManager? manager = null;
            try
            {
                config = new FrameworkConfigManager(new NativeStorage(dir));
                manager = new LocalisationManager(config);

                bool defaultShowUnicode = config.GetBindable<bool>(FrameworkSetting.ShowUnicode).Value;

                var lines = new List<string>();
                foreach (var c in cases)
                {
                    var metadata = new BeatmapMetadata
                    {
                        Title = c.Title!,
                        TitleUnicode = c.TitleUnicode!,
                        Artist = c.Artist!,
                        ArtistUnicode = c.ArtistUnicode!,
                    };

                    // lazer: PanelBeatmapSet.PrepareForUse (titleText.Text / artistText.Text).
                    var titleRomanisable = new RomanisableString(metadata.TitleUnicode, metadata.Title);
                    var artistRomanisable = new RomanisableString(metadata.ArtistUnicode, metadata.Artist);
                    var titleText = manager.GetLocalisedBindableString(titleRomanisable);
                    var artistText = manager.GetLocalisedBindableString(artistRomanisable);

                    var states = new List<(bool ShowUnicode, string Title, string Artist)>();
                    foreach (bool showUnicode in new[] { false, true, false })
                    {
                        config.SetValue(FrameworkSetting.ShowUnicode, showUnicode);
                        states.Add((showUnicode, titleText.Value, artistText.Value));
                    }

                    lines.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("name", c.Name);

                        w.WritePropertyName("input");
                        w.WriteStartObject();
                        WriteNullable(w, "title", metadata.Title);
                        WriteNullable(w, "title_unicode", metadata.TitleUnicode);
                        WriteNullable(w, "artist", metadata.Artist);
                        WriteNullable(w, "artist_unicode", metadata.ArtistUnicode);
                        w.WriteEndObject();

                        WriteRomanisable(w, "title_romanisable", titleRomanisable);
                        WriteRomanisable(w, "artist_romanisable", artistRomanisable);

                        w.WritePropertyName("states");
                        w.WriteStartArray();
                        foreach (var s in states)
                        {
                            w.WriteStartObject();
                            w.WriteBoolean("show_unicode", s.ShowUnicode);
                            w.WriteString("title", s.Title);
                            w.WriteString("artist", s.Artist);
                            w.WriteEndObject();
                        }
                        w.WriteEndArray();
                        w.WriteEndObject();
                    }));
                }

                string version = typeof(osu.Game.OsuGame).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "";

                JsonOut.WriteFile(outPath, new[]
                {
                    ("schema", "1"),
                    ("lazer_version", JsonSerializer.Serialize(version)),
                    ("default_show_unicode", defaultShowUnicode ? "true" : "false"),
                }, "cases", lines);
            }
            finally
            {
                manager?.Dispose();
                config?.Dispose();
                try { Directory.Delete(dir, true); } catch { }
            }
        }

        private static void WriteNullable(Utf8JsonWriter w, string name, string? value)
        {
            if (value == null)
                w.WriteNull(name);
            else
                w.WriteString(name, value);
        }

        private static void WriteRomanisable(Utf8JsonWriter w, string name, RomanisableString value)
        {
            w.WritePropertyName(name);
            w.WriteStartObject();
            WriteNullable(w, "original", value.Original);
            WriteNullable(w, "romanised", value.Romanised);
            w.WriteEndObject();
        }
    }
}
