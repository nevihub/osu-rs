using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.Json;

namespace LazerOracle
{
    /// <summary>
    /// Writes the golden files: a small header, then one array with one compact line per entry,
    /// so the files stay small and line diffs stay readable.
    /// Doubles are written by System.Text.Json (shortest text that reads back to the same double).
    /// Floats are widened to double first, so the text is the exact value of the float.
    /// </summary>
    public static class JsonOut
    {
        private static readonly JsonWriterOptions compact = new JsonWriterOptions { Indented = false };

        /// <summary>Builds one compact JSON value as text.</summary>
        public static string Compact(Action<Utf8JsonWriter> write)
        {
            using var buffer = new MemoryStream();

            using (var writer = new Utf8JsonWriter(buffer, compact))
                write(writer);

            return Encoding.UTF8.GetString(buffer.ToArray());
        }

        /// <summary>
        /// Writes <c>{ header fields..., "arrayName": [ line, line, ... ] }</c> to <paramref name="path"/>.
        /// </summary>
        public static void WriteFile(string path, IReadOnlyList<(string name, string json)> header, string arrayName, IReadOnlyList<string> lines)
        {
            var sb = new StringBuilder();
            sb.Append("{\n");

            foreach ((string name, string json) in header)
                sb.Append("  ").Append(JsonSerializer.Serialize(name)).Append(": ").Append(json).Append(",\n");

            sb.Append("  ").Append(JsonSerializer.Serialize(arrayName)).Append(": [");

            for (int i = 0; i < lines.Count; i++)
            {
                sb.Append(i == 0 ? "\n    " : ",\n    ");
                sb.Append(lines[i]);
            }

            sb.Append(lines.Count == 0 ? "]\n}\n" : "\n  ]\n}\n");

            string text = sb.ToString();

            // Fail loudly rather than write a file that is not JSON.
            using (JsonDocument.Parse(text)) { }

            string? dir = Path.GetDirectoryName(Path.GetFullPath(path));
            if (!string.IsNullOrEmpty(dir))
                Directory.CreateDirectory(dir);

            File.WriteAllText(path, text, new UTF8Encoding(false));
        }

        public static string Str(string value) => JsonSerializer.Serialize(value);

        public static string StrArray(IEnumerable<string> values) => Compact(w =>
        {
            w.WriteStartArray();
            foreach (string v in values)
                w.WriteStringValue(v);
            w.WriteEndArray();
        });

        // Typed helpers so that a float can never be written through the wrong overload by accident.

        public static void Double(this Utf8JsonWriter w, string name, double value) => w.WriteNumber(name, value);

        /// <summary>Writes the exact value of a float (widened to double, which loses nothing).</summary>
        public static void Float(this Utf8JsonWriter w, string name, float value) => w.WriteNumber(name, (double)value);

        public static void Int(this Utf8JsonWriter w, string name, int value) => w.WriteNumber(name, value);

        public static void FloatValue(this Utf8JsonWriter w, float value) => w.WriteNumberValue((double)value);
    }
}
