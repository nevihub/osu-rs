using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Framework.Timing;
using osu.Game.Beatmaps;
using osu.Game.Beatmaps.ControlPoints;
using osu.Game.Beatmaps.Timing;
using osu.Game.Graphics;
using osu.Game.Screens.Menu;
using osu.Game.Tests.Visual;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `menu-beat` target's half of UiGame (the rest is in UiTreeCommand.cs): lazer's MenuSideFlashes and
        // KiaiMenuFountains hosted under a fixed IBeatSyncProvider, so the beat, the kiai sections and the channel
        // amplitudes are the oracle's own inputs and the flashes/fountains react as they do in the main menu.
        private partial class UiGame
        {
            private sealed class FixedBeatProvider : IBeatSyncProvider
            {
                public IClock Clock { get; }
                public ControlPointInfo ControlPoints { get; }
                // left loud, right under the flashes' dead zone: the left box flashes above the 0.1 floor, the right at it
                public osu.Framework.Audio.Track.ChannelAmplitudes CurrentAmplitudes { get; } = new osu.Framework.Audio.Track.ChannelAmplitudes(0.85f, 0.05f);

                public FixedBeatProvider(IClock clock)
                {
                    Clock = clock;
                    var points = new ControlPointInfo();
                    points.Add(0, new TimingControlPoint { BeatLength = 500, TimeSignature = new TimeSignature(3) });
                    points.Add(0, new EffectControlPoint { KiaiMode = false });
                    points.Add(2000, new EffectControlPoint { KiaiMode = true });
                    points.Add(2200, new EffectControlPoint { KiaiMode = false });
                    points.Add(2400, new EffectControlPoint { KiaiMode = true });
                    points.Add(4000, new EffectControlPoint { KiaiMode = false });
                    points.Add(6000, new EffectControlPoint { KiaiMode = true });
                    points.Add(7400, new EffectControlPoint { KiaiMode = false });
                    ControlPoints = points;
                }
            }

            internal void SetupMenuBeatTarget()
            {
                const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
                var provider = new FixedBeatProvider(new FuncClock(() => startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value));
                var flashes = new MenuSideFlashes();
                var fountains = new KiaiMenuFountains();
                var host = new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[] { (typeof(IBeatSyncProvider), provider) },
                    Children = new Drawable[] { flashes, fountains },
                };
                Add(host);
                root = host;
                ready = () => flashes.LoadState >= LoadState.Loaded && fountains.LoadState >= LoadState.Loaded && settled(host);
                // the fountain direction and particle draws come from the seeded stream, as in the Rust tests
                onStart = () => SeedFrameworkRng(20261204);
                snapshotExtra = () =>
                {
                    var parts = new List<string>();
                    foreach (var fountain in new[] { fountains })
                    {
                        foreach (string field in new[] { "leftFountain", "rightFountain" })
                        {
                            var spewer = (Drawable)typeof(StarFountain).GetField("spewer", any)!.GetValue(typeof(KiaiMenuFountains).GetField(field, any)!.GetValue(fountain)!);
                            var particles = (System.Collections.IEnumerable)typeof(ParticleSpewer).GetField("particles", any)!.GetValue(spewer)!;
                            double t = startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value;
                            int alive = 0;
                            foreach (object p in particles)
                            {
                                var type = p.GetType();
                                float start = (float)type.GetField("StartTime")!.GetValue(p)!;
                                float duration = (float)type.GetField("Duration")!.GetValue(p)!;
                                if (duration != 0 && start <= t && t < start + duration)
                                    alive++;
                            }

                            object activeBindable = typeof(ParticleSpewer).GetField("Active", any)!.GetValue(spewer)!;
                            bool active = (bool)activeBindable.GetType().GetProperty("Value")!.GetValue(activeBindable)!;
                            parts.Add("{\"active\": " + (active ? "true" : "false") + ", \"alive\": " + alive + "}");
                        }
                    }

                    return "\"fountains\": [" + string.Join(", ", parts) + "]";
                };
                RootDescription = "MenuSideFlashes and KiaiMenuFountains under a fixed beat provider (500 ms beats, 3/4, amplitudes left 0.85 right 0.05; kiai 2000-2200, 2400-4000, 6000-7400); extra: each spewer's Active and alive particle count";
            }
        }
    }
}
