using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using HarmonyLib;
using osu.Framework.Graphics.Textures;
using osu.Framework.IO.Stores;

namespace LazerOracle
{
    /// <summary>
    /// Debug switch <c>ORACLE_ATLAS_LOG=&lt;file&gt;</c> (off by default; changes nothing in a normal run): one JSON line per texture that a
    /// <see cref="TextureAtlas"/> hands out, in the order <c>TextureAtlas.Add</c> ran: a sequence number, the thread, the atlas (an id by first
    /// appearance), the backing page (the native texture, an id by first appearance), the texture's lookup name when a <see cref="TextureStore"/>
    /// asked for it (a glyph is "Fonts/Torus/Torus-Regular/A"), its size, its wrap modes and its position in the page.
    /// Observing only: a postfix on <c>TextureAtlas.Add</c> and a prefix/postfix pair on <c>TextureStore.get</c> that notes the name asked for.
    /// It tells which texture sits where in lazer's atlas, which depends on the order in which the game loaded textures.
    /// </summary>
    public static class UiAtlasLog
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly;

        private static string? path;
        private static readonly object gate = new object();
        private static int seq;
        private static readonly Dictionary<object, int> atlasIds = new Dictionary<object, int>(ReferenceEqualityComparer.Instance);
        private static readonly Dictionary<object, int> pageIds = new Dictionary<object, int>(ReferenceEqualityComparer.Instance);

        [ThreadStatic]
        private static Stack<(string name, string store)>? names;

        private static PropertyInfo? nativeProp;
        private static FieldInfo? boundsField;

        public static void InstallIfRequested()
        {
            if (Environment.GetEnvironmentVariable("ORACLE_ATLAS_LOG") is not { Length: > 0 } file) return;

            path = Path.GetFullPath(file);
            System.IO.File.WriteAllText(path, "");
            nativeProp = typeof(Texture).GetProperty("NativeTexture", BindingFlags.NonPublic | BindingFlags.Instance) ?? throw new InvalidOperationException("Texture.NativeTexture not found");
            boundsField = typeof(TextureRegion).GetField("bounds", BindingFlags.NonPublic | BindingFlags.Instance) ?? throw new InvalidOperationException("TextureRegion.bounds not found");

            var harmony = new Harmony("lazer-oracle.atlas-log");
            harmony.Patch(typeof(TextureAtlas).GetMethod("Add", any) ?? throw new InvalidOperationException("TextureAtlas.Add not found"),
                postfix: new HarmonyMethod(typeof(UiAtlasLog), nameof(addPostfix)));
            harmony.Patch(typeof(TextureStore).GetMethod("get", BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly) ?? throw new InvalidOperationException("TextureStore.get not found"),
                prefix: new HarmonyMethod(typeof(UiAtlasLog), nameof(getPrefix)),
                finalizer: new HarmonyMethod(typeof(UiAtlasLog), nameof(getFinalizer)));
        }

        private static void getPrefix(TextureStore __instance, string name) => (names ??= new Stack<(string, string)>()).Push((name, __instance is FontStore ? "fonts" : "textures"));

        private static void getFinalizer() => names?.Pop();

        private static int id(Dictionary<object, int> map, object o)
        {
            if (!map.TryGetValue(o, out int i)) map[o] = i = map.Count;
            return i;
        }

        private static void addPostfix(TextureAtlas __instance, int width, int height, WrapMode wrapModeS, WrapMode wrapModeT, Texture? __result)
        {
            if (path == null) return;

            (string name, string store) = names is { Count: > 0 } ? names.Peek() : ("", "");
            var sb = new StringBuilder();

            lock (gate)
            {
                sb.Append("{\"seq\":").Append(seq++)
                    .Append(",\"thread\":").Append(Environment.CurrentManagedThreadId)
                    .Append(",\"atlas\":").Append(id(atlasIds, __instance))
                    .Append(",\"store\":\"").Append(store).Append("\"")
                    .Append(",\"name\":").Append(System.Text.Json.JsonSerializer.Serialize(name))
                    .Append(",\"w\":").Append(width).Append(",\"h\":").Append(height)
                    .Append(",\"wrap_s\":\"").Append(wrapModeS).Append("\",\"wrap_t\":\"").Append(wrapModeT).Append('"');

                if (__result == null)
                    sb.Append(",\"page\":null");
                else
                {
                    var native = nativeProp!.GetValue(__result)!;
                    var b = (osu.Framework.Graphics.Primitives.RectangleI)boundsField!.GetValue(__result)!;
                    int x = b.X, y = b.Y;
                    sb.Append(",\"page\":").Append(id(pageIds, native)).Append(",\"x\":").Append(x).Append(",\"y\":").Append(y);
                }

                sb.Append("}\n");
                System.IO.File.AppendAllText(path, sb.ToString());
            }
        }

