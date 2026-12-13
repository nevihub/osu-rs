using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using System.Threading;
using osu.Framework.Bindables;
using osu.Game.Beatmaps;
using osu.Game.Configuration;
using osu.Game.Graphics.Carousel;
using osu.Game.Screens.Select;
using osu.Game.Screens.Select.Filter;

namespace LazerOracle
{
    // Drive the same carousel used by the F2 button, without drawing a screen or loading a user's database.
    // SongSelect.requestRecommendedSelection falls back to the first difficulty with no player recommender.
    public static class RandomSelectionCommand
    {
        private const BindingFlags fields = BindingFlags.NonPublic | BindingFlags.Instance;

        public static void Run(string outPath)
        {
            var cases = new List<object>();
            foreach (bool grouped in new[] { true, false })
            {
                // True random revisits the starting map. Rewind once, then switch to Never repeat.
                cases.Add(probe(grouped, 5, 52, "rnn-pn"));
                // Filter out the selected map, pick one, restore the list and rewind.
                cases.Add(probe(grouped, 5, 75, "phna-nn-"));
                cases.Add(probe(grouped, 1, 75, "pn-n", beforeFirstLayout: true));
                foreach (int count in new[] { 1, 5 })
                {
                    cases.Add(probe(grouped, count, 12345, "p-nnnnnnnnnn--nnnnnn"));
                    cases.Add(probe(grouped, count, 24680, "r-nnnnnnnnnn--nnnnnn"));
                    cases.Add(probe(grouped, count, 4386, "pnnrnn-npnnnn-rn-pnn"));
                }
            }

            File.WriteAllText(outPath, JsonSerializer.Serialize(new { schema = 1, lazer_version = LoadedMap.LazerVersion, cases },
                new JsonSerializerOptions { WriteIndented = true }) + "\n");
        }

        private static object probe(bool grouped, int count, int seed, string script, bool beforeFirstLayout = false)
        {
            var sets = new List<BeatmapSetInfo>();
            var maps = new List<CarouselItem>();
            for (int i = 0; i < count; i++)
            {
                var set = new BeatmapSetInfo { OnlineID = i + 1 };
                sets.Add(set);
                int difficulties = count == 1 ? 1 : 1 + i % 3;
                for (int j = 0; j < difficulties; j++)
                {
                    int id = maps.Count + 1;
                    var map = new BeatmapInfo { BeatmapSet = set, OnlineID = id, StarRating = id };
                    set.Beatmaps.Add(map);
                    maps.Add(new CarouselItem(map));
                }
            }

            GroupedBeatmap? requested = null;
            using var carousel = new BeatmapCarousel
            {
                RequestSelection = b => requested = b,
                RequestRecommendedSelection = bs => requested = bs.First(),
            };

            // Install the real grouping filter's output in place of the async database/filter pipeline.
            var criteria = new FilterCriteria { Group = GroupMode.None, Sort = grouped ? SortMode.Title : SortMode.Difficulty };
            typeof(BeatmapCarousel).GetProperty(nameof(BeatmapCarousel.Criteria))!.SetValue(carousel, criteria);
            var grouping = (BeatmapCarouselFilterGrouping)typeof(BeatmapCarousel).GetField("grouping", fields)!.GetValue(carousel)!;
            bool hideFirst = false;
            List<CarouselItem> filter()
            {
                var input = hideFirst ? maps.Skip(1).ToList() : maps;
                var result = grouping.Run(input, CancellationToken.None).GetAwaiter().GetResult();
                typeof(Carousel<BeatmapInfo>).GetField("carouselItems", fields)!.SetValue(carousel, result);
                typeof(BeatmapCarousel).GetMethod("HandleFilterCompleted", fields)!.Invoke(carousel, null);
                return result;
            }

            var items = filter();
            var algorithm = (Bindable<RandomSelectAlgorithm>)typeof(BeatmapCarousel).GetField("randomAlgorithm", fields)!.GetValue(carousel)!;
            // NextRandom tracks the selected *item*, resolved on the next layout after the model changes.
            var refresh = typeof(Carousel<BeatmapInfo>).GetMethod("refreshAfterSelection", fields)!;
            var selectedItem = typeof(Carousel<BeatmapInfo>).GetProperty("CurrentSelectionItem", fields)!;
            carousel.CurrentGroupedBeatmap = items.Select(i => i.Model).OfType<GroupedBeatmap>().First();
            int initial = carousel.CurrentGroupedBeatmap.Beatmap.OnlineID;
            UiTreeCommand.SeedFrameworkRng(seed);

            var actions = new List<object>();
            foreach (char c in script)
            {
                switch (c)
                {
                    case 'p':
                        algorithm.Value = RandomSelectAlgorithm.RandomPermutation;
                        continue;
                    case 'r':
                        algorithm.Value = RandomSelectAlgorithm.Random;
                        continue;
                    case 'h':
                    case 'a':
                        hideFirst = c == 'h';
                        filter();
                        continue;
                }

                bool layout = !beforeFirstLayout || actions.Count > 0;
                if (layout)
                    refresh.Invoke(carousel, null);
                var selected = selectedItem.GetValue(carousel) as CarouselItem;
                bool filteredOut = hideFirst && carousel.CurrentGroupedBeatmap.Beatmap.OnlineID == 1;
                if (filteredOut || !layout ? selected != null : !Equals(selected?.Model, carousel.CurrentGroupedBeatmap))
                    throw new InvalidOperationException("The fixture lost its carousel selection.");
                requested = null;
                bool success = c == 'n' ? carousel.NextRandom() : carousel.PreviousRandom();
                if (success != (requested != null))
                    throw new InvalidOperationException("Carousel success disagrees with the selection request.");
                if (requested != null)
                    carousel.CurrentGroupedBeatmap = requested;
                actions.Add(new
                {
                    algorithm = algorithm.Value.ToString(),
                    hide_first = hideFirst,
                    layout,
                    current_item = selected != null,
                    previous = c == '-',
                    success,
                    selected = carousel.CurrentGroupedBeatmap.Beatmap.OnlineID,
                });
            }

            return new
            {
                grouped = grouping.BeatmapSetsGroupedTogether, seed, initial,
                sets = sets.Select(s => s.Beatmaps.Select(m => m.OnlineID).ToArray()).ToArray(),
                actions,
            };
        }
    }
}
