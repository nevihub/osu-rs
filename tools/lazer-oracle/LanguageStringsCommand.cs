using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Resources;
using System.Text;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Game.Extensions;
using osu.Game.Localisation;

namespace LazerOracle
{
    /// <summary>
    /// <c>language-strings --keys keys.txt -o out.json</c>: lazer's own translated strings for the lookups in
    /// <c>keys.txt</c> (<c>lookup&lt;TAB&gt;english fallback</c> per line, made by
    /// <c>scripts/make_language_keys.py</c> from the <c>*Strings.cs</c> files), in every language of the
    /// <see cref="Language"/> enum (the settings panel's language dropdown list, with its descriptions and the
    /// bindable's default). Each value is what lazers <see cref="ResourceManagerLocalisationStore"/> returns for
    /// that culture, or <c>null</c> when it returns nothing (the caller then falls back to the English string, as
    /// lazer does per string; the English culture itself always resolves to the fallback).
    ///
    /// The oracle is built with invariant globalization, in which <c>new CultureInfo("de")</c> is the invariant
    /// culture and lazers store cannot address a satellite. Run it the way the string-compare stage of
    /// <c>make-golden.ps1</c> does (a runtimeconfig with globalization on, satellites next to
    /// <c>osu.Game.Resources.dll</c>) and the store answers directly (<c>"method": "store"</c>); otherwise the
    /// same <see cref="ResourceManager"/> lookup is read from the culture's satellite assembly in the
    /// ppy.osu.Game.Resources package (<c>"method": "satellite"</c>), which is the file the store's
    /// <c>GetString(key, culture)</c> would probe. Either way the JSON values are lazers shipped strings.
    /// </summary>
    public static class LanguageStringsCommand
    {
        public static void Run(string keysFile, string outPath)
        {
            var languages = Enum.GetValues<Language>().Select(lang => new
            {
                Index = (int)lang,
                Code = lang.ToString(),
                Culture = lang.ToCultureCode(),
                Description = lang.GetType().GetField(lang.ToString())!.GetCustomAttribute<DescriptionAttribute>()!.Description,
            }).ToList();

            string defaultLanguage = new Bindable<Language>().Value.ToString();

            var rows = new List<(string Lookup, string English)>();
            foreach (string line in File.ReadAllLines(keysFile, Encoding.UTF8))
            {
                if (string.IsNullOrWhiteSpace(line) || line.StartsWith('#'))
                    continue;
                int tab = line.IndexOf('\t');
                if (tab < 0)
                    throw new ArgumentException($"keys file line has no tab: {line}");
                rows.Add((line[..tab], line[(tab + 1)..]));
            }

            bool cultureWorks;
            try
            {
                cultureWorks = string.Equals(new CultureInfo("de").Name, "de", StringComparison.OrdinalIgnoreCase);
            }
            catch (CultureNotFoundException)
            {
                cultureWorks = false; // globalization-invariant mode: only the invariant culture exists
            }
            string method = cultureWorks ? "store" : "satellite";

            var values = new Dictionary<string, string?[]>();
            foreach (var lang in languages)
            {
                if (lang.Culture == "en")
                {
                    values[lang.Culture] = rows.Select(_ => (string?)null).ToArray();
                    continue;
                }

                if (cultureWorks)
                {
                    var store = new ResourceManagerLocalisationStore(lang.Culture);
                    values[lang.Culture] = rows.Select(r => store.Get(r.Lookup)).ToArray();
                }
                else
                {
                    values[lang.Culture] = readSatellite(lang.Culture, rows);
                }
            }

            string version = typeof(osu.Game.OsuGame).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "";

            using var buffer = new MemoryStream();
            using (var w = new Utf8JsonWriter(buffer))
            {
                w.WriteStartObject();
                w.WriteNumber("schema", 1);
                w.WriteString("lazer_version", version);
                w.WriteString("method", method);
                w.WriteString("default_language", defaultLanguage);
                w.WriteNumber("default_index", languages.FindIndex(l => l.Code == defaultLanguage));
                w.WritePropertyName("languages");
                w.WriteStartArray();
                foreach (var lang in languages)
                {
                    w.WriteStartObject();
                    w.WriteNumber("index", lang.Index);
                    w.WriteString("code", lang.Code);
                    w.WriteString("culture", lang.Culture);
                    w.WriteString("description", lang.Description);
                    w.WriteEndObject();
                }
                w.WriteEndArray();
                w.WritePropertyName("strings");
                w.WriteStartArray();
                for (int i = 0; i < rows.Count; i++)
                {
                    w.WriteStartObject();
                    w.WriteString("lookup", rows[i].Lookup);
                    w.WriteString("english", rows[i].English);
                    w.WritePropertyName("values");
                    w.WriteStartObject();
                    foreach (var lang in languages)
                    {
                        string? v = values[lang.Culture][i];
                        if (v == null)
                            w.WriteNull(lang.Culture);
                        else
                            w.WriteString(lang.Culture, v);
                    }
                    w.WriteEndObject();
                    w.WriteEndObject();
                }
                w.WriteEndArray();
                w.WriteEndObject();
            }

            string? dir = Path.GetDirectoryName(Path.GetFullPath(outPath));
            if (!string.IsNullOrEmpty(dir))
                Directory.CreateDirectory(dir!);
            File.WriteAllBytes(outPath, buffer.ToArray());
        }