        /// <summary>
        /// <c>atlas-mip-probe</c>: what Direct3D11 (the renderer lazer's windows run here) makes of <c>CommandList.GenerateMipmaps</c>, the call
        /// <c>VeldridTexture.Upload</c> makes for atlas pages. Fills a texture with seeded random RGBA8, generates the whole mip chain on the GPU, reads
        /// levels 1..4 back and compares each with a 2x2 box average of the level above, as it came back, under several roundings. Writes a JSON summary.
        /// </summary>
        public static void RunMipProbe(string outPath)
        {
            const int size = 256;
            var rng = new Random(12345);
            var data = new byte[size * size * 4];
            rng.NextBytes(data);

            // ORACLE_MIP_TIES=1: every 2x2 cell sums to 4k+2 (an exact tie between two output values) for every k in 0..254
            if (Environment.GetEnvironmentVariable("ORACLE_MIP_TIES") == "1")
                for (int cy = 0; cy < size / 2; cy++)
                for (int cx = 0; cx < size / 2; cx++)
                for (int c = 0; c < 4; c++)
                {
                    int k = ((cy * (size / 2) + cx) * 4 + c) % 255;
                    int[] v = k == 254 ? new[] { 254, 254, 255, 255 } : new[] { k, k, k, k + 2 };
                    for (int i = v.Length - 1; i > 0; i--) { int j = rng.Next(i + 1); (v[i], v[j]) = (v[j], v[i]); }
                    for (int i = 0; i < 4; i++) data[(((cy * 2 + i / 2) * size) + cx * 2 + i % 2) * 4 + c] = (byte)v[i];
                }

            using var dev = global::Veldrid.GraphicsDevice.CreateD3D11(new global::Veldrid.GraphicsDeviceOptions());
            var f = dev.ResourceFactory;
            var fmt = global::Veldrid.PixelFormat.R8G8B8A8UNorm;
            using var tex = f.CreateTexture(global::Veldrid.TextureDescription.Texture2D(size, size, 9, 1, fmt,
                global::Veldrid.TextureUsage.Sampled | global::Veldrid.TextureUsage.RenderTarget | global::Veldrid.TextureUsage.GenerateMipmaps));
            dev.UpdateTexture(tex, data, 0, 0, 0, size, size, 1, 0, 0);
            using var cl = f.CreateCommandList();
            cl.Begin();
            cl.GenerateMipmaps(tex);
            cl.End();
            dev.SubmitCommands(cl);
            dev.WaitForIdle();

            var levels = new List<byte[]> { data };

            for (int level = 1; level <= 4; level++)
            {
                uint w = (uint)(size >> level);
                using var staging = f.CreateTexture(global::Veldrid.TextureDescription.Texture2D(w, w, 1, 1, fmt, global::Veldrid.TextureUsage.Staging));
                cl.Begin();
                cl.CopyTexture(tex, 0, 0, 0, (uint)level, 0, staging, 0, 0, 0, 0, 0, w, w, 1, 1);
                cl.End();
                dev.SubmitCommands(cl);
                dev.WaitForIdle();
                var mr = dev.Map(staging, global::Veldrid.MapMode.Read, 0);
                var bytes = new byte[w * w * 4];

                for (int y = 0; y < w; y++)
                    System.Runtime.InteropServices.Marshal.Copy(mr.Data + y * (int)mr.RowPitch, bytes, y * (int)w * 4, (int)w * 4);

                dev.Unmap(staging, 0);
                levels.Add(bytes);
            }

            for (int level = 0; level < levels.Count; level++)
                System.IO.File.WriteAllBytes($"{outPath}.l{level}.bin", levels[level]);

            var sb = new StringBuilder("{\"adapter\":").Append(System.Text.Json.JsonSerializer.Serialize(dev.BackendType.ToString())).Append(",\"levels\":[");

            for (int level = 1; level <= 4; level++)
            {
                var src = levels[level - 1];
                var gpu = levels[level];
                int sw = size >> (level - 1), w = size >> level;
                // difference of the GPU value to the exact average (in quarters: sum - 4 * gpu), as a histogram
                var hist = new SortedDictionary<int, int>();
                int mismatchRound = 0, mismatchFloor = 0, mismatchCeil = 0;

                for (int y = 0; y < w; y++)
                for (int x = 0; x < w; x++)
                for (int c = 0; c < 4; c++)
                {
                    int sum = src[((2 * y) * sw + 2 * x) * 4 + c] + src[((2 * y) * sw + 2 * x + 1) * 4 + c]
                              + src[((2 * y + 1) * sw + 2 * x) * 4 + c] + src[((2 * y + 1) * sw + 2 * x + 1) * 4 + c];
                    int g = gpu[(y * w + x) * 4 + c];
                    hist[sum - 4 * g] = hist.GetValueOrDefault(sum - 4 * g) + 1;
                    if ((sum + 2) / 4 != g) mismatchRound++;
                    if (sum / 4 != g) mismatchFloor++;
                    if ((sum + 3) / 4 != g) mismatchCeil++;
                }

                if (level > 1) sb.Append(',');
                sb.Append("{\"level\":").Append(level).Append(",\"size\":").Append(w).Append(",\"mismatch_round_half_up\":").Append(mismatchRound)
                    .Append(",\"mismatch_floor\":").Append(mismatchFloor).Append(",\"mismatch_ceil\":").Append(mismatchCeil)
                    .Append(",\"sum_minus_4gpu\":{");
                sb.Append(string.Join(",", hist.Select(kv => $"\"{kv.Key}\":{kv.Value}")));
                sb.Append("}}");
            }

            sb.Append("]}\n");
            System.IO.File.WriteAllText(outPath, sb.ToString());
        }
    }
}
