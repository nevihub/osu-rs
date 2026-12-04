// Extracts the few lazer resources osu-app can use (fonts and gameplay textures) from the user's NuGet copy of
// osu.Game.Resources.dll into an output folder (default: <repo>/.assets/lazer). Reads the DLL, writes only
// into the output folder. The files are not open-licence: the output folder is git-ignored; never commit it.
//
// It also writes lazer's built-in classic skin (the resources under Skins/Legacy: images with their `@2x` names
// and the sounds) to a second folder, by default <out dir>/../lazer-classic. osu-app gives that folder to osu-skin
// as the fall-back layer behind the user's skin.
//
// usage: extract-lazer-assets <osu.Game.Resources.dll> <out dir> [--list] [--filter text]... [--classic-dir <dir>]
using System.Reflection;

var a = args.ToList();
if (a.Count < 2) { Console.Error.WriteLine("usage: extract-lazer-assets <dll> <out dir> [--list] [--filter text]... [--classic-dir <dir>]"); return 2; }
string dll = a[0], outDir = a[1];
bool list = a.Contains("--list");
var filters = new List<string>();
string? classicDir = null;
for (int i = 2; i < a.Count; i++)
{
    if (a[i] == "--filter" && i + 1 < a.Count) filters.Add(a[++i]);
    else if (a[i] == "--classic-dir" && i + 1 < a.Count) classicDir = a[++i];
}
classicDir ??= Path.Combine(Path.GetFullPath(Path.Combine(outDir, "..")), "lazer-classic");
const string ClassicPrefix = "osu.Game.Resources.Skins.Legacy.";
if (filters.Count == 0) filters.AddRange(new[] { "Fonts/Torus/", "Fonts/Venera/", "Textures.Gameplay.osu.", "Textures/Gameplay/osu/", "Cursor", "Gameplay/osu" });

var asm = Assembly.LoadFrom(dll);
int n = 0, classic = 0;
foreach (var name in asm.GetManifestResourceNames())
{
    if (list) { Console.WriteLine(name); continue; }
    if (name.StartsWith(ClassicPrefix, StringComparison.Ordinal))
    {
        // lazer: DefaultLegacySkin reads these through its `Skins/Legacy` store; the file name is the text after the prefix.
        var cpath = Path.Combine(classicDir, name[ClassicPrefix.Length..]);
        Directory.CreateDirectory(Path.GetDirectoryName(cpath)!);
        using var cs = asm.GetManifestResourceStream(name)!;
        using var cf = File.Create(cpath);
        cs.CopyTo(cf);
        classic++;
        continue;
    }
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
if (!list) Console.WriteLine($"wrote {n} files to {outDir} and {classic} classic skin files to {classicDir}");
return 0;