        /// <summary>
        /// <c>language-panel &lt;culture&gt; -o out.json</c>: the <c>ui-tree settings</c> capture with the thread
        /// culture set to <paramref name="culture"/> first (the headless host's localisation manager then starts
        /// in that culture, as a game on a system with that locale would), so the panel draws its strings in
        /// that language. Needs globalization on (see <see cref="Run"/>) and the culture's satellite next to
        /// <c>osu.Game.Resources.dll</c>. Everything else is lazers own settings target, unchanged.
        /// </summary>
        public static void RunPanel(string culture, string outPath)
        {
            var ci = CultureInfo.GetCultureInfo(culture);
            System.Threading.Thread.CurrentThread.CurrentCulture = ci;
            System.Threading.Thread.CurrentThread.CurrentUICulture = ci;
            CultureInfo.DefaultThreadCurrentCulture = ci;
            CultureInfo.DefaultThreadCurrentUICulture = ci;
            UiTreeCommand.Run("settings", null, new System.Drawing.Size(1920, 1080), new[] { 3000.0 }, 4, 1000, true, "argon", outPath);
        }

        private static string?[] readSatellite(string culture, List<(string Lookup, string English)> rows)
        {
            string folder = culture == "zh-tw" ? "zh-Hant" : culture;
            string? file = findSatellite(folder) ?? findSatellite(culture);
            if (file == null)
                return rows.Select(_ => (string?)null).ToArray();

            var asm = Assembly.LoadFrom(file);
            if (Environment.GetEnvironmentVariable("ORACLE_DEBUG") != null)
                Console.Error.WriteLine($"[language-strings] {culture}: {file} names={asm.GetManifestResourceNames().Length} first={string.Join(",", asm.GetManifestResourceNames().Take(3))}");
            // ResourceManager.GetString constructs CultureInfos (which throws in globalization-invariant
            // mode), so read the satellite's manifest streams directly: the same key/value pairs the store's
            // GetString(key, culture) would return for this culture's resource set.
            var sets = new Dictionary<string, Dictionary<string, string>>();
            foreach (string name in asm.GetManifestResourceNames())
            {
                if (!name.EndsWith(".resources", StringComparison.Ordinal))
                    continue;
                var set = new Dictionary<string, string>();
                using Stream? stream = asm.GetManifestResourceStream(name);
                if (stream != null)
                {
                    using var reader = new ResourceReader(stream);
                    foreach (System.Collections.DictionaryEntry entry in reader)
                    {
                        if (entry.Value is string s)
                            set[(string)entry.Key] = s;
                    }
                }
                // satellite manifest names carry the culture infix: "...GeneralSettings.de.resources"
                string baseName = name[..^".resources".Length];
                if (baseName.EndsWith("." + folder, StringComparison.OrdinalIgnoreCase))
                    baseName = baseName[..^(folder.Length + 1)];
                sets[baseName] = set;
            }
            string?[] result = new string?[rows.Count];
            for (int i = 0; i < rows.Count; i++)
            {
                string lookup = rows[i].Lookup;
                int colon = lookup.IndexOf(':');
                string ns = lookup[..colon];
                string key = lookup[(colon + 1)..];
                result[i] = sets.TryGetValue(ns, out var set) && set.TryGetValue(key, out string? v) ? v : null;
            }
            return result;
        }

        private static string? findSatellite(string folder)
        {
            foreach (string root in satelliteRoots())
            {
                if (!Directory.Exists(root))
                    continue;
                string? dir = Directory.GetDirectories(root).FirstOrDefault(d =>
                    string.Equals(Path.GetFileName(d), folder, StringComparison.OrdinalIgnoreCase));
                string candidate = Path.Combine(dir ?? Path.Combine(root, folder), "osu.Game.Resources.resources.dll");
                if (File.Exists(candidate))
                    return candidate;
            }
            return null;
        }

        private static IEnumerable<string> satelliteRoots()
        {
            string? env = Environment.GetEnvironmentVariable("ORACLE_RESOURCES_DIR");
            if (!string.IsNullOrEmpty(env))
                yield return env!;
            yield return AppContext.BaseDirectory;
            string nuget = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".nuget", "packages", "ppy.osu.game.resources");
            if (Directory.Exists(nuget))
            {
                foreach (string version in Directory.GetDirectories(nuget).OrderByDescending(d => d, StringComparer.Ordinal))
                    yield return Path.Combine(version, "lib", "net8.0");
            }
        }
    }
}
