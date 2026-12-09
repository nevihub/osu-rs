using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using osu.Framework.Bindables;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game.Graphics;
using osu.Game.Rulesets.Osu.Skinning.Legacy;
using osu.Game.Skinning;
using osu.Game.Tests.Visual;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `cursor-particles` target's half of UiGame: lazer's `LegacyCursorParticles` (the classic skin's
        // `star2` spewers) hosted alone, driven by a script of mouse moves (every 4 ms step, `scripts/cursor-particles.json`)
        // and a schedule applied by a driver drawable in the same frame: the break spewer is active at
        // 400 <= t < 2000 (Direction None before 800, Left 800-1200, Right 1200-1600, Omni 1600-2000), the kiai
        // spewer at 1200 <= t < 2800. (In a play the player/playfield would drive these; here the schedule is the
        // oracle's input, as the main menu beat target's fixed provider is.) The snapshot extra reports each
        // spewer's Active and alive particle count, the spewers' colour, and at the last snapshot every filled
        // particle slot (start time, duration, end scale, velocity). Particle positions are not reported.
        // Two fresh runs must agree apart from `wall_ms`/`host_time`.
        private partial class UiGame
        {
            private const BindingFlags anyInstance = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;

            private object? breakSpewer;
            private object? kiaiSpewer;

            private sealed class ParticleDriver : Drawable
            {
                private readonly Func<double> now;
                private readonly Action<double> apply;

                public ParticleDriver(Func<double> now, Action<double> apply)
                {
                    this.now = now;
                    this.apply = apply;
                }

                protected override void Update()
                {
                    base.Update();
                    apply(now());
                }
            }

            private static BindableBool spewerActive(object spewer)
                => (BindableBool)typeof(ParticleSpewer).GetField("Active", anyInstance)!.GetValue(spewer)!;

            private static void setDirection(object spewer, string direction)
            {
                var prop = spewer.GetType().GetProperty("Direction", anyInstance) ?? throw new InvalidOperationException("spewer Direction not found");
                prop.SetValue(spewer, Enum.Parse(prop.PropertyType, direction));
            }

            private static string spewerExtra(object spewer, double t, bool withSlots)
            {
                var inv = CultureInfo.InvariantCulture;
                var particles = (IEnumerable)typeof(ParticleSpewer).GetField("particles", anyInstance)!.GetValue(spewer)!;
                int alive = 0;
                var slots = new List<string>();
                foreach (object p in particles)
                {
                    var type = p.GetType();
                    float start = (float)type.GetField("StartTime")!.GetValue(p)!;
                    float duration = (float)type.GetField("Duration")!.GetValue(p)!;
                    if (duration == 0) continue;
                    if (start <= t && t < start + duration) alive++;
                    if (withSlots)
                    {
                        var velocity = (osuTK.Vector2)type.GetField("Velocity")!.GetValue(p)!;
                        float endScale = (float)type.GetField("EndScale")!.GetValue(p)!;
                        slots.Add("[" + start.ToString("R", inv) + ", " + duration.ToString("R", inv) + ", " + endScale.ToString("R", inv)
                                  + ", " + velocity.X.ToString("R", inv) + ", " + velocity.Y.ToString("R", inv) + "]");
                    }
                }

                bool active = spewerActive(spewer).Value;
                string result = "{\"active\": " + (active ? "true" : "false") + ", \"alive\": " + alive.ToString(inv);
                if (withSlots) result += ", \"slots\": [" + string.Join(", ", slots) + "]";
                return result + "}";
            }

            internal void SetupCursorParticlesTarget()
            {
                Func<double> now = () => startHostTime == null ? 0 : Clock.CurrentTime - startHostTime.Value;
                var particles = new LegacyCursorParticles { RelativeSizeAxes = Axes.Both };
                bool spewersReady = false;

                var driver = new ParticleDriver(now, t =>
                {
                    if (!spewersReady) return;
                    double tt = now();
                    spewerActive(breakSpewer!).Value = tt >= 400 && tt < 2000;
                    spewerActive(kiaiSpewer!).Value = tt >= 1200 && tt < 2800;
                    setDirection(breakSpewer!, tt < 800 ? "None" : tt < 1200 ? "Left" : tt < 1600 ? "Right" : "Omni");
                });

                var host = new DependencyProvidingContainer
                {
                    RelativeSizeAxes = Axes.Both,
                    CachedDependencies = new (Type, object)[] { (typeof(ISkinSource), SkinManager) },
                    Children = new Drawable[] { driver, particles },
                };
                Add(host);
                root = host;
                onStart = () =>
                {
                    var type = typeof(LegacyCursorParticles);
                    breakSpewer = type.GetField("breakSpewer", anyInstance)!.GetValue(particles);
                    kiaiSpewer = type.GetField("kiaiSpewer", anyInstance)!.GetValue(particles);
                    spewersReady = true;
                };
                ready = () => particles.LoadState >= LoadState.Loaded && settled(host);

                snapshotExtra = () =>
                {
                    if (breakSpewer == null || kiaiSpewer == null) return "\"cursor_particles\": null";
                    double t = now();
                    bool withSlots = t >= 3200;
                    var colour = ((Drawable)breakSpewer).Colour.TopLeft.SRGB;
                    string colourJson = colour.R.ToString("R", CultureInfo.InvariantCulture) + ", " + colour.G.ToString("R", CultureInfo.InvariantCulture)
                                        + ", " + colour.B.ToString("R", CultureInfo.InvariantCulture) + ", " + colour.A.ToString("R", CultureInfo.InvariantCulture);
                    return "\"cursor_particles\": {\"colour\": [" + colourJson + "], \"break\": " + spewerExtra(breakSpewer, t, withSlots)
                           + ", \"kiai\": " + spewerExtra(kiaiSpewer, t, withSlots) + "}";
                };

                RootDescription = "LegacyCursorParticles (classic skin star2) alone, mouse script every 4 ms, driver schedule: break active 400-2000 (None/Left/Right/Omni by 400 ms phases), kiai active 1200-2800; extra: cursor_particles (colour, per-spewer active/alive, final slots)";
            }
        }
    }
}
