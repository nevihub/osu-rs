using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Graphics.Transforms;
using osu.Framework.Threading;
using osu.Framework.Timing;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Graphics.Backgrounds;
using osu.Game.Online.API.Requests.Responses;
using osu.Game.Screens.Backgrounds;
using osu.Game.Skinning;
using osu.Game.Tests.Beatmaps;

namespace LazerOracle
{
    // Exercise the real offline choices without loading textures or contacting the API.
    // Supply the dependencies that BackgroundScreenDefault.load and SeasonalBackgroundLoader.load
    // would have bound, and finish the async load with the actual queued drawable.
    public static partial class MenuBackgroundCommand
    {
        private const BindingFlags fields = BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;

        private sealed partial class OfflineScreen : BackgroundScreenDefault
        {
            protected override bool AllowStoryboardBackground => false;
        }

        private static FieldInfo field(Type type, string name)
            => type.GetField(name, fields) ?? throw new MissingFieldException(type.Name, name);

        private static object read(object obj, string name, Type? type = null)
            => field(type ?? obj.GetType(), name).GetValue(obj)!;

        public static void Run(string outPath)
        {
            using var builtIn = new TrianglesSkin(null!);
            using var custom = new LegacySkin(new SkinInfo("local", "oracle"), null!);
            var working = new TestWorkingBeatmap(new Beatmap());
            var rows = new List<object>();
            var fades = new List<object>();
            var screenType = typeof(BackgroundScreenDefault);
            var display = screenType.GetMethod("displayNext", fields)!;

            void run(string label, int initial, Skin skin, BackgroundSource source, IntroSequence intro,
                     SeasonalBackgroundMode mode, string availability, int count)
            {
                var manual = new ManualClock { IsRunning = true, Rate = 1 };
                var clock = new FramedClock(manual);
                clock.ProcessFrame();
                using var screen = new OfflineScreen { Clock = clock };
                void bind(string key, object value) => field(screenType, key).SetValue(screen, value);
                // The offline client exposes all local pictures independently of any online account.
                bind("user", new Bindable<APIUser>(new APIUser { IsSupporter = true }));
                bind("skin", new Bindable<Skin>(skin));
                bind("source", new Bindable<BackgroundSource>(source));
                bind("introSequence", new Bindable<IntroSequence>(intro));
                bind("currentDisplay", initial);
                screenType.GetProperty("beatmap", fields)!.SetValue(screen, new Bindable<WorkingBeatmap>(working));
                var loader = (SeasonalBackgroundLoader)read(screen, "seasonalBackgroundLoader", screenType);
                var data = new Bindable<APISeasonalBackgrounds>();
                if (availability != "missing")
                {
                    data.Value = new APISeasonalBackgrounds
                    {
                        EndDate = availability == "expired" ? DateTimeOffset.UnixEpoch : DateTimeOffset.MaxValue,
                        Backgrounds = new List<APISeasonalBackground>(),
                    };
                    if (availability == "single")
                        data.Value.Backgrounds.Add(new APISeasonalBackground { Url = "single.png" });
                    else if (availability != "empty")
                        foreach (string file in new[] { "one.png", "two.png", "three.png" })
                            data.Value.Backgrounds.Add(new APISeasonalBackground { Url = file });
                }
                field(typeof(SeasonalBackgroundLoader), "seasonalBackgrounds").SetValue(loader, data);
                field(typeof(SeasonalBackgroundLoader), "seasonalBackgroundMode").SetValue(loader, new Bindable<SeasonalBackgroundMode>(mode));

                Background? previous = null;
                for (int step = 0; step < count; step++)
                {
                    int index = (int)read(screen, "currentDisplay", screenType);
                    bool queued = screen.Next();
                    Background current;
                    double? delay = null;
                    if (queued)
                    {
                        var task = (ScheduledDelegate)read(screen, "nextTask", screenType);
                        delay = task.ExecutionTime - clock.CurrentTime;
                        var closure = ((Action)read(task, "Task")).Target!;
                        current = closure.GetType().GetFields(fields).Select(f => f.GetValue(closure)).OfType<Background>().Single();
                        task.Cancel();
                        current.Clock = clock;
                        display.Invoke(screen, new[] { current });
                        typeof(Transformable).GetProperty(nameof(Transformable.RemoveCompletedTransforms))!.SetValue(current, false);
                    }
                    else
                        current = (Background)read(screen, "background", screenType);

                    string texture = current switch
                    {
                        SeasonalBackground => (string)read(current, "url"),
                        BeatmapBackground => (string)read(current, "fallbackTextureName", typeof(BeatmapBackground)),
                        _ => (string)read(current, "textureName", typeof(Background)),
                    };
                    rows.Add(new
                    {
                        label, index, step, custom = skin == custom, source = source.ToString(), intro = intro.ToString(),
                        mode = mode.ToString(), availability, queued, delay, type = current.GetType().Name, texture,
                    });
                    if (label == "rotate" && step == 1)
                    {
                        foreach (double ms in new double[] { 0, 4, 80, 200, 300, 400, 500, 600, 720, 796, 800, 804 })
                        {
                            previous!.ApplyTransformsAt(ms, false);
                            current.ApplyTransformsAt(ms, false);
                            fades.Add(new { ms, outgoing = previous.Alpha, incoming = current.Alpha, expiry = previous.LifetimeEnd });
                        }
                    }
                    previous = current;
                }
            }

            void regular(string label, Skin skin, BackgroundSource source, IntroSequence intro, int count = 2)
                => run(label, 7, skin, source, intro, SeasonalBackgroundMode.Sometimes, "missing", count);
            regular("rotate", builtIn, BackgroundSource.Skin, IntroSequence.Circles, 10);
            regular("welcome", builtIn, BackgroundSource.Skin, IntroSequence.Welcome);
            regular("skin", custom, BackgroundSource.Skin, IntroSequence.Circles);
            regular("beatmap", custom, BackgroundSource.Beatmap, IntroSequence.Welcome);
            regular("storyboard", builtIn, BackgroundSource.BeatmapWithStoryboard, IntroSequence.Circles);
            foreach (var mode in Enum.GetValues<SeasonalBackgroundMode>())
                foreach (string availability in new[] { "missing", "empty", "active", "expired", "single" })
                    run("seasonal", 3, custom, BackgroundSource.Beatmap, IntroSequence.Circles, mode, availability, 4);

            File.WriteAllText(outPath, JsonSerializer.Serialize(new { schema = 1, lazer_version = LoadedMap.LazerVersion, rows, fades },
                                                               new JsonSerializerOptions { WriteIndented = true }) + "\n");
        }
    }
}
