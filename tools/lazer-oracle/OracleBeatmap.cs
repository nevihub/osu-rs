using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using osu.Framework.Audio.Track;
using osu.Framework.Extensions;
using osu.Framework.Graphics.Textures;
using osu.Game;
using osu.Game.Beatmaps;
using osu.Game.Beatmaps.Formats;
using osu.Game.IO;
using osu.Game.Rulesets.Mods;
using osu.Game.Rulesets.Objects;
using osu.Game.Rulesets.Osu;
using osu.Game.Rulesets.Osu.Beatmaps;
using osu.Game.Skinning;
using osu.Game.Utils;

namespace LazerOracle
{
    /// <summary>
    /// A <see cref="WorkingBeatmap"/> read from one .osu file with lazer's own decoder.
    /// Same pattern as osu-tools' ProcessorWorkingBeatmap.
    /// </summary>
    public class FileWorkingBeatmap : WorkingBeatmap
    {
        private readonly Beatmap beatmap;

        public FileWorkingBeatmap(Beatmap beatmap)
            : base(beatmap.BeatmapInfo, null)
        {
            this.beatmap = beatmap;
            trackLength = (beatmap.HitObjects.Count == 0 ? 0 : beatmap.HitObjects.Max(h => h.GetEndTime())) + 10000;
        }

        private readonly double trackLength;

        protected override IBeatmap GetBeatmap() => beatmap;
        public override Texture GetBackground() => null!;
        /// <summary>Headless judging: makes the track from the host's clock. Gets the track length.</summary>
        public Func<double, Track>? TrackFactory { get; set; }

        protected override Track GetBeatmapTrack() => TrackFactory != null ? TrackFactory(trackLength) : new TrackVirtual(trackLength);
        /// <summary>The map's own skin (`LegacyBeatmapSkin` of an imported copy of its folder, ui-tree --set-folder); none for a bare .osu.</summary>
        public ISkin? BeatmapSkin { get; set; }
        protected override ISkin GetSkin() => BeatmapSkin!;
        public override Stream GetStream(string storagePath) => null!;
    }

    /// <summary>A map loaded through lazer, with the mods the caller asked for.</summary>
    public sealed class LoadedMap
    {
        /// <summary>Mod codes this tool accepts.</summary>
        public static readonly string[] SUPPORTED_MODS = { "HR", "EZ", "DT", "HT", "HD", "FL", "TC", "NF", "SD", "PF", "CL", "BL", "CN", "TD", "RX", "AP", "SO", "ST", "AL", "SG", "AC", "MR", "RD", "TP", "NC", "DC", "DA" };

        public required string Md5 { get; init; }
        public required FileWorkingBeatmap Working { get; init; }
        public required OsuRuleset Ruleset { get; init; }

        /// <summary>Mod codes, alphabetical. Empty for no mod.</summary>
        public required string[] ModCodes { get; init; }

        public required Mod[] Mods { get; init; }

        /// <summary>The version of the osu.Game assembly that is really loaded, as "2026.1203.0".</summary>
        public static string LazerVersion
        {
            get
            {
                Version v = typeof(OsuGameBase).Assembly.GetName().Version
                            ?? throw new InvalidOperationException("osu.Game assembly has no version");
                return $"{v.Major}.{v.Minor}.{v.Build}";
            }
        }

        public OsuBeatmap GetPlayable()
        {
            IBeatmap playable = Working.GetPlayableBeatmap(Ruleset.RulesetInfo, Mods);
            return playable as OsuBeatmap
                   ?? throw new InvalidOperationException($"lazer returned {playable.GetType()} where an OsuBeatmap was expected");
        }

