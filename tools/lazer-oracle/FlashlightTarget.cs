using System;
using System.Globalization;
using System.Reflection;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game.Rulesets.Osu.Mods;
using osuTK;
using osuTK.Graphics;

namespace LazerOracle
{
    public static partial class UiTreeCommand
    {
        // The `flashlight` target's half of UiGame: lazer's own `OsuModFlashlight.OsuFlashlight` drawable hosted
        // alone (as `ModFlashlight<T>.ApplyToDrawableRuleset` builds it: full-size, black, with its
        // `PlayfieldDrawInfoTracker` beside it), driven only by a mouse script (`scripts/flashlight.json`) through
        // the real root input manager on the stepped headless clock. Nothing about the damping is reimplemented
        // here: every position is whatever upstream `OsuFlashlight.OnMouseMove` leaves in `FlashlightPosition`
        // after the frame, including the framework's per-frame high-frequency `OnMouseMove` that
        // `IRequireHighFrequencyMousePosition` guarantees (InputManager.Update) and the clock jump of a scripted
        // `seek` event. There is no replay and no autoplay, so the number of mouse events a frame delivers is
        // exactly the script's, plus that one high-frequency event when the mouse is valid.
        //
        // The snapshot extra reports the drawable's own state in its local (UI) units: at 1920x1080 the scaling
        // container makes those units 1365x768, at 1024x768 they are window pixels. Script moves are screen
        // coordinates; the framework converts them to the drawable's local space for `MouseMoveEvent.MousePosition`.
        //
        // Settings come from the environment, read back after the bindables clamp them (and reported):
        // ORACLE_FL_FOLLOW_DELAY_MS (default 120), ORACLE_FL_SIZE_MULTIPLIER (default 1),
        // ORACLE_FL_COMBO_BASED_SIZE=off. Combo stays 0 and there is no player, so the size does not change;
        // size/break behaviour is covered by the `player --mods FL` goldens.
        private partial class UiGame
        {
            internal void SetupFlashlightTarget()
            {
                var inv = CultureInfo.InvariantCulture;

                double followDelay = double.TryParse(Environment.GetEnvironmentVariable("ORACLE_FL_FOLLOW_DELAY_MS"), NumberStyles.Float, inv, out double fd) ? fd : 120;
                float sizeMultiplier = float.TryParse(Environment.GetEnvironmentVariable("ORACLE_FL_SIZE_MULTIPLIER"), NumberStyles.Float, inv, out float sm) ? sm : 1f;
                bool comboBasedSize = !string.Equals(Environment.GetEnvironmentVariable("ORACLE_FL_COMBO_BASED_SIZE"), "off", StringComparison.OrdinalIgnoreCase);

                var mod = new OsuModFlashlight();
                mod.FollowDelay.Value = followDelay;
                mod.SizeMultiplier.Value = sizeMultiplier;
                mod.ComboBasedSize.Value = comboBasedSize;

                var create = typeof(OsuModFlashlight).GetMethod("CreateFlashlight", BindingFlags.NonPublic | BindingFlags.Instance)
                             ?? throw new InvalidOperationException("OsuModFlashlight.CreateFlashlight not found");
                var flashlight = (Drawable)(create.Invoke(mod, null) ?? throw new InvalidOperationException("OsuModFlashlight.CreateFlashlight returned null"));

                // `Flashlight.LoadComplete` subscribes to the tracker, so it must be set before the drawable loads
                // (ApplyToDrawableRuleset sets it the same way, by reflection here because the type is internal;
                // the nested type is generic over the hit object type, so close it as the mod's base class does).
                Type? trackerType = typeof(osu.Game.Rulesets.Mods.ModFlashlight<osu.Game.Rulesets.Osu.Objects.OsuHitObject>)
                    .GetNestedType("PlayfieldDrawInfoTracker", BindingFlags.NonPublic | BindingFlags.Public);

                if (trackerType == null)
                    throw new InvalidOperationException("ModFlashlight<T>.PlayfieldDrawInfoTracker not found");

                if (trackerType.ContainsGenericParameters)
                    trackerType = trackerType.MakeGenericType(typeof(osu.Game.Rulesets.Osu.Objects.OsuHitObject));

                var trackerCtor = trackerType.GetConstructor(BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance, null, Type.EmptyTypes, null)
                                  ?? throw new InvalidOperationException("PlayfieldDrawInfoTracker has no parameterless constructor");
                var tracker = (Drawable)trackerCtor.Invoke(null);

                SetPlayfieldTracker(flashlight, tracker);

                flashlight.RelativeSizeAxes = Axes.Both;
                flashlight.Colour = Color4.Black;

                var holder = new Container
                {
                    RelativeSizeAxes = Axes.Both,
                    Children = new Drawable[] { tracker, flashlight },
                };
                Add(holder);
                root = holder;
                ready = () => flashlight.LoadState >= LoadState.Loaded && settled(holder);

                double followSeconds = mod.FollowDelay.Value;
                float sizeMult = mod.SizeMultiplier.Value;
                snapshotExtra = () => FlashlightExtra(flashlight, followSeconds, sizeMult);
                RootDescription = $"OsuFlashlight alone (true upstream drawable, FollowDelay {followSeconds.ToString("R", inv)} ms, SizeMultiplier {sizeMult.ToString("R", inv)}, ComboBasedSize {(comboBasedSize ? "on" : "off")}, combo 0, no player); scripted mouse moves only (screen coords in the script, positions below in the drawable's local UI units); extra: flashlight (position, size, dim, smoothness, clock time relative to t=0, elapsed frame time, follow delay, size multiplier)";
            }

