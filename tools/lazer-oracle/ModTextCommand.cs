using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Game.Configuration;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>mod-text -o out.json</c>: what the mod select overlay's text of mods and settings says in lazer, for the Rust port's checks:
    /// <c>Mod.SettingDescription</c> (the pairs the footer's and the preset's tooltips print) of every osu!standard mod with each of its settings
    /// changed alone and all changed together (the values are chosen here: a bool flips, a number moves three steps away from its default, an enum takes
    /// its first other name, a difficulty takes 6.5, a seed 12345), and <c>ModUtils.CalculateRateWithMods</c> of a few sets of mods
    /// (the attributes tooltip's rate and the rate counter).
    /// </summary>
    public static class ModTextCommand
    {
        private static void writeValue(Utf8JsonWriter w, object? v)
        {
            switch (v)
            {
                case null: w.WriteNullValue(); break;
                case bool b: w.WriteBooleanValue(b); break;
                case int i: w.WriteNumberValue(i); break;
                case float f: w.WriteNumberValue((double)f); break;
                case double d: w.WriteNumberValue(d); break;
                default: w.WriteStringValue(v.ToString()); break;
            }
        }

        private static (string property, object? value)? nonDefault(IBindable bindable, string property)
        {
            var bt = bindable.GetType();
            var valueProp = bt.GetProperty("Value")!;
            object? current = valueProp.GetValue(bindable);
            Type vt = valueProp.PropertyType;
            Type? under = Nullable.GetUnderlyingType(vt);
            object? pick;

            if (vt == typeof(bool)) pick = !(bool)current!;
            else if (vt.IsEnum) pick = Enum.GetValues(vt).Cast<object>().First(e => !e.Equals(current));
            else if (under == typeof(int)) pick = 12345;
            else if (under == typeof(float)) pick = 6.5f;
            else
            {
                double precision = Convert.ToDouble(bt.GetProperty("Precision")?.GetValue(bindable) ?? 1.0);
                double max = Convert.ToDouble(bt.GetProperty("MaxValue")!.GetValue(bindable));
                double cur = Convert.ToDouble(current);
                double v = cur + 3 * precision <= max ? cur + 3 * precision : cur - 3 * precision;
                pick = Convert.ChangeType(v, vt);
            }

            valueProp.SetValue(bindable, pick);
            return (property, pick);
        }

        private static List<(string property, object? value)> changeSettings(Mod mod, string? only)
        {
            var changed = new List<(string, object?)>();
            foreach (var (_, property) in mod.GetOrderedSettingsSourceProperties())
            {
                if (only != null && property.Name != only) continue;
                var bindable = (IBindable)property.GetValue(mod)!;
                if (nonDefault(bindable, property.Name) is { } c) changed.Add(c);
            }
            return changed;
        }

        private static void writeCase(Utf8JsonWriter w, string name, IList<Mod> mods, IList<List<(string property, object? value)>> changes)
        {
            w.WriteStartObject();
            w.WriteString("name", name);
            w.WriteStartArray("mods");
            for (int i = 0; i < mods.Count; i++)
            {
                w.WriteStartObject();
                w.WriteString("acronym", mods[i].Acronym);
                w.WriteStartArray("settings");
                foreach (var (p, v) in changes[i])
                {
                    w.WriteStartObject();
                    w.WriteString("property", p);
                    w.WritePropertyName("value");
                    writeValue(w, v);
                    w.WriteEndObject();
                }
                w.WriteEndArray();
                w.WriteStartArray("description");
                foreach (var (setting, value) in mods[i].SettingDescription)
                {
                    w.WriteStartArray();
                    w.WriteStringValue(setting.ToString());
                    w.WriteStringValue(value.ToString());
                    w.WriteEndArray();
                }
                w.WriteEndArray();
                w.WriteEndObject();
            }
            w.WriteEndArray();
            w.WriteNumber("rate", ModUtils.CalculateRateWithMods(mods));
            w.WriteEndObject();
        }

        public static void Run(string outPath)
        {
            var ruleset = new OsuRuleset();
            var lines = new List<string>();
            var all = Enum.GetValues<ModType>().SelectMany(t => ruleset.GetModsFor(t).SelectMany(ModUtils.FlattenMod)).ToList();

            foreach (var proto in all)
            {
                var props = proto.GetOrderedSettingsSourceProperties().Select(p => p.Item2.Name).ToList();
                var variants = props.Select(p => (string?)p).ToList();
                if (props.Count > 1) variants.Add(null);
                if (props.Count == 0) variants = new List<string?> { "" };

                foreach (string? only in variants)
                {
                    var mod = (Mod)ruleset.CreateModFromAcronym(proto.Acronym)!;
                    var changes = only == "" ? new List<(string, object?)>() : changeSettings(mod, only);
                    string name = only == "" ? proto.Acronym : proto.Acronym + (only == null ? ":all" : ":" + only);
                    lines.Add(JsonOut.Compact(w => writeCase(w, name, new[] { mod }, new[] { changes })));
                }
            }

            // rate: sets of mods, as the footer's counter and tooltip take them
            (Mod mod, List<(string property, object? value)> changes) make(string acronym, string? setting = null)
            {
                var mod = (Mod)ruleset.CreateModFromAcronym(acronym)!;
                return (mod, setting != null ? changeSettings(mod, setting) : new List<(string, object?)>());
            }

            var sets = new (string, (Mod mod, List<(string property, object? value)> changes)[])[]
            {
                ("rate:none", Array.Empty<(Mod, List<(string, object?)>)>()),
                ("rate:DT", new[] { make("DT") }),
                ("rate:NC", new[] { make("NC") }),
                ("rate:HT", new[] { make("HT") }),
                ("rate:DC", new[] { make("DC") }),
                ("rate:DT+SpeedChange", new[] { make("DT", "SpeedChange") }),
                ("rate:HT+SpeedChange", new[] { make("HT", "SpeedChange") }),
                ("rate:WU", new[] { make("WU") }),
                ("rate:WD", new[] { make("WD") }),
                ("rate:WU+InitialRate", new[] { make("WU", "InitialRate") }),
                ("rate:HD+DT", new[] { make("HD"), make("DT") }),
                ("rate:DT+HT", new[] { make("DT"), make("HT") }),
            };
            foreach (var (name, entries) in sets)
                lines.Add(JsonOut.Compact(w => writeCase(w, name, entries.Select(e => e.mod).ToList(), entries.Select(e => e.changes).ToList())));

            JsonOut.WriteFile(outPath, new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonSerializer.Serialize(LoadedMap.LazerVersion)), ("ruleset", "\"osu\"") }, "cases", lines);
            Console.WriteLine($"mod-text: {lines.Count} cases -> {outPath}");
        }
    }
}
