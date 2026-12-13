using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Input;
using osu.Framework.Platform;
using osu.Game.Configuration;
using osu.Game.Input;
using osu.Game.Screens.Play;

namespace LazerOracle
{
    // ConfineMouseTracker.updateConfineMode over every input combination, on the pinned upstream
    // tracker itself: real FrameworkConfigManager/OsuConfigManager bindables over temp storage,
    // the real private load wired by reflection, inputs driven through the real bind callbacks,
    // and the framework ConfineMouseMode read back from the tracker. No window, no audio, no user data.
    internal static class ConfineMouseCommand
    {
        private sealed class StubPlayInfo : ILocalUserPlayInfo
        {
            public Bindable<LocalUserPlayingState> State { get; } = new Bindable<LocalUserPlayingState>(LocalUserPlayingState.NotPlaying);

            public IBindable<LocalUserPlayingState> PlayingState => State;
        }

        public static void Run(string output)
        {
            const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-confine-mouse-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                var storage = new NativeStorage(dir);
                var framework = new FrameworkConfigManager(storage);
                var osu = new OsuConfigManager(storage);

                var stub = new StubPlayInfo();
                using var tracker = new ConfineMouseTracker();
                typeof(ConfineMouseTracker).GetMethod("load", flags)!.Invoke(tracker, new object[] { stub, framework, osu });

                T Field<T>(string name) => (T)(typeof(ConfineMouseTracker).GetField(name, flags)?.GetValue(tracker)
                                                 ?? throw new InvalidOperationException($"Missing tracker field {name}"));

                var frameworkConfine = Field<Bindable<ConfineMouseMode>>("frameworkConfineMode");
                var frameworkWindowMode = Field<Bindable<WindowMode>>("frameworkWindowMode");
                var frameworkMinimise = Field<Bindable<bool>>("frameworkMinimiseOnFocusLossInFullscreen");
                var osuConfine = Field<Bindable<OsuConfineMouseMode>>("osuConfineMode");

                // updateConfineMode returns early on a disabled bindable (platforms without confinement);
                // headless desktop config leaves it enabled, but enable it so the logic is exercised everywhere.
                if (frameworkConfine.Disabled)
                    frameworkConfine.Disabled = false;

                var update = typeof(ConfineMouseTracker).GetMethod("updateConfineMode", flags)
                             ?? throw new InvalidOperationException("Missing updateConfineMode");

                var windowModes = Enum.GetValues<WindowMode>();
                var playingStates = Enum.GetValues<LocalUserPlayingState>();
                var osuModes = Enum.GetValues<OsuConfineMouseMode>();

                var cases = new List<object>();
                foreach (var windowMode in windowModes)
                foreach (bool minimise in new[] { false, true })
                foreach (var playingState in playingStates)
                foreach (var osuMode in osuModes)
                {
                    stub.State.Value = playingState;
                    osuConfine.Value = osuMode;
                    frameworkMinimise.Value = minimise;
                    frameworkWindowMode.Value = windowMode;
                    update.Invoke(tracker, null);

                    cases.Add(new
                    {
                        window_mode = windowMode.ToString(),
                        minimise_on_focus_loss_in_fullscreen = minimise,
                        playing_state = playingState.ToString(),
                        osu_confine_mode = osuMode.ToString(),
                        framework_confine_mode = frameworkConfine.Value.ToString()
                    });
                }

                int expected = windowModes.Length * 2 * playingStates.Length * osuModes.Length;
                if (cases.Count != expected)
                    throw new InvalidOperationException($"Expected {expected} cases, got {cases.Count}.");

                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(output))!);
                File.WriteAllText(output, JsonSerializer.Serialize(new { schema = 1, lazer_version = LoadedMap.LazerVersion, cases }, new JsonSerializerOptions { WriteIndented = true }) + "\n");
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch { }
            }
        }
    }
}