            private static void SetPlayfieldTracker(Drawable flashlight, object tracker)
            {
                for (Type? t = flashlight.GetType(); t != null; t = t.BaseType)
                {
                    var prop = t.GetProperty("PlayfieldDrawInfoTracker", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly);
                    if (prop != null)
                    {
                        prop.SetValue(flashlight, tracker);
                        return;
                    }
                }

                throw new InvalidOperationException("Flashlight.PlayfieldDrawInfoTracker not found");
            }

            private string? FlashlightExtra(Drawable flashlight, double followDelay, float sizeMultiplier)
            {
                if (flashlight.LoadState < LoadState.Loaded)
                    return "\"flashlight\": null";

                var inv = CultureInfo.InvariantCulture;
                string num(double v) => v.ToString("R", inv);

                Type? t = flashlight.GetType();
                while (t != null && !(t.Name == "Flashlight" && t.DeclaringType?.Name.StartsWith("ModFlashlight", StringComparison.Ordinal) == true))
                    t = t.BaseType;

                if (t == null)
                    throw new InvalidOperationException("the flashlight base class (ModFlashlight<T>.Flashlight) was not found");

                var size = (Vector2)t.GetProperty("FlashlightSize", anyInstance)!.GetValue(flashlight)!;
                var position = (Vector2)t.GetProperty("FlashlightPosition", anyInstance)!.GetValue(flashlight)!;
                float dim = (float)t.GetProperty("FlashlightDim", anyInstance)!.GetValue(flashlight)!;
                float smoothness = (float)t.GetProperty("FlashlightSmoothness", anyInstance)!.GetValue(flashlight)!;

                double clockTime = flashlight.Clock.CurrentTime - (startHostTime ?? flashlight.Clock.CurrentTime);
                double elapsed = flashlight.Clock.ElapsedFrameTime;

                return "\"flashlight\": {\"position\": [" + num(position.X) + ", " + num(position.Y) + "]"
                       + ", \"size\": [" + num(size.X) + ", " + num(size.Y) + "]"
                       + ", \"dim\": " + num(dim)
                       + ", \"smoothness\": " + num(smoothness)
                       + ", \"clock_time\": " + num(clockTime)
                       + ", \"elapsed_frame_time\": " + num(elapsed)
                       + ", \"follow_delay_ms\": " + num(followDelay)
                       + ", \"size_multiplier\": " + num(sizeMultiplier) + "}";
            }
        }
    }
}
