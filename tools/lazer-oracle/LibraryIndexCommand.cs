using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using Realms;

namespace LazerOracle
{
    /// <summary>
    /// <c>library-index</c>: lists the osu!standard maps in the user's lazer library.
    /// SAFETY: client.realm is the user's real game data. It is copied to a temp folder and only the copy is
    /// opened, dynamic (no schema declared, so no migration) and read-only. If that fails the command stops.
    /// </summary>
    public static class LibraryIndexCommand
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
                // Read-only share, so a running lazer is not disturbed. Only this one file is copied.
                using (var from = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var to = File.Create(copy))
                    from.CopyTo(to);

                var config = new RealmConfiguration(copy) { IsDynamic = true, IsReadOnly = true };

                using Realm realm = Realm.GetInstance(config);
                build(realm, data, outPath);
            }
            finally
            {
                try { Directory.Delete(temp, true); } catch { /* temp folder; leaving it is harmless */ }
            }
        }

        private static void build(Realm realm, string data, string outPath)
        {
            var sets = new List<string>();
            int difficulties = 0, skippedPending = 0, skippedNoStd = 0;

            foreach (IRealmObject setObj in realm.DynamicApi.All("BeatmapSet"))
            {
                var set = (IRealmObject)setObj;

                // lazer: BeatmapManager `All<BeatmapSetInfo>().Where(s => !s.DeletePending && !s.Protected)` (the themed intro sets never show)
                if (set.DynamicApi.Get<bool>("DeletePending") || set.DynamicApi.Get<bool>("Protected"))
                {
                    skippedPending++;
                    continue;
                }

                var files = new List<(string name, string hash)>();

                foreach (IEmbeddedObject usage in set.DynamicApi.GetList<IEmbeddedObject>("Files"))
                {
                    string name = usage.DynamicApi.Get<string>("Filename");
                    var file = usage.DynamicApi.Get<IRealmObject>("File");
                    files.Add((name, file.DynamicApi.Get<string>("Hash")));
                }

                string? title = null, artist = null, creator = null, tags = null, songSource = null;
                string? titleUnicode = null, artistUnicode = null;
                List<string>? userTags = null;
                var diffs = new List<string>();

                foreach (IRealmObject map in set.DynamicApi.GetList<IRealmObject>("Beatmaps"))
                {
                    var ruleset = map.DynamicApi.Get<IRealmObject>("Ruleset");

                    if (ruleset.DynamicApi.Get<int>("OnlineID") != 0)
                        continue;

                    var meta = map.DynamicApi.Get<IRealmObject>("Metadata");
                    title ??= meta.DynamicApi.Get<string>("Title");
                    artist ??= meta.DynamicApi.Get<string>("Artist");
                    if (diffs.Count == 0)
                    {
                        titleUnicode = meta.DynamicApi.Get<string>("TitleUnicode");
                        artistUnicode = meta.DynamicApi.Get<string>("ArtistUnicode");
                    }
                    creator ??= meta.DynamicApi.Get<IEmbeddedObject>("Author").DynamicApi.Get<string>("Username");
                    // BeatmapMetadata.Tags / Source / UserTags of the first osu!standard difficulty (what song select's search and its `tag=` filter read)
                    tags ??= meta.DynamicApi.Get<string>("Tags");
                    songSource ??= meta.DynamicApi.Get<string>("Source");
                    userTags ??= meta.DynamicApi.GetList<string>("UserTags").ToList();

                    diffs.Add(JsonOut.Compact(w =>
                    {
                        w.WriteStartObject();
                        w.WriteString("difficulty_name", map.DynamicApi.Get<string>("DifficultyName"));
                        w.WriteString("md5", map.DynamicApi.Get<string>("MD5Hash"));
                        w.WriteString("osu_sha256", map.DynamicApi.Get<string>("Hash"));
                        w.WriteString("audio_file", meta.DynamicApi.Get<string>("AudioFile"));
                        w.WriteString("background_file", meta.DynamicApi.Get<string>("BackgroundFile"));
                        w.Double("length_ms", map.DynamicApi.Get<double>("Length"));
                        w.Double("bpm", map.DynamicApi.Get<double>("BPM"));
                        // BeatmapMetadata.PreviewTime: -1 when the map has none, else already offset by the decoder.
                        w.WriteNumber("preview_time_ms", meta.DynamicApi.Get<int>("PreviewTime"));
                        // BeatmapInfo.Difficulty (BeatmapDifficulty, embedded): what song select's filter (ar>9, cs<4, ...) reads.
                        var difficulty = map.DynamicApi.Get<IEmbeddedObject>("Difficulty");
                        w.Float("approach_rate", difficulty.DynamicApi.Get<float>("ApproachRate"));
                        w.Float("circle_size", difficulty.DynamicApi.Get<float>("CircleSize"));
                        w.Float("overall_difficulty", difficulty.DynamicApi.Get<float>("OverallDifficulty"));
                        w.Float("drain_rate", difficulty.DynamicApi.Get<float>("DrainRate"));
                        double stars = map.DynamicApi.Get<double>("StarRating");

                        if (stars >= 0)
                            w.Double("star_rating", stars);
                        else
                            w.WriteNull("star_rating");

                        DateTimeOffset? played = map.DynamicApi.Get<DateTimeOffset?>("LastPlayed");

                        if (played.HasValue)
                            w.WriteNumber("last_played_ms", played.Value.ToUnixTimeMilliseconds());

                        w.WriteEndObject();
                    }));
                }

                if (diffs.Count == 0)
                {
                    skippedNoStd++;
                    continue;
                }

                difficulties += diffs.Count;
                int onlineId = set.DynamicApi.Get<int>("OnlineID");

                sets.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();

                    if (onlineId > 0)
                        w.Int("online_id", onlineId);
                    else
                        w.WriteNull("online_id");

                    w.WriteString("title", title);
                    w.WriteString("artist", artist);
                    w.WriteString("title_unicode", titleUnicode ?? "");
                    w.WriteString("artist_unicode", artistUnicode ?? "");
                    w.WriteString("creator", creator);
                    w.WriteString("tags", tags ?? string.Empty);
                    w.WriteString("song_source", songSource ?? string.Empty);
                    w.WriteStartArray("user_tags");

                    foreach (string tag in userTags ?? new List<string>())
                        w.WriteStringValue(tag);

                    w.WriteEndArray();
                    w.WriteNumber("date_added_ms", set.DynamicApi.Get<DateTimeOffset>("DateAdded").ToUnixTimeMilliseconds());
                    w.WriteStartObject("files");

                    // A name can appear once per set; later duplicates would make invalid JSON keys, so fail loudly.
                    foreach (var (name, hash) in files)
                        w.WriteString(name, hash);

                    w.WriteEndObject();
                    w.WriteStartArray("difficulties");

                    foreach (string d in diffs)
                        w.WriteRawValue(d);

                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            // Collections: name and the md5 of each difficulty in it (library-index "md5").
            var collections = new List<string>();

            foreach (IRealmObject c in realm.DynamicApi.All("BeatmapCollection"))
            {
                string cname = c.DynamicApi.Get<string>("Name");
                var md5s = c.DynamicApi.GetList<string>("BeatmapMD5Hashes");
                collections.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("name", cname);
                    w.WriteStartArray("md5s");

                    foreach (string h in md5s)
                        w.WriteStringValue(h);

                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("files_root", JsonOut.Str(Path.Combine(data, "files"))),
                ("set_count", sets.Count.ToString()),
                ("difficulty_count", difficulties.ToString()),
                ("collections", "[" + string.Join(",", collections) + "]"),
            };

            JsonOut.WriteFile(outPath, header, "sets", sets);
            Console.WriteLine($"library-index: {sets.Count} sets, {difficulties} osu!standard difficulties -> {outPath} (skipped: {skippedPending} delete-pending sets, {skippedNoStd} sets without osu!standard), {collections.Count} collections");
        }
    }
}
