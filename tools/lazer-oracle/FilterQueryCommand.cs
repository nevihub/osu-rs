using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.Json;
using osu.Game.Beatmaps;
using osu.Game.Screens.Select;

namespace LazerOracle
{
    /// <summary>
    /// <c>filter-query</c>: what lazer's song select search box makes of a query.
    /// Input: a UTF-8 text file with one query per line (an empty line is the empty query; lines are not trimmed).
    /// For every query a fresh <c>FilterCriteria</c> goes through <c>FilterQueryParser.ApplyQueries</c> (internal: called by reflection, the
    /// same call <c>FilterControl</c> makes when the text changes) and the result is written: the remaining search text, the terms and their
    /// match mode, the number, every range (min, max, inclusive flags, invert), the status set, the text filters and the user tags.
    /// Dates are written as milliseconds since 1970 (UTC). The relative "ago" queries (<c>lastplayed</c>) depend on the clock: their
    /// values are written as an age in whole seconds (see <c>range</c>), and only the fixed units (seconds to weeks) are in the query table.
    /// </summary>
    public static class FilterQueryCommand
    {
        public static void Run(string queriesPath, string outPath)
        {
            var queries = File.ReadAllText(queriesPath, new UTF8Encoding(false)).Replace("\r\n", "\n").Split('\n').ToList();
            if (queries.Count > 0 && queries[^1].Length == 0)
                queries.RemoveAt(queries.Count - 1);

            var apply = typeof(FilterQueryParser).GetMethod("ApplyQueries", BindingFlags.Static | BindingFlags.NonPublic | BindingFlags.Public)
                        ?? throw new InvalidOperationException("FilterQueryParser.ApplyQueries not found");

            var lines = new List<string>();

            foreach (string query in queries)
            {
                var criteria = new FilterCriteria();
                long before = DateTimeOffset.Now.ToUnixTimeMilliseconds();
                apply.Invoke(null, new object[] { criteria, query });

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("query", query);
                    w.WriteString("search_text", criteria.SearchText);
                    w.WriteStartArray("search_terms");
                    foreach (var t in criteria.SearchTerms)
                        text(w, t);
                    w.WriteEndArray();
                    if (criteria.SearchNumber is int n)
                        w.WriteNumber("search_number", n);
                    else
                        w.WriteNull("search_number");

                    w.WriteStartObject("ranges");
                    range(w, "star_difficulty", criteria.StarDifficulty.Min, criteria.StarDifficulty.Max, criteria.StarDifficulty.IsLowerInclusive, criteria.StarDifficulty.IsUpperInclusive, criteria.StarDifficulty.InvertRange, v => v);
                    range(w, "approach_rate", criteria.ApproachRate.Min, criteria.ApproachRate.Max, criteria.ApproachRate.IsLowerInclusive, criteria.ApproachRate.IsUpperInclusive, criteria.ApproachRate.InvertRange, v => (double)v);
                    range(w, "drain_rate", criteria.DrainRate.Min, criteria.DrainRate.Max, criteria.DrainRate.IsLowerInclusive, criteria.DrainRate.IsUpperInclusive, criteria.DrainRate.InvertRange, v => (double)v);
                    range(w, "circle_size", criteria.CircleSize.Min, criteria.CircleSize.Max, criteria.CircleSize.IsLowerInclusive, criteria.CircleSize.IsUpperInclusive, criteria.CircleSize.InvertRange, v => (double)v);
                    range(w, "overall_difficulty", criteria.OverallDifficulty.Min, criteria.OverallDifficulty.Max, criteria.OverallDifficulty.IsLowerInclusive, criteria.OverallDifficulty.IsUpperInclusive, criteria.OverallDifficulty.InvertRange, v => (double)v);
                    range(w, "length", criteria.Length.Min, criteria.Length.Max, criteria.Length.IsLowerInclusive, criteria.Length.IsUpperInclusive, criteria.Length.InvertRange, v => v);
                    range(w, "bpm", criteria.BPM.Min, criteria.BPM.Max, criteria.BPM.IsLowerInclusive, criteria.BPM.IsUpperInclusive, criteria.BPM.InvertRange, v => v);
                    range(w, "beat_divisor", criteria.BeatDivisor.Min, criteria.BeatDivisor.Max, criteria.BeatDivisor.IsLowerInclusive, criteria.BeatDivisor.IsUpperInclusive, criteria.BeatDivisor.InvertRange, v => v);
                    // relative ("ago") dates would differ on every run: a value other than the Min/MaxValue sentinels is written as its age in whole seconds
                    // (`min_age_s`, `max_age_s`, now minus the date), which is the same on every run for the fixed length units (not months or years)
                    range(w, "last_played", criteria.LastPlayed.Min, criteria.LastPlayed.Max, criteria.LastPlayed.IsLowerInclusive, criteria.LastPlayed.IsUpperInclusive, criteria.LastPlayed.InvertRange, v => v.ToUnixTimeMilliseconds(), before);
                    range(w, "date_ranked", criteria.DateRanked.Min, criteria.DateRanked.Max, criteria.DateRanked.IsLowerInclusive, criteria.DateRanked.IsUpperInclusive, criteria.DateRanked.InvertRange, v => v.ToUnixTimeMilliseconds());
                    range(w, "date_submitted", criteria.DateSubmitted.Min, criteria.DateSubmitted.Max, criteria.DateSubmitted.IsLowerInclusive, criteria.DateSubmitted.IsUpperInclusive, criteria.DateSubmitted.InvertRange, v => v.ToUnixTimeMilliseconds());
                    w.WriteEndObject();

                    w.WriteStartArray("online_status");
                    foreach (var s in criteria.OnlineStatus.Values.OrderBy(s => (int)s))
                        w.WriteNumberValue((int)s);
                    w.WriteEndArray();

                    foreach (var (name, f) in new[] { ("creator", criteria.Creator), ("artist", criteria.Artist), ("title", criteria.Title), ("difficulty_name", criteria.DifficultyName), ("source", criteria.Source) })
                    {
                        w.WritePropertyName(name);
                        text(w, f);
                    }

                    w.WriteStartArray("user_tags");
                    foreach (var t in criteria.UserTags)
                        text(w, t);
                    w.WriteEndArray();

                    w.WriteEndObject();
                }));
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
            };

            JsonOut.WriteFile(outPath, header, "queries", lines);
            Console.WriteLine($"filter-query: {queries.Count} queries -> {outPath}");
        }

        private static void text(Utf8JsonWriter w, FilterCriteria.OptionalTextFilter t)
        {
            w.WriteStartObject();
            w.WriteString("term", t.SearchTerm ?? "");
            w.WriteString("mode", t.MatchMode.ToString());
            w.WriteBoolean("exclude", t.ExcludeTerm);
            w.WriteEndObject();
        }

        private static void range<T>(Utf8JsonWriter w, string name, T? min, T? max, bool lowerInclusive, bool upperInclusive, bool invert, Func<T, object> toNumber, long? ageFromNowMs = null) where T : struct
        {
            if (min == null && max == null)
                return;

            w.WriteStartObject(name);

            void bound(string key, T? v)
            {
                if (ageFromNowMs is long now && v is T value && value is DateTimeOffset d && d != DateTimeOffset.MinValue && d != DateTimeOffset.MaxValue)
                    w.WriteNumber(key + "_age_s", (long)Math.Round((now - d.ToUnixTimeMilliseconds()) / 1000.0));
                else
                    number(w, key, v, toNumber);
            }

            bound("min", min);
            bound("max", max);
            w.WriteBoolean("lower_inclusive", lowerInclusive);
            w.WriteBoolean("upper_inclusive", upperInclusive);
            w.WriteBoolean("invert", invert);
            w.WriteEndObject();
        }

        private static void number<T>(Utf8JsonWriter w, string name, T? v, Func<T, object> toNumber) where T : struct
        {
            if (v == null)
            {
                w.WriteNull(name);
                return;
            }

            switch (toNumber(v.Value))
            {
                case double d: w.WriteNumber(name, d); break;
                case int i: w.WriteNumber(name, i); break;
                case long l: w.WriteNumber(name, l); break;
                default: throw new InvalidOperationException();
            }
        }
    }
}
