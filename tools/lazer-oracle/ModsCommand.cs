using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Scoring;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// <c>mods -o out.json</c>: what lazer's osu!standard ruleset says about its mods, for the Rust port of the mod select overlay:
    /// every mod the overlay lists (<c>Ruleset.GetModsFor(type)</c>, multi mods flattened), in column order, with name, description, type, icon glyph,
    /// the acronyms it is incompatible with, its settings (label, kind, default, range) and its score multiplier at the default settings
    /// (<c>OsuRuleset.CreateScoreMultiplierCalculator</c>), plus the multiplier of a few made-up sets with settings changed.
    /// </summary>
    public static class ModsCommand
    {
        public static void Run(string outPath)
        {
            var ruleset = new OsuRuleset();
            var all = new List<(osu.Game.Rulesets.Mods.ModType type, Mod mod)>();

            foreach (var type in Enum.GetValues<osu.Game.Rulesets.Mods.ModType>())
                foreach (var m in ruleset.GetModsFor(type).SelectMany(ModUtils.FlattenMod))
                    all.Add((type, m));

            var calc = ruleset.CreateScoreMultiplierCalculator(new ScoreMultiplierContext(new BeatmapDifficulty()));
            var lines = new List<string>();

            foreach (var (type, mod) in all)
            {
                var incompatible = all.Where(o => mod.IncompatibleMods.Any(t => t.IsAssignableFrom(o.mod.GetType())) && o.mod.Acronym != mod.Acronym).Select(o => o.mod.Acronym).ToArray();

                lines.Add(JsonOut.Compact(w =>
                {
                    w.WriteStartObject();
                    w.WriteString("acronym", mod.Acronym);
                    w.WriteString("name", mod.Name);
                    w.WriteString("description", mod.Description.ToString());
                    w.WriteString("type", type.ToString());
                    w.WriteBoolean("ranked", mod.Ranked);
                    w.WriteBoolean("user_playable", mod.UserPlayable);
                    w.WriteBoolean("has_implementation", mod.HasImplementation);
                    w.WriteString("class", mod.GetType().Name);

                    if (mod.Icon is { } icon)
                    {
                        w.WriteString("icon_family", icon.Family ?? "");
                        w.WriteString("icon_weight", icon.Weight ?? "");
                        w.WriteNumber("icon_codepoint", icon.Icon);
                        var mapping = typeof(osu.Game.Graphics.OsuIcon).GetNestedType("OsuIconMapping", BindingFlags.NonPublic | BindingFlags.Public);
                        var field = mapping?.GetFields(BindingFlags.Public | BindingFlags.Static).FirstOrDefault(f => Convert.ToInt32(f.GetRawConstantValue()) == icon.Icon);
                        var desc = field?.GetCustomAttribute<System.ComponentModel.DescriptionAttribute>()?.Description;
                        if (desc != null) w.WriteString("icon", desc);
                    }

                    w.WriteString("extended_icon_information", mod.ExtendedIconInformation);
                    w.WriteNumber("score_multiplier", calc.CalculateFor(new[] { mod }));
                    w.WriteStartArray("incompatible");
                    foreach (string a in incompatible) w.WriteStringValue(a);
                    w.WriteEndArray();

                    w.WriteStartArray("settings");

                    foreach (var (attr, property) in mod.GetOrderedSettingsSourceProperties())
                    {
                        object bindable = property.GetValue(mod)!;
                        var bt = bindable.GetType();
                        w.WriteStartObject();
                        w.WriteString("property", property.Name);
                        w.WriteString("label", attr.Label.ToString());
                        w.WriteString("description", attr.Description.ToString());
                        w.WriteString("bindable", bt.Name + (bt.IsGenericType ? "<" + string.Join(",", bt.GetGenericArguments().Select(a => a.Name)) + ">" : ""));

                        void num(string key, string prop)
                        {
                            var p = bt.GetProperty(prop, BindingFlags.Public | BindingFlags.Instance);
                            if (p == null || p.GetGetMethod() == null || p.GetIndexParameters().Length > 0) return;
                            object? v = p.GetValue(bindable);
                            if (v == null) { w.WriteNull(key); return; }
                            switch (v)
                            {
                                case bool b: w.WriteBoolean(key, b); break;
                                case int i: w.WriteNumber(key, i); break;
                                case float f: w.WriteNumber(key, (double)f); break;
                                case double d: w.WriteNumber(key, d); break;
                                default: w.WriteString(key, v.ToString()); break;
                            }
                        }

                        num("value", "Value");
                        num("default", "Default");
                        num("min", "MinValue");
                        num("max", "MaxValue");
                        num("precision", "Precision");
                        num("extended_min", "ExtendedMinValue");
                        num("extended_max", "ExtendedMaxValue");
                        w.WriteEndObject();
                    }

                    w.WriteEndArray();
                    w.WriteEndObject();
                }));
            }

            JsonOut.WriteFile(outPath, new List<(string, string)> { ("schema", "1"), ("lazer_version", JsonSerializer.Serialize(LoadedMap.LazerVersion)), ("ruleset", "\"osu\"") }, "mods", lines);
            Console.WriteLine($"mods: {lines.Count} mods -> {outPath}");
        }
    }
}
