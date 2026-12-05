using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using osu.Framework.Graphics.Textures;

namespace LazerOracle
{
    /// <summary>
    /// Names the textures of sprites. osu-framework never sets <c>Texture.AssetName</c>, but a <c>TextureStore</c> keeps what it handed out under
    /// the lookup name (<c>textureCache</c>, key "name:wrap-S-T"). So the owner of a texture is found by looking it up in the caches of the
    /// stores that can serve sprites: lazer's resource stores and the skins' stores. Done at dump time, from a registry rebuilt for every
    /// snapshot (no change to lazer's code or timing).
    /// A <c>LargeTextureStore</c> returns a wrapper (<c>TextureWithRefCount</c>) around the cached texture; it shares the native texture,
    /// which is how it is found. Textures made by cropping or in code (glyph pages, white pixel, gradients) stay unnamed.
    /// </summary>
    public static class TextureNames
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
        private static readonly FieldInfo cacheField = typeof(TextureStore).GetField("textureCache", any) ?? throw new InvalidOperationException("TextureStore.textureCache not found");
        private static readonly PropertyInfo nativeProp = typeof(Texture).GetProperty("NativeTexture", any) ?? throw new InvalidOperationException("Texture.NativeTexture not found");

        private static readonly Dictionary<object, (string store, string name)> owners = new Dictionary<object, (string, string)>(ReferenceEqualityComparer.Instance);

        /// <summary>Rebuilds the registry from these stores (label, store). Call on the update thread, right before dumping.</summary>
        public static void Rebuild(IEnumerable<(string label, TextureStore store)> stores)
        {
            owners.Clear();

            foreach (var (label, store) in stores)
            {
                var cache = (Dictionary<string, Texture?>)cacheField.GetValue(store)!;
                KeyValuePair<string, Texture?>[] entries;
                lock (cache) entries = cache.ToArray();

                foreach (var (key, tex) in entries)
                {
                    if (tex == null) continue;
                    int w = key.LastIndexOf(":wrap-", StringComparison.Ordinal);
                    string name = w >= 0 ? key[..w] : key;
                    owners.TryAdd(tex, (label, name));

                    if (store is LargeTextureStore)
                    {
                        try { owners.TryAdd(nativeProp.GetValue(tex)!, (label, name)); } catch { }
                    }
                }
            }
        }

        public static (string store, string name)? Lookup(Texture t)
        {
            if (owners.TryGetValue(t, out var o)) return o;

            try
            {
                if (owners.TryGetValue(nativeProp.GetValue(t)!, out o)) return o;
            }
            catch { }

            return null;
        }
    }
}
