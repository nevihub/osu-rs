using System;
using System.Linq;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Framework.Input.StateChanges;
using osu.Game.Configuration;
using osu.Game.Rulesets.Osu;
using osuTK.Input;

namespace LazerOracle
{
    public static partial class OverlaysCommand
    {
        private sealed record ClickCase(int time, bool disabled, string? button = null, bool down = false);

        private sealed partial class OverlayGame
        {
            private OsuInputManager? clickManager;
            private static readonly ClickCase[] clickCases =
            {
                new(0, false),
                new(100, false, "left", true), new(200, false, "right", true),
                new(300, true), new(400, true, "left"), new(500, true, "right"),
                new(600, true, "left", true), new(700, true, "right", true),
                new(800, false), new(900, false, "right"), new(1000, false, "left"),
                new(1100, true, "z", true), new(1200, true, "x", true),
                new(1300, false), new(1400, true), new(1500, true, "z"), new(1600, true, "x"),
                new(1700, false, "right", true), new(1800, false, "x", true),
                new(1900, true, "right"), new(2000, true, "x"),
                new(2100, false, "left", true), new(2200, false, "left"),
                new(2300, true, "right", true), new(2400, true, "right")
            };

            private void buildGameplayClicks()
            {
                clickManager = new OsuInputManager(new OsuRuleset().RulesetInfo) { RelativeSizeAxes = Axes.Both };
                inputManager = new ScriptInputManager { RelativeSizeAxes = Axes.Both };
                inputManager.Add(clickManager);
                rig = inputManager;
                dumpRoot = clickManager;
                Samples = clickCases.Select(c => (double)c.time).ToArray();
                RootDescription = "OsuInputManager.PressedActions while toggling MouseDisableButtons";
            }

            private void feedGameplayClicks()
            {
                var sample = clickCases.FirstOrDefault(c => c.time == time);
                if (sample == null) return;
                LocalConfig.SetValue(OsuSetting.MouseDisableButtons, sample.disabled);
                var h = inputManager!.Handler;
                switch (sample.button)
                {
                    case null: break;
                    case "left": h.Enqueue(new MouseButtonInput(MouseButton.Left, sample.down)); break;
                    case "right": h.Enqueue(new MouseButtonInput(MouseButton.Right, sample.down)); break;
                    case "z": h.Enqueue(new KeyboardKeyInput(Key.Z, sample.down)); break;
                    case "x": h.Enqueue(new KeyboardKeyInput(Key.X, sample.down)); break;
                    default: throw new InvalidOperationException(sample.button);
                }
            }

            private void captureGameplayClicks()
            {
                var actions = clickManager!.PressedActions;
                Results.Add(JsonSerializer.Serialize(new
                {
                    time,
                    input = clickCases[sampleIndex],
                    left = actions.Contains(OsuAction.LeftButton),
                    right = actions.Contains(OsuAction.RightButton)
                }));
                if (++sampleIndex == Samples.Length)
                    Host.Exit();
            }
        }
    }
}
