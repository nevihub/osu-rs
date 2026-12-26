// Benchmark-only desktop entry point. Follows ppy/osu osu.Desktop/Program.cs (MIT).
using System;
using System.Linq;
using System.IO;
using System.Reflection;
using osu.Framework;
using osu.Framework.Platform;
using osu.Game;
[assembly: AssemblyVersion("2026.1204.0.0")]
static class Bench {
    [STAThread]
    public static int Main() {
        string dir = AppContext.BaseDirectory;
        string log = Path.Combine(dir, "PaceBench.log");
        try {
            if (!File.Exists(Path.Combine(dir,"framework.ini")) ||
                !File.ReadAllLines(Path.Combine(dir,"framework.ini")).Any(s => s.Trim() == "VolumeUniversal = 0"))
                throw new Exception("Muted portable copy required");
            AppDomain.CurrentDomain.SetData("REGEX_DEFAULT_MATCH_TIMEOUT", TimeSpan.FromMilliseconds(1000));
            using var host = Host.GetSuitableDesktopHost("osu", new HostOptions {
                IPCPipeName = OsuGame.IPC_PIPE_NAME, FriendlyGameName = OsuGameBase.GAME_NAME
            });
            if (!host.IsPrimaryInstance) throw new Exception("Another instance running");
            host.AllowBenchmarkUnlimitedFrames = true;
            var type = Assembly.LoadFrom(Path.Combine(dir, "osu!.dll")).GetType("osu.Desktop.OsuGameDesktop",true);
            var game = (osu.Framework.Game)Activator.CreateInstance(type, new object[]{ Array.Empty<string>() });
            using var timer = new System.Threading.Timer(_ => File.AppendAllText(log,
                $"{DateTime.Now:o} pid={Environment.ProcessId} unlimited={host.AllowBenchmarkUnlimitedFrames} draw={host.MaximumDrawHz} update={host.MaximumUpdateHz}\n"), null, 12000, System.Threading.Timeout.Infinite);
            host.Run(game);
            return 0;
        } catch(Exception ex) { File.AppendAllText(log, ex.ToString()+"\n"); return 1; }
    }
}
