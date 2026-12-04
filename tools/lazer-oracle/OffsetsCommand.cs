using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Text.Json;
using Realms;

namespace LazerOracle
{
    /// <summary>
    /// <c>offsets</c>: exports every setting of the user's lazer that shifts timing: the global audio offset
    /// (<c>game.ini</c>), the platform offset's input (<c>framework.ini</c>), the per-beatmap user offset
    /// (<c>BeatmapInfo.UserSettings.Offset</c>, realm) and the per-set online offset (<c>BeatmapSetInfo.OnlineOffset</c>, realm).
    /// SAFETY: same pattern as <c>library-index</c>: client.realm is copied to a temp folder and only the copy is opened,
    /// dynamic and read-only. The ini files are only read, and only a fixed list of keys is looked at (game.ini also holds a login token).
    /// </summary>
    public static class OffsetsCommand
    {
        public static void Run(string? dataFolder, string outPath)
        {
            string data = dataFolder ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "osu");
            string source = Path.Combine(data, "client.realm");

            if (!File.Exists(source))
                throw new FileNotFoundException($"No lazer database at {source}");

            string temp = Path.Combine(Path.GetTempPath(), "lazer-oracle-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(temp);
            string copy = Path.Combine(temp, "client.realm");

            try
            {
                using (var from = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var to = File.Create(copy))
                    from.CopyTo(to);

                var config = new RealmConfiguration(copy) { IsDynamic = true, IsReadOnly = true };

                using Realm realm = Realm.GetInstance(config);
                build(realm, data, outPath);
            }
            finally
            {
                try { Directory.Delete(temp, true); } catch { }
            }
        }

        private static void build(Realm realm, string data, string outPath)
        {
            var game = readIni(Path.Combine(data, "game.ini"), "AudioOffset", "AutomaticallyAdjustBeatmapOffset");
            var framework = readIni(Path.Combine(data, "framework.ini"), "AudioUseExperimentalWasapi");

            // osu.Game OsuConfigManager defaults: AudioOffset 0, AutomaticallyAdjustBeatmapOffset false.
            // osu.Framework FrameworkConfigManager default for AudioUseExperimentalWasapi is false, but OsuGame overrides it to true (OsuGame.cs:1061).
            double globalOffset = game.TryGetValue("AudioOffset", out string? g) ? double.Parse(g, CultureInfo.InvariantCulture) : 0;
            bool autoAdjust = game.TryGetValue("AutomaticallyAdjustBeatmapOffset", out string? a) && bool.Parse(a);
            bool experimental = !framework.TryGetValue("AudioUseExperimentalWasapi", out string? e) || bool.Parse(e);

            bool hasOnline = realm.Schema.TryFindObjectSchema("BeatmapSet", out var setSchema) && setSchema.TryFindProperty("OnlineOffset", out _);

            var user = new SortedDictionary<string, double>(StringComparer.Ordinal);
            var online = new SortedDictionary<string, double>(StringComparer.Ordinal);
            int maps = 0, mapsWithSettings = 0;

            foreach (IRealmObject set in realm.DynamicApi.All("BeatmapSet"))
            {
                double onlineOffset = hasOnline ? set.DynamicApi.Get<short>("OnlineOffset") : 0;

                foreach (IRealmObject map in set.DynamicApi.GetList<IRealmObject>("Beatmaps"))
                {
                    maps++;
                    string md5 = map.DynamicApi.Get<string>("MD5Hash");
                    var settings = map.DynamicApi.Get<IEmbeddedObject?>("UserSettings");
                    double offset = 0;

                    if (settings != null)
                    {
                        mapsWithSettings++;
                        offset = settings.DynamicApi.Get<double>("Offset");
                    }

                    if (offset != 0)
                        user[md5] = offset;

                    if (onlineOffset != 0)
                        online[md5] = onlineOffset;
                }
            }

            var sb = new StringBuilder();
            sb.Append("{\n");
            sb.Append("  \"schema\": 1,\n");
            sb.Append("  \"lazer_version\": ").Append(JsonOut.Str(LoadedMap.LazerVersion)).Append(",\n");
            sb.Append("  \"global_audio_offset_ms\": ").Append(num(globalOffset)).Append(",\n");
            sb.Append("  \"global_audio_offset_source\": ").Append(JsonOut.Str(game.ContainsKey("AudioOffset") ? "game.ini AudioOffset" : "default (key not in game.ini)")).Append(",\n");
            sb.Append("  \"adjust_beatmap_offset_automatically\": ").Append(autoAdjust ? "true" : "false").Append(",\n");
            sb.Append("  \"audio_use_experimental_wasapi\": ").Append(experimental ? "true" : "false").Append(",\n");
            // FramedBeatmapClock.updatePlatformOffset: Windows 15, plus -25 with experimental WASAPI.
            sb.Append("  \"platform_offset_ms_windows\": ").Append(num(15 + (experimental ? -25 : 0))).Append(",\n");
            sb.Append("  \"beatmap_count\": ").Append(maps).Append(",\n");
            sb.Append("  \"beatmaps_with_user_settings\": ").Append(mapsWithSettings).Append(",\n");
            sb.Append("  \"online_offset_available\": ").Append(hasOnline ? "true" : "false").Append(",\n");
            appendMap(sb, "beatmap_user_offsets_ms", user, true);
            appendMap(sb, "set_online_offsets_ms", online, false);
            sb.Append("}\n");

            string text = sb.ToString();
            using (JsonDocument.Parse(text)) { }

            string? dir = Path.GetDirectoryName(Path.GetFullPath(outPath));
            if (!string.IsNullOrEmpty(dir))
                Directory.CreateDirectory(dir);

            File.WriteAllText(outPath, text, new UTF8Encoding(false));
            Console.WriteLine($"offsets: global {num(globalOffset)} ms, auto-adjust {autoAdjust}, wasapi {experimental}, {user.Count} per-map user offsets, {online.Count} online offsets, {maps} difficulties -> {outPath}");
        }

        private static string num(double v) => JsonSerializer.Serialize(v);

        private static void appendMap(StringBuilder sb, string name, SortedDictionary<string, double> values, bool comma)
        {
            sb.Append("  ").Append(JsonSerializer.Serialize(name)).Append(": {");
            bool first = true;

            foreach (var (md5, v) in values)
            {
                sb.Append(first ? "\n    " : ",\n    ").Append(JsonSerializer.Serialize(md5)).Append(": ").Append(num(v));
                first = false;
            }

            sb.Append(values.Count == 0 ? "}" : "\n  }").Append(comma ? ",\n" : "\n");
        }

        /// <summary>Reads only the named keys of an ini file (read-only share).</summary>
        private static Dictionary<string, string> readIni(string path, params string[] keys)
        {
            var values = new Dictionary<string, string>(StringComparer.Ordinal);

            if (!File.Exists(path))
                return values;

            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(stream);

            for (string? line; (line = reader.ReadLine()) != null;)
            {
                int eq = line.IndexOf('=');
                if (eq <= 0) continue;
                string key = line[..eq].Trim();

                if (Array.IndexOf(keys, key) >= 0)
                    values[key] = line[(eq + 1)..].Trim();
            }

            return values;
        }
    }
}
