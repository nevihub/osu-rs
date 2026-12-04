// Extracts the few lazer resources osu-app can use (fonts and gameplay textures) from the user's NuGet copy of
// osu.Game.Resources.dll into an output folder (default: <repo>/.assets/lazer). Reads the DLL, writes only
// into the output folder. The files are not open-licence: the output folder is git-ignored; never commit it.
//
// usage: extract-lazer-assets <osu.Game.Resources.dll> <out dir> [--list] [--filter text]...
using System.Reflection;

var a = args.ToList();
if (a.Count < 2) { Console.Error.WriteLine("usage: extract-lazer-assets <dll> <out dir> [--list] [--filter text]..."); return 2; }
string dll = a[0], outDir = a[1];
bool list = a.Contains("--list");
var filters = new List<string>();
for (int i = 2; i < a.Count; i++) if (a[i] == "--filter" && i + 1 < a.Count) filters.Add(a[++i]);
if (filters.Count == 0) filters.AddRange(new[] { "Fonts/Torus/", "Fonts/Venera/", "Textures.Gameplay.osu.", "Textures/Gameplay/osu/", "Cursor", "Gameplay/osu" });

var asm = Assembly.LoadFrom(dll);
int n = 0;
foreach (var name in asm.GetManifestResourceNames())
{
    if (list) { Console.WriteLine(name); continue; }
    if (!filters.Any(f => name.Contains(f, StringComparison.OrdinalIgnoreCase))) continue;
    using var s = asm.GetManifestResourceStream(name)!;
    // Resource names look like osu.Game.Resources.Fonts.Torus.Torus-Bold.fnt; keep everything after the
    // assembly's root namespace as the file name.
    var rel = name.StartsWith("osu.Game.Resources.") ? name["osu.Game.Resources.".Length..] : name;
    var path = Path.Combine(outDir, rel);
    Directory.CreateDirectory(Path.GetDirectoryName(path)!);
    using var f = File.Create(path);
    s.CopyTo(f);
    n++;
}
if (!list) Console.WriteLine($"wrote {n} files to {outDir}");
return 0;
