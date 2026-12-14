using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using osu.Desktop.Windows;
using osu.Framework.Bindables;
using osu.Framework.Configuration;
using osu.Framework.Platform;
using osu.Game.Configuration;
using osu.Game.Screens.Play;

namespace LazerOracle
{
    /// <summary>
    /// Recording stand-in for lazers `WindowsKey` hook (osu.Desktop/Windows/WindowsKey.cs): the decision under
    /// test is <see cref="GameplayWinKeyBlocker"/>'s, the low-level Windows hook itself never runs here.
    /// </summary>
    internal static class WindowsKeyStub
    {
        public static int DisableCalls;
        public static int EnableCalls;
        public static string Last = "";
    }
}

namespace osu.Desktop.Windows
{
    // The recording hook the real GameplayWinKeyBlocker.cs schedules (see WinKeyBlockerCommand).
    internal static class WindowsKey
    {
        internal static void Disable()
        {
            LazerOracle.WindowsKeyStub.DisableCalls++;
            LazerOracle.WindowsKeyStub.Last = "disable";
        }

        internal static void Enable()
        {
            LazerOracle.WindowsKeyStub.EnableCalls++;
            LazerOracle.WindowsKeyStub.Last = "enable";
        }
    }
}

namespace LazerOracle
{
    // `win-key-blocker -o out.json`: lazers real GameplayWinKeyBlocker (osu.Desktop/Windows/GameplayWinKeyBlocker.cs,
    // compiled verbatim from the pinned upstream source by the csproj Compile item - the osu.Desktop exe assembly is
    // not in the ppy.osu.Game NuGet the oracle runs) driven through a scripted sequence of playing state, window
    // active and the GameplayDisableWinKey setting, one bindable changing at a time. Its private load is wired by
    // reflection (as confine-mouse does for ConfineMouseTracker) over a stub ILocalUserPlayInfo and a real
    // OsuConfigManager bindable; the [Resolved] GameHost is a headless host whose InputThread scheduler is pumped
    // by hand, so every scheduled WindowsKey.Disable/Enable lands on the recording stub above after each step.
    // No Windows hook is installed and no window is created.
    internal static class WinKeyBlockerCommand
    {
        private sealed class StubPlayInfo : ILocalUserPlayInfo
        {
            public Bindable<LocalUserPlayingState> State { get; } = new Bindable<LocalUserPlayingState>(LocalUserPlayingState.NotPlaying);

            public IBindable<LocalUserPlayingState> PlayingState => State;
        }

        private sealed class FakeHost : HeadlessGameHost
        {
            public FakeHost()
                : base("lazer-oracle-win-key-" + Guid.NewGuid().ToString("N"), null, false)
            {
            }
        }

        public static void Run(string output)
        {
            const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
            string dir = Path.Combine(Path.GetTempPath(), "lazer-oracle-win-key-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(dir);
            try
            {
                using var host = new FakeHost();

                // The host was never Run, so its InputThread (created by Run) is installed by hand: a real
                // InputThread's Scheduler is pumped with Update() after each step to run what updateBlocking queued.
                var inputThread = new osu.Framework.Threading.InputThread();
                typeof(osu.Framework.Platform.GameHost).GetField("<InputThread>k__BackingField", flags)!.SetValue(host, inputThread);

                var storage = new NativeStorage(dir);
                var config = new OsuConfigManager(storage);
                var disableWinKey = config.GetBindable<bool>(OsuSetting.GameplayDisableWinKey);
                var stub = new StubPlayInfo();
                var isActive = (Bindable<bool>)host.IsActive;

                // Deterministic starting point: menus (NotPlaying), window inactive, setting off.
                stub.State.Value = LocalUserPlayingState.NotPlaying;
                isActive.Value = false;
                disableWinKey.Value = false;

                var blocker = new GameplayWinKeyBlocker();
                typeof(GameplayWinKeyBlocker).GetProperty("host", flags)!.SetValue(blocker, host);
                typeof(GameplayWinKeyBlocker).GetMethod("load", flags)!.Invoke(blocker, new object[] { stub, config });

                var steps = new List<object>();
                int stepIndex = 0;

                void Step(string label)
                {
                    int pumped = inputThread.Scheduler.Update();
                    var state = stub.State.Value;
                    steps.Add(new
                    {
                        step = stepIndex++,
                        label,
                        playing_state = state.ToString(),
                        in_gameplay = state != LocalUserPlayingState.NotPlaying,
                        in_break = state == LocalUserPlayingState.Break,
                        window_active = isActive.Value,
                        disable_win_key_setting = disableWinKey.Value,
                        last_action = WindowsKeyStub.Last,
                        blocked = WindowsKeyStub.Last == "disable",
                        pumped,
                        disable_calls_total = WindowsKeyStub.DisableCalls,
                        enable_calls_total = WindowsKeyStub.EnableCalls,
                    });
                }

                Step("load_in_menus_setting_off_window_inactive");

                // One bindable changes per step, so exactly one updateBlocking decision is queued per step.
                void SetPlaying(LocalUserPlayingState s) => stub.State.Value = s;

                disableWinKey.Value = true; Step("setting_on_in_menus");
                isActive.Value = true; Step("window_focused_in_menus");
                SetPlaying(LocalUserPlayingState.Playing); Step("playing_blocked");
                SetPlaying(LocalUserPlayingState.Break); Step("pause_or_break_releases");
                SetPlaying(LocalUserPlayingState.Playing); Step("playing_again_blocked");
                isActive.Value = false; Step("focus_loss_releases");
                isActive.Value = true; Step("focus_regained_blocked");
                disableWinKey.Value = false; Step("setting_off_releases");
                SetPlaying(LocalUserPlayingState.Break); Step("break_with_setting_off");
                SetPlaying(LocalUserPlayingState.NotPlaying); Step("results_or_menus_with_setting_off");
                isActive.Value = false; Step("focus_loss_with_setting_off");
                SetPlaying(LocalUserPlayingState.Playing); Step("playing_unfocused_setting_off");
                isActive.Value = true; Step("playing_focused_setting_off_still_released");
                disableWinKey.Value = true; Step("setting_on_while_playing_blocked");
                SetPlaying(LocalUserPlayingState.Break); Step("break_releases_again");
                disableWinKey.Value = false; Step("setting_off_during_break");
                SetPlaying(LocalUserPlayingState.Playing); Step("playing_with_setting_off");
                isActive.Value = false; Step("focus_loss_with_setting_off_playing");
                SetPlaying(LocalUserPlayingState.NotPlaying); Step("back_to_menus_setting_off_unfocused");

                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(output))!);
                File.WriteAllText(output, JsonSerializer.Serialize(new
                {
                    schema = 1,
                    lazer_version = LoadedMap.LazerVersion,
                    source = "real GameplayWinKeyBlocker.updateBlocking (osu.Desktop/Windows/GameplayWinKeyBlocker.cs:35-43, compiled verbatim from the pinned 2026.1203.0 upstream source) wired by its private load over a stub ILocalUserPlayInfo, a real OsuConfigManager GameplayDisableWinKey bindable and a headless GameHost IsActive; scheduled WindowsKey.Disable/Enable land on a recording stub (the Windows hook itself never runs) via a manually pumped real InputThread scheduler",
                    steps,
                }, new JsonSerializerOptions { WriteIndented = true }) + "\n");
            }
            finally
            {
                try { Directory.Delete(dir, true); } catch { }
            }
        }
    }
}
