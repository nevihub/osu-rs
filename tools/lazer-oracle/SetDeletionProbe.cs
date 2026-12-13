using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Game.Beatmaps;
using osu.Game.Screens.Select;

namespace LazerOracle
{
    /// The actual visible carousel and live Realm query are independent. Capture
    /// both, so a row disappearing without a delete (or vice versa) shows up.
    internal static class SetDeletionProbe
    {
        public static string Snapshot(Drawable screen, IEnumerable<BeatmapSetInfo> available, string selected)
        {
            var panels = new List<string>();
            UiTreeDump.Visit(screen, d =>
            {
                if (d is PanelBeatmapSet { IsPresent: true } p && p.Item?.Model is GroupedBeatmapSet set)
                    panels.Add(set.BeatmapSet.Beatmaps.First().MD5Hash);
            });
            return JsonOut.Str("deletion") + ": " + JsonSerializer.Serialize(new
            {
                selected,
                panels = panels.OrderBy(x => x),
                usable = available.Select(s => s.Beatmaps.First().MD5Hash).OrderBy(x => x)
            });
        }
    }
}
