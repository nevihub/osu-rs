using System.Reflection;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Containers;
using osu.Game.Configuration;
using osu.Game.Graphics.Backgrounds;
using osu.Game.Screens.Backgrounds;
using osuTK;

namespace LazerOracle
{
    public static partial class OverlaysCommand
    {
        private sealed partial class OverlayGame
        {
            private BackgroundScreenBeatmap.DimmableBackground? blurContainer;

            private void buildGameplayBlur()
            {
                blurContainer = new BackgroundScreenBeatmap.DimmableBackground
                {
                    RelativeSizeAxes = Axes.Both,
                    IgnoreUserSettings = { Value = true },
                    Background = new Background()
                };
                rig = blurContainer;
                dumpRoot = blurContainer.Background;
                Samples = new double[]
                {
                    0, 100, 104, 120, 200, 300, 500, 896, 900, 1000, 1004, 1100, 1200, 1300,
                    1304, 1400, 1500, 1600, 1800, 2100, 2200, 2300, 2600, 3000, 3100, 3200,
                    3500, 3900, 4000, 4100, 4400, 4800, 4900, 5000, 5300, 5700
                };
                RootDescription = "DimmableBackground with BlurLevel changes, screen overrides and interrupted fades";
            }

            private void captureGameplayBlur()
            {
                // The stepped clock has processed the current time at UpdateAfterChildren.
                // Read the transform before asking for the next target at that same time.
                var container = blurContainer!;
                var picture = container.Background;
                float sigma = picture.BlurSigma.X;
                var buffer = (BufferedContainer?)typeof(Background)
                    .GetField("bufferedContainer", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(picture);
                float scale = buffer?.FrameBufferScale.X ?? 1;
                float bufferSigma = buffer?.BlurSigma.X ?? 0;
                switch (time)
                {
                    case 0: container.IgnoreUserSettings.Value = false; break;
                    case 100: LocalConfig.SetValue(OsuSetting.BlurLevel, 0.5); break;
                    case 1000:
                        container.IgnoreUserSettings.Value = true;
                        container.BlurAmount.Value = 15;
                        break;
                    case 1300:
                        container.IgnoreUserSettings.Value = false;
                        container.BlurAmount.Value = 0;
                        break;
                    case 2200: LocalConfig.SetValue(OsuSetting.BlurLevel, 1.0); break;
                    case 3100: container.BlurAmount.Value = 10; break;
                    case 4000: container.IgnoreUserSettings.Value = true; break;
                    case 4900: container.BlurAmount.Value = 0; break;
                }
                var target = (Vector2)typeof(BackgroundScreenBeatmap.DimmableBackground)
                    .GetProperty("blurTarget", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(container)!;
                Results.Add(JsonSerializer.Serialize(new
                {
                    time, sigma, scale, bufferSigma, target = target.X,
                    user = LocalConfig.Get<double>(OsuSetting.BlurLevel),
                    screen = container.BlurAmount.Value,
                    ignore = container.IgnoreUserSettings.Value
                }));
                if (++sampleIndex == Samples.Length)
                    Host.Exit();
            }
        }
    }
}
