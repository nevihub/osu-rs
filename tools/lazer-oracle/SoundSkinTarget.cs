using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using osu.Framework.Audio.Sample;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Shapes;
using osu.Game.Audio;
using osu.Game.Rulesets.Objects.Legacy;
using osu.Game.Skinning;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `sound-skin` target's half of UiGame: lazer's own `SkinManager.GetSample` chain
        // (`AllSources`: the selected skin, the classic skin behind a folder skin, the Triangles skin last)
        // asked for a fixed list of hit samples and plain samples. For each query the snapshot extra records
        // which source in the chain answered first (index and type) and the lookup name the sample carries
        // (`Sample.Name`: the spelling that matched in that source's store), or null when no source has it.
        // The selected skin is `--skin`, or the `--skin-folder` user skin when given (as in the player target).
        // Run twice: the answers must be byte-identical apart from `wall_ms`/`host_time`.
        private partial class UiGame
        {
            private sealed class SoundQuery
            {
                public string Kind = "";
                public ISampleInfo Info = null!;
                public string Name = "";
                public string Bank = "";
                public int CustomBank;
            }

            private static readonly SoundQuery[] soundQueries =
            {
                // hit samples: (name, bank, custom sample bank)
                Hit("hitnormal", "normal", 0),
                Hit("hitnormal", "soft", 0),
                Hit("hitwhistle", "soft", 2),
                Hit("hitclap", "drum", 0),
                Hit("hitclap", "normal", 0),
                Hit("hitfinish", "normal", 0),
                Hit("hitwhistle", "drum", 0),
                Hit("sliderslide", "soft", 0),
                Hit("slidertick", "drum", 3),
                Hit("sliderwhistle", "drum", 0),
                Hit("spinnerspin", "normal", 0),
                Hit("spinnerbonus", "soft", 0),
                // plain samples: `SampleInfo` lookup names, among them the star fountains' sounds
                // (`StarFountainSounds`: `Gameplay/fountain-shoot` once, `Gameplay/fountain-loop` looping).
                Plain("Gameplay/combobreak"),
                Plain("Gameplay/failsound"),
                Plain("Gameplay/fountain-shoot"),
                Plain("Gameplay/fountain-loop"),
            };

            private static SoundQuery Hit(string name, string bank, int customBank) => new SoundQuery
            {
                Kind = "hit",
                Name = name,
                Bank = bank,
                CustomBank = customBank,
                Info = new ConvertHitObjectParser.LegacyHitSampleInfo(name, bank, customSampleBank: customBank),
            };

            private static SoundQuery Plain(string name) => new SoundQuery
            {
                Kind = "plain",
                Name = name,
                Info = new SampleInfo(name),
            };

            internal void SetupSoundSkinTarget()
            {
                var box = new Box { RelativeSizeAxes = Axes.Both, Colour = osuTK.Graphics.Color4.White };
                var host = new Container { RelativeSizeAxes = Axes.Both, Children = new Drawable[] { box } };
                Add(host);
                root = host;
                ready = () => host.LoadState >= LoadState.Loaded && SkinManager.CurrentSkin.Value != null;

                snapshotExtra = () =>
                {
                    var inv = CultureInfo.InvariantCulture;
                    var sources = SkinManager.AllSources.ToList();
                    var sourceParts = new List<string>();
                    foreach (var s in sources)
                        sourceParts.Add("{\"type\": \"" + s.GetType().Name + "\"}");

                    var parts = new List<string>();
                    foreach (var q in soundQueries)
                    {
                        int sourceIndex = -1;
                        string matched = "null";
                        for (int i = 0; i < sources.Count; i++)
                        {
                            ISample? sample = sources[i].GetSample(q.Info);
                            if (sample != null)
                            {
                                sourceIndex = i;
                                matched = "\"" + sample.Name.Replace("\\", "\\\\").Replace("\"", "\\\"") + "\"";
                                break;
                            }
                        }

                        string suffix = (q.Info as HitSampleInfo)?.Suffix ?? "";
                        parts.Add("{\"kind\": \"" + q.Kind + "\", \"name\": \"" + q.Name + "\", \"bank\": \"" + q.Bank
                                  + "\", \"custom_bank\": " + q.CustomBank.ToString(inv) + ", \"suffix\": \"" + suffix
                                  + "\", \"source\": " + sourceIndex.ToString(inv) + ", \"lookup\": " + matched + "}");
                    }

                    return "\"sound_sources\": [" + string.Join(", ", sourceParts) + "], \"sound_lookup\": [" + string.Join(", ", parts) + "]";
                };

                RootDescription = "SkinManager.GetSample over AllSources for a fixed list of hit and plain samples; extra: sound_sources and sound_lookup (first answering source index and matched sample name, or null)";
            }
        }
    }
}
