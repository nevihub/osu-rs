using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using Realms;

namespace LazerOracle
{
    /// <summary>
    /// <c>skin-index</c>: lists every skin in the user's lazer database with its file list, and the gameplay-relevant
    /// settings of game.ini. Same safety pattern as <c>library-index</c>: client.realm is copied to a temp folder and
    /// only the copy is opened, dynamic and read-only; if that fails the command stops. game.ini is only read, and
    /// only a fixed list of keys is copied out (the file also holds a login token, which is never read into the output).
    /// </summary>
    public static class SkinIndexCommand
    {
        /// <summary>game.ini keys that change how gameplay looks or sounds. Everything else is ignored.</summary>
        private static readonly string[] settingKeys =
        {
            "GameplayCursorSize", "AutoCursorSize", "CursorRotation", "GameplayCursorDuringTouch",
            "BeatmapSkins", "BeatmapColours", "BeatmapHitsounds",
            "ComboColourNormalisationAmount",
            "DimLevel", "BlurLevel", "LightenDuringBreaks", "ShowStoryboard",
            "HitLighting", "StarFountains",
            "HUDVisibilityMode", "ShowHealthDisplayWhenCantFail", "FadePlayfieldWhenHealthLow", "KeyOverlay",
            "ScoreDisplayMode", "IncreaseFirstObjectVisibility", "PositionalHitsoundsLevel",
            "UIScale", "Scaling",
        };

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
            var settings = readSettings(Path.Combine(data, "game.ini"), out string? selected);
            var skins = new List<string>();
            bool selectedFound = false;

            foreach (IRealmObject skin in realm.DynamicApi.All("Skin"))
            {
                string id = skin.DynamicApi.Get<Guid>("ID").ToString();
                bool isSelected = selected != null && string.Equals(selected, id, StringComparison.OrdinalIgnoreCase);
                selectedFound |= isSelected;

                var files = new List<(string name, string hash)>();

                foreach (IEmbeddedObject usage in skin.DynamicApi.GetList<IEmbeddedObject>("Files"))
                {
                    var file = usage.DynamicApi.Get<IRealmObject>("File");
                    files.Add((usage.DynamicApi.Get<string>("Filename"), file.DynamicApi.Get<string>("Hash")));
                }

                string instantiation = skin.DynamicApi.Get<string>("InstantiationInfo");

                skins.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("id", id);
                    w.WriteString("name", skin.DynamicApi.Get<string>("Name"));
                    w.WriteString("creator", skin.DynamicApi.Get<string>("Creator"));
                    w.WriteBoolean("protected", skin.DynamicApi.Get<bool>("Protected"));
                    w.WriteBoolean("delete_pending", skin.DynamicApi.Get<bool>("DeletePending"));
                    w.WriteBoolean("selected", isSelected);
                    // Empty text means a skin imported before the field existed: lazer then uses LegacySkin.
                    w.WriteString("instantiation", instantiation);
                    w.WriteString("class", instantiation.Split(',')[0].Trim() is { Length: > 0 } c ? c : "osu.Game.Skinning.LegacySkin");
                    w.WriteStartObject("files");

                    foreach (var (name, hash) in files)
                        w.WriteString(name, hash);

                    w.WriteEndObject();
                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("files_root", JsonOut.Str(Path.Combine(data, "files"))),
                ("selected_skin_id", selected == null ? "null" : JsonOut.Str(selected)),
                ("selected_skin_found", selectedFound ? "true" : "false"),
                ("settings", settings),
            };

            JsonOut.WriteFile(outPath, header, "skins", skins);
            Console.WriteLine($"skin-index: {skins.Count} skins, selected {selected ?? "(none)"} ({(selectedFound ? "found" : "NOT in database: a built-in skin")}) -> {outPath}");
        }

        /// <summary>Reads game.ini (read-only share). Returns the whitelisted settings as a JSON object and the Skin value.</summary>
        private static string readSettings(string path, out string? skin)
        {
            skin = null;
            var values = new Dictionary<string, string>(StringComparer.Ordinal);

            if (File.Exists(path))
            {
                using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                using var reader = new StreamReader(stream);

                for (string? line; (line = reader.ReadLine()) != null;)
                {
                    int eq = line.IndexOf('=');
                    if (eq <= 0) continue;
                    string key = line[..eq].Trim();

                    if (key == "Skin" || settingKeys.Contains(key))
                        values[key] = line[(eq + 1)..].Trim();
                }
            }

            skin = values.GetValueOrDefault("Skin") is { Length: > 0 } s ? s : null;

            return JsonOut.Compact(w =>
            {
                w.WriteStartObject();

                foreach (string key in settingKeys)
                {
                    if (!values.TryGetValue(key, out string? v)) continue;

                    if (bool.TryParse(v, out bool b)) w.WriteBoolean(key, b);
                    else if (double.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out double d)) w.WriteNumber(key, d);
                    else w.WriteString(key, v);
                }

                w.WriteEndObject();
            });
        }
    }
}
