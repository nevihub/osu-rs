using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Game.Screens.Play;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// What a player target adds to each snapshot (`ui-tree player`): lazer's own `Player.IsBreakTime`, the `BreakTracker`'s current
    /// period, and the Flashlight mod's drawable state when it is in play. Read-only: nothing here changes the play.
    /// Written as `"player": {...}` next to `nodes`; format in reference/golden/SCHEMA.md.
    /// </summary>
    public static class UiPlayerProbe
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;

        private static string num(double v) => v.ToString("R", CultureInfo.InvariantCulture);

        private static osu.Game.Rulesets.Scoring.HealthProcessor healthOf(Player player) =>
            (osu.Game.Rulesets.Scoring.HealthProcessor)typeof(Player).GetProperty("HealthProcessor", any)!.GetValue(player)!;

        /// Record the inputs to OsuModBlinds.ApplyToHealthProcessor at the drawable's own clock.
        /// The player can change health between judge passes, and can update several times before a snapshot.
        public static void ObserveBlinds(Player player, List<double[]> changes)
        {
            Drawable? blinds = null;
            UiTreeDump.Visit(player, d =>
            {
                if (d.GetType().Name == "DrawableOsuBlinds")
                    blinds = d;
            });
            if (blinds == null)
                throw new InvalidOperationException("BL was requested but the player has no DrawableOsuBlinds");
            healthOf(player).Health.ValueChanged += e => changes.Add(new[] { blinds.Clock.CurrentTime, e.NewValue });
        }

        /// <summary>The `"player": {...}` member of a snapshot, or null while the player is not loaded.</summary>
        public static string? Extra(Player player, List<double[]>? changes = null)
        {
            if (player.LoadState < LoadState.Loaded)
                return null;

            var tracker = (BreakTracker)typeof(Player).GetField("breakTracker", any)!.GetValue(player)!;
            var period = tracker.CurrentPeriod.Value;

            string text = "\"player\": {\"health\": " + num(healthOf(player).Health.Value) + ", \"is_break_time\": " + (player.IsBreakTime.Value ? "true" : "false")
                          + ", \"break_period\": " + (period == null ? "null" : "[" + num(period.Value.Start) + ", " + num(period.Value.End) + "]");
            if (changes != null)
            {
                text += ", \"blinds_health\": " + JsonSerializer.Serialize(changes);
                changes.Clear();
            }

            // the failing layer's own frame time (its `Update` lerps by `Clock.ElapsedFrameTime * 0.01`) and its health display value
            Drawable? failingLayer = null;
            UiTreeDump.Visit(player, d => { if (failingLayer == null && d.GetType().Name == "FailingLayer") failingLayer = d; });
            if (failingLayer is osu.Game.Screens.Play.HUD.HealthDisplay layer)
                text += ", \"failing_layer\": {\"elapsed_frame_time\": " + num(layer.Clock.ElapsedFrameTime) + ", \"current\": " + num(layer.Current.Value) + "}";

            Drawable? flashlight = null;
            UiTreeDump.Visit(player, d =>
            {
                for (var t = d.GetType(); t != null && flashlight == null; t = t.BaseType)
                {
                    if (t.Name == "Flashlight" && t.DeclaringType?.Name.StartsWith("ModFlashlight", StringComparison.Ordinal) == true)
                        flashlight = d;
                }
            });

            if (flashlight != null)
            {
                Type? t = flashlight.GetType();
                while (t != null && !(t.Name == "Flashlight" && t.DeclaringType?.Name.StartsWith("ModFlashlight", StringComparison.Ordinal) == true))
                    t = t.BaseType;

                var size = (Vector2)t!.GetProperty("FlashlightSize", any)!.GetValue(flashlight)!;
                var position = (Vector2)t.GetProperty("FlashlightPosition", any)!.GetValue(flashlight)!;
                float dim = (float)t.GetProperty("FlashlightDim", any)!.GetValue(flashlight)!;
                text += ", \"flashlight\": {\"size\": [" + num(size.X) + ", " + num(size.Y) + "], \"position\": [" + num(position.X) + ", " + num(position.Y) + "], \"dim\": " + num(dim) + "}";
            }

            // the HUD's score counter (`GameplayScoreCounter`): the display score it was given (`GetDisplayScore(ScoreDisplayMode)`), the digits
            // `ScoreDisplayMode` requires, the count it shows now (a rolling counter, so `current` is where it ends up) and, for the Argon one, its
            // text and wireframe
            osu.Game.Graphics.UserInterface.ScoreCounter? scoreCounter = null;
            UiTreeDump.Visit(player, d => { if (scoreCounter == null && d is osu.Game.Screens.Play.HUD.GameplayScoreCounter c) scoreCounter = c; });
            if (scoreCounter != null)
            {
                text += ", \"score_counter\": {\"type\": \"" + scoreCounter.GetType().Name + "\", \"required_digits\": " + scoreCounter.RequiredDisplayDigits.Value
                        + ", \"current\": " + scoreCounter.Current.Value + ", \"displayed\": " + scoreCounter.DisplayedCount;
                osu.Game.Screens.Play.HUD.ArgonCounterTextComponent? argonText = null;
                UiTreeDump.Visit(scoreCounter, d => { if (argonText == null && d is osu.Game.Screens.Play.HUD.ArgonCounterTextComponent a) argonText = a; });
                if (argonText != null)
                    text += ", \"text\": \"" + argonText.Text + "\", \"wireframe\": \"" + argonText.WireframeTemplate + "\"";
                text += "}";
            }

            return text + "}";
        }
    }
}
