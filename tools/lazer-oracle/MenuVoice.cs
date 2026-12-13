using System;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Audio.Sample;
using osu.Framework.Bindables;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Transforms;
using osu.Framework.Screens;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Overlays;
using osu.Game.Screens;
using osu.Game.Screens.Backgrounds;
using osu.Game.Screens.Menu;

namespace LazerOracle
{
    public static partial class OverlaysCommand
    {
        // Only the goodbye is replaced. Record exactly when IntroScreen requests Play on its offline sample.
        public class VoiceRecorder : DispatchProxy
        {
            public int Plays { get; private set; }

            protected override object? Invoke(MethodInfo? method, object?[]? args)
            {
                if (method?.Name != nameof(ISample.Play)) throw new InvalidOperationException(method?.Name);
                Plays++;
                return null;
            }
        }

        private sealed partial class OverlayGame
        {
            private void buildVoices()
            {
                rig = new Container();
                Samples = Enumerable.Range(1, 12).Select(i => i * 100.0).ToArray();
                RootDescription = "IntroCircles, IntroWelcome and IntroTriangles sample loading and IntroScreen.OnResuming in offline mode";
            }

            private void captureVoices()
            {
                // Use the real dependency loaders, without importing beatmaps or pushing an intro onto the game stack.
                // Test both a saved setting at launch and a change made in the menu before exiting.
                bool start = (sampleIndex & 2) == 0;
                bool exit = (sampleIndex & 1) == 0;
                LocalConfig.SetValue(OsuSetting.MenuVoice, start);
                using IntroScreen intro = (sampleIndex / 4) switch
                {
                    0 => new IntroCircles(),
                    1 => new IntroWelcome(),
                    _ => new IntroTriangles(),
                };
                intro.Clock = framed;
                var kind = intro.GetType();
                const BindingFlags flags = BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly;
                typeof(IntroScreen).GetProperty("MenuVoice", flags)!.SetValue(intro, LocalConfig.GetBindable<bool>(OsuSetting.MenuVoice));
                if (intro is IntroTriangles)
                    kind.GetProperty("audio", flags)!.SetValue(intro, Audio);

                object[] parameters = intro switch
                {
                    IntroCircles => new object[] { Audio },
                    IntroWelcome => new object[] { Audio, API },
                    _ => Array.Empty<object>(),
                };
                kind.GetMethod("load", flags)!.Invoke(intro, parameters);
                string? sample(string name) => (kind.GetField(name, flags)?.GetValue(intro) as ISample)?.Name;
                string? welcome = sample("welcome");
                string? piano = sample("pianoReverb");

                LocalConfig.SetValue(OsuSetting.MenuVoice, exit);
                using var music = new MusicController();
                using var stack = new BackgroundScreenStack();
                using var background = new BackgroundScreenBlack { Clock = framed };
                music.CurrentTrack.Clock = framed;
                typeof(Transformable).GetProperty(nameof(RemoveCompletedTransforms))!.SetValue(music.CurrentTrack, false);
                typeof(Screen).GetProperty("Game", flags)!.SetValue(intro, this);
                typeof(OsuScreen).GetProperty("Beatmap", flags | BindingFlags.Public)!.SetValue(intro, new Bindable<WorkingBeatmap>());
                typeof(OsuScreen).GetProperty("backgroundStack", flags)!.SetValue(intro, stack);
                typeof(OsuScreen).GetField("background", flags)!.SetValue(intro, background);
                typeof(IntroScreen).GetProperty("musicController", flags)!.SetValue(intro, music);
                var recorder = DispatchProxy.Create<ISample, VoiceRecorder>();
                typeof(IntroScreen).GetField("seeya", flags)!.SetValue(intro, recorder);
                string goodbye = (string)typeof(IntroScreen).GetProperty("SeeyaSampleName", flags)!.GetValue(intro)!;
                intro.OnResuming(new ScreenTransitionEvent(null, intro));
                var fade = TransformsForTargetMember(nameof(Alpha)).Single();
                // The outer game clock has a fractional start. Record milliseconds to the nearest nanosecond
                // so subtracting its timestamps cannot turn a 500 ms duration into 499.99999999999994.
                double duration = Math.Round(fade.EndTime - fade.StartTime, 6);
                // The transform's completion callback exits the host. Remove it before advancing the clock.
                ClearTransforms(false, nameof(Alpha));
                var volumes = new[] { 0, 40, 100, 196, 200, 204, 250, 400, 500, 1000, 1600, 2996, 3000 }
                    .Select(ms =>
                    {
                        music.CurrentTrack.ApplyTransformsAt(framed!.CurrentTime + ms);
                        return new { ms, value = music.CurrentTrack.Volume.Value };
                    }).ToArray();
                var probe = new { welcome, piano, goodbye, plays = ((VoiceRecorder)recorder).Plays, fade_ms = duration, volumes };
                Results.Add(JsonSerializer.Serialize(new { time, input = new { kind = kind.Name, start, exit }, probe }));
                if (++sampleIndex >= Samples.Length)
                    Host.Exit();
            }
        }
    }
}