        public static LoadedMap Load(string path, string? modsArgument)
        {
            if (!File.Exists(path))
                throw new FileNotFoundException($"Map file not found: {path}");

            string md5;
            Beatmap beatmap;

            using (FileStream stream = File.OpenRead(path))
            {
                // lazer: osu.Game/Beatmaps/BeatmapImporter.cs — the map's MD5 is the hash of the whole .osu file.
                md5 = stream.ComputeMD5Hash();
                stream.Seek(0, SeekOrigin.Begin);

                using (var reader = new LineBufferedReader(stream))
                    beatmap = Decoder.GetDecoder<Beatmap>(reader).Decode(reader);
            }

            if (beatmap.BeatmapInfo.Ruleset.OnlineID != 0)
                throw new InvalidDataException($"{path} is not an osu!standard map (mode {beatmap.BeatmapInfo.Ruleset.OnlineID}); this tool only covers osu!standard.");

            var ruleset = new OsuRuleset();
            beatmap.BeatmapInfo.Ruleset = ruleset.RulesetInfo;
            beatmap.BeatmapInfo.MD5Hash = md5;

            string[] codes = ParseModCodes(modsArgument);
            Mod[] mods = codes.Select(code => CreateModWithSettings(ruleset, code)).ToArray();

            if (!ModUtils.CheckCompatibleSet(mods, out var invalid))
                throw new ArgumentException($"lazer rejects this mod combination: {string.Join("+", invalid.Select(m => m.Acronym))}");

            return new LoadedMap
            {
                Md5 = md5,
                Working = new FileWorkingBeatmap(beatmap),
                Ruleset = ruleset,
                ModCodes = codes,
                Mods = mods,
            };
        }

        /// <summary>"HD+DT+NF" → ["HD", "DT", "NF"] in the order given: any acronym, no check of the set (the song select footer shows whatever is selected).</summary>
        public static string[] ParseAnyModCodes(string? argument)
            => string.IsNullOrWhiteSpace(argument) ? Array.Empty<string>() : argument.Split('+', ',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).Select(c => c.Contains(':') ? c.Substring(0, c.IndexOf(':')).ToUpperInvariant() + c.Substring(c.IndexOf(':')) : c.ToUpperInvariant()).Where(c => c != "NM").ToArray();

        /// <summary>"CL" or "CL:ClassicNoteLock=false;ClassicHealth=false": a mod of lazer's osu! ruleset with settings (by property name) set.</summary>
        public static Mod CreateModWithSettings(OsuRuleset ruleset, string spec)
        {
            string[] parts = spec.Split(':', 2);
            var mod = ruleset.CreateModFromAcronym(parts[0]) ?? throw new ArgumentException($"lazer's osu! ruleset has no mod with acronym {parts[0]}");

            if (parts.Length == 2)
            {
                foreach (string assignment in parts[1].Split(';', StringSplitOptions.RemoveEmptyEntries))
                {
                    string[] kv = assignment.Split('=', 2);
                    var bindable = mod.GetType().GetProperty(kv[0])?.GetValue(mod) ?? throw new ArgumentException($"mod {parts[0]} has no setting {kv[0]}");
                    var valueProperty = bindable.GetType().GetProperty("Value")!;
                    var type = Nullable.GetUnderlyingType(valueProperty.PropertyType) ?? valueProperty.PropertyType;
                    valueProperty.SetValue(bindable, type == typeof(bool) ? bool.Parse(kv[1]) : type.IsEnum ? Enum.Parse(type, kv[1], true) : Convert.ChangeType(kv[1], type, System.Globalization.CultureInfo.InvariantCulture));
                }
            }

            return mod;
        }

        /// <summary>"HR+DT" → ["DT", "HR"]. "NM", "" or null → []. A code may carry settings: "CL:ClassicNoteLock=false;ClassicHealth=false" (kept as given, upper-case acronym).</summary>
        public static string[] ParseModCodes(string? argument)
        {
            if (string.IsNullOrWhiteSpace(argument))
                return Array.Empty<string>();

            var codes = new List<string>();

            foreach (string raw in argument.Split('+', ',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            {
                int colon = raw.IndexOf(':');
                string acronym = (colon < 0 ? raw : raw.Substring(0, colon)).ToUpperInvariant();
                string code = colon < 0 ? acronym : acronym + raw.Substring(colon);

                if (acronym == "NM")
                    continue;

                if (!SUPPORTED_MODS.Contains(acronym))
                    throw new ArgumentException($"Mod {raw} is not supported by this tool. Supported: NM, {string.Join(", ", SUPPORTED_MODS)}.");

                if (codes.Any(c => c.Split(':')[0] == acronym))
                    throw new ArgumentException($"Mod {acronym} given twice.");

                codes.Add(code);
            }

            codes.Sort(StringComparer.Ordinal);
            return codes.ToArray();
        }
    }
}
