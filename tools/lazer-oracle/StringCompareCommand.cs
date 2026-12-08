using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace LazerOracle
{
    /// <summary>
    /// <c>string-compare</c>: how lazer's song select orders the titles of two groups with equal <c>Order</c>
    /// (<c>BeatmapCarouselFilterGrouping</c>: <c>.ThenBy(g =&gt; g.Group.Title.ToString())</c>, that is <c>Comparer&lt;string&gt;.Default</c>
    /// on the thread's culture, which the framework sets from the system culture, <c>GameHost</c> locale setting).
    /// Input: a UTF-8 text file with one string per line. Output: the strings and, for every pair, the sign of the comparison
    /// (<c>matrix[i][j]</c> is the character <c>-</c>, <c>0</c> or <c>1</c>, the sign of the comparison of string i against string j), for the current culture
    /// and, to see whether the culture matters, for the invariant culture.
    /// </summary>
    public static class StringCompareCommand
    {
        public static void Run(string stringsPath, string outPath)
        {
            var strings = File.ReadAllLines(stringsPath, new UTF8Encoding(false)).Where(l => l.Length > 0).ToList();
            var current = CultureInfo.CurrentCulture;

            string[] matrixOf(CultureInfo culture)
            {
                var previous = CultureInfo.CurrentCulture;
                CultureInfo.CurrentCulture = culture;
                try
                {
                    var comparer = Comparer<string>.Default;
                    return strings.Select(a => new string(strings.Select(b =>
                    {
                        int c = comparer.Compare(a, b);
                        return c < 0 ? '-' : c > 0 ? '1' : '0';
                    }).ToArray())).ToArray();
                }
                finally { CultureInfo.CurrentCulture = previous; }
            }

            var header = new List<(string, string)>
            {
                ("schema", "1"),
                ("lazer_version", JsonOut.Str(LoadedMap.LazerVersion)),
                ("culture", JsonOut.Str(current.Name)),
                ("globalization_invariant_mode", JsonOut.Str(AppContext.TryGetSwitch("System.Globalization.Invariant", out var inv) && inv ? "true" : "false")),
                ("compare_info_version", JsonOut.Str(current.CompareInfo.Version.FullVersion.ToString("X") + "/" + current.CompareInfo.Version.SortId)),
                ("strings", JsonOut.StrArray(strings)),
                ("matrix_invariant", JsonOut.StrArray(matrixOf(CultureInfo.InvariantCulture))),
            };

            JsonOut.WriteFile(outPath, header, "matrix", matrixOf(current).Select(JsonOut.Str).ToList());
            Console.WriteLine($"string-compare: {strings.Count} strings, culture '{current.Name}' -> {outPath}");
        }
    }
}
