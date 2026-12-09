using System;
using System.Drawing;
using System.Linq;

namespace LazerOracle
{
    /// <summary>
    /// <c>fps-counter</c>: the draw tree of lazer's <c>FPSCounter</c> and <c>FPSCounterTooltip</c>
    /// (the <c>fps-counter</c> target of <c>UiTreeCommand</c>: <c>OsuSetting.ShowFpsDisplay</c> on, the counter
    /// anchored BottomRight with margin 5 as <c>OsuGame</c> places it, the tooltip above it), at 1920x1080,
    /// snapshots at 0, 1000 and 3000 ms on the stepped host (step 4 ms). Made twice; the two runs agree
    /// everywhere except the numbers the counter and tooltip read from the host threads' real clocks
    /// (the two counter texts and the tooltip's rows), which the Rust test (`fps_counter.rs`) normalises.
    /// </summary>
    public static class FpsCounterCommand
    {
        public static void Run(string outPath)
        {
            UiTreeCommand.Run("fps-counter", null, new Size(1920, 1080), new double[] { 0, 1000, 3000 }, 4, 1000, false, "argon", outPath, false, "d3d11", "hidden", null, false, null);
            Console.WriteLine($"fps-counter: -> {outPath}");
        }
    }
}
