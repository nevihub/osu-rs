using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;
using osu.Framework.Graphics;
using osu.Framework.Graphics.Colour;
using osu.Framework.Graphics.Effects;
using osu.Framework.Graphics.Containers;
using osu.Framework.Graphics.Primitives;
using osu.Framework.Graphics.Sprites;
using osu.Framework.Graphics.Textures;
using osuTK;

namespace LazerOracle
{
    /// <summary>
    /// Writes a drawable and everything under it as one JSON line per drawable, in pre-order (= lazer's draw order:
    /// a parent before its children, children by Depth then insertion). Format: UiTreeCommand.cs / tools/lazer-oracle/README.md.
    /// Must run on the host's update thread, after the frame's layout (UpdateAfterChildren of the root game).
    /// </summary>
    public static class UiTreeDump
    {
        private const BindingFlags any = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;

        // CompositeDrawable.InternalChildren / AliveInternalChildren are protected.
        private static readonly PropertyInfo internalChildren = typeof(CompositeDrawable).GetProperty("InternalChildren", any)
                                                               ?? throw new InvalidOperationException("CompositeDrawable.InternalChildren not found");

        public static string TypeName(Type t)
        {
            string n = t.Name;
            int tick = n.IndexOf('`');
            return tick >= 0 ? n[..tick] : n;
        }

        /// <summary>Appends one line per drawable of the tree under <paramref name="root"/>.</summary>
        public static void Dump(Drawable root, int maxDepth, bool onlyPresent, List<string> lines)
        {
            walk(root, "0", 0, maxDepth, onlyPresent, lines);
        }

        /// <summary>Calls <paramref name="f"/> for the drawable and every drawable under it (all loaded children, alive or not).</summary>
        public static void Visit(Drawable root, Action<Drawable> f)
        {
            f(root);

            if (root is not CompositeDrawable comp)
                return;

            var children = (IReadOnlyList<Drawable>)internalChildren.GetValue(comp)!;

            for (int i = 0; i < children.Count; i++)
                Visit(children[i], f);
        }

        private static void walk(Drawable d, string path, int depth, int maxDepth, bool onlyPresent, List<string> lines)
        {
            lines.Add(JsonOut.Compact(w => node(w, d, path, depth)));

            if (d is not CompositeDrawable comp || depth >= maxDepth)
                return;

            var children = (IReadOnlyList<Drawable>)internalChildren.GetValue(comp)!;

            for (int i = 0; i < children.Count; i++)
            {
                Drawable c = children[i];

                if (onlyPresent && (!c.IsPresent || c.LoadState < LoadState.Ready))
                    continue;

                walk(c, path + "." + i, depth + 1, maxDepth, onlyPresent, lines);
            }
        }

        private static void node(Utf8JsonWriter w, Drawable d, string path, int depth)
        {
            w.WriteStartObject();
            w.WriteString("path", path);
            w.Int("depth", depth);
            w.WriteString("type", TypeName(d.GetType()));

            if (!string.IsNullOrEmpty(d.Name))
                w.WriteString("name", d.Name);

            w.WriteString("load_state", d.LoadState.ToString());

            if (d.LoadState < LoadState.Ready)
            {
                // not laid out yet: no meaningful numbers
                w.WriteEndObject();
                return;
            }

            w.WriteBoolean("present", d.IsPresent);
            w.WriteBoolean("alive", d.IsAlive);

            if (d.AlwaysPresent)
                w.WriteBoolean("always_present", true);

            fl(w, "alpha", d.Alpha);
            fl(w, "z", d.Depth);

            Quad q = d.ScreenSpaceDrawQuad;
            // corners in the order TL, TR, BR, BL (screen space = window pixels)
            w.WritePropertyName("quad");
            w.WriteStartArray();
            foreach (Vector2 p in new[] { q.TopLeft, q.TopRight, q.BottomRight, q.BottomLeft })
            {
                fv(w, p.X);
                fv(w, p.Y);
            }
            w.WriteEndArray();

            Vector2 ds = d.DrawSize;
            w.WritePropertyName("draw_size");
            w.WriteStartArray();
            fv(w, ds.X);
            fv(w, ds.Y);
            w.WriteEndArray();

            if (d.Scale != Vector2.One) vec(w, "scale", d.Scale);
            if (d.Rotation != 0) fl(w, "rotation", d.Rotation);
            if (d.Shear != Vector2.Zero) vec(w, "shear", d.Shear);

            vec(w, "position", d.Position);
            vec(w, "size", d.Size);
            w.WriteString("anchor", d.Anchor.ToString());
            w.WriteString("origin", d.Origin.ToString());

            if (d.RelativeSizeAxes != Axes.None) w.WriteString("relative_size_axes", d.RelativeSizeAxes.ToString());
            if (d.RelativePositionAxes != Axes.None) w.WriteString("relative_position_axes", d.RelativePositionAxes.ToString());
            if (d.FillMode != FillMode.Stretch) w.WriteString("fill_mode", d.FillMode.ToString());

            // the colour this drawable draws with: its own colour times every parent's, and the blending in force
            DrawColourInfo dci = d.DrawColourInfo;
            w.WritePropertyName("draw_colour");
            colour(w, dci.Colour);

            if (!d.Colour.HasSingleColour || d.Colour.TopLeft.SRGB != osuTK.Graphics.Color4.White)
            {
                w.WritePropertyName("colour");
                colour(w, d.Colour);
            }

            w.WriteString("blending", $"{dci.Blending.Source}/{dci.Blending.Destination}/{dci.Blending.RGBEquation}");

            if (d is CompositeDrawable cd)
            {
                if (cd.Masking)
                {
                    w.WriteBoolean("masking", true);
                    fl(w, "corner_radius", cd.CornerRadius);
                    if (cd.CornerExponent != 2f) fl(w, "corner_exponent", cd.CornerExponent);
                    if (cd.MaskingSmoothness != 1f) fl(w, "masking_smoothness", cd.MaskingSmoothness);

                    if (cd.BorderThickness > 0)
                    {
                        fl(w, "border_thickness", cd.BorderThickness);
                        w.WritePropertyName("border_colour");
                        colour(w, cd.BorderColour);
                    }
                }

                if (cd.EdgeEffect.Type != EdgeEffectType.None)
                {
                    EdgeEffectParameters e = cd.EdgeEffect;
                    w.WritePropertyName("edge_effect");
                    w.WriteStartObject();
                    w.WriteString("type", e.Type.ToString());
                    fl(w, "radius", e.Radius);
                    fl(w, "roundness", e.Roundness);
                    vec(w, "offset", e.Offset);
                    w.WritePropertyName("colour");
                    colour(w, e.Colour);
                    w.WriteBoolean("hollow", e.Hollow);
                    w.WriteEndObject();
                }

                if (cd is IBufferedContainer bc)
                {
                    // lazer's blur / grayscale: a Rust renderer without a blur pass cannot match these
                    w.WritePropertyName("buffered");
                    w.WriteStartObject();
                    vec(w, "blur_sigma", bc.BlurSigma);
                    fl(w, "grayscale", bc.GrayscaleStrength);
                    w.WriteEndObject();
                }

                if (cd.Padding.Equals(default(MarginPadding)) == false)
                {
                    MarginPadding p = cd.Padding;
                    w.WritePropertyName("padding");
                    w.WriteStartArray();
                    fv(w, p.Top); fv(w, p.Right); fv(w, p.Bottom); fv(w, p.Left);
                    w.WriteEndArray();
                }
            }

            // semantic identity of a drawable hit object (so a node can be matched by the object, not by its place in the tree)
            if (d is osu.Game.Rulesets.Objects.Drawables.DrawableHitObject dho && dho.HitObject != null)
            {
                var ho = dho.HitObject;
                w.WritePropertyName("hit_object");
                w.WriteStartObject();
                w.WriteString("type", TypeName(ho.GetType()));
                w.WriteNumber("start_time", ho.StartTime);
                if (ho is osu.Game.Rulesets.Osu.Objects.OsuHitObject oho)
                {
                    w.WriteNumber("combo_index", oho.ComboIndex);
                    w.WriteNumber("index_in_combo", oho.IndexInCurrentCombo);
                }
                w.WriteString("state", dho.State.Value.ToString());
                w.WriteString("result", dho.Result?.Type.ToString() ?? "");
                w.WriteEndObject();
            }

            if (d is osu.Framework.Graphics.Lines.Path smoothPath)
            {
                // slider bodies are meshes: the shape is the vertex list (in the path's own pixels) and the radius
                fl(w, "path_radius", smoothPath.PathRadius);
                w.WritePropertyName("path_vertices");
                w.WriteStartArray();
                foreach (Vector2 v in smoothPath.Vertices)
                {
                    fv(w, v.X);
                    fv(w, v.Y);
                }
                w.WriteEndArray();
            }

            if (d is SpriteText st)
            {
                w.WriteString("text", st.Text.ToString());
                w.WritePropertyName("font");
                w.WriteStartObject();
                w.WriteString("family", st.Font.Family ?? "");
                w.WriteString("weight", st.Font.Weight ?? "");
                fl(w, "size", st.Font.Size);
                if (st.Font.Italics) w.WriteBoolean("italics", true);
                if (st.Font.FixedWidth) w.WriteBoolean("fixed_width", true);
                w.WriteEndObject();
                if (st.Shadow)
                {
                    w.WritePropertyName("shadow");
                    w.WriteStartObject();
                    vec(w, "offset", st.ShadowOffset);
                    w.WritePropertyName("colour");
                    colour(w, (ColourInfo)(SRGBColour)st.ShadowColour);
                    w.WriteEndObject();
                }
                if (st.Spacing != Vector2.Zero) vec(w, "spacing", st.Spacing);
                if (st.AllowMultiline) w.WriteBoolean("multiline", true);
                if (st.Truncate) w.WriteBoolean("truncate", true);
            }
            else if (d is Sprite sp)
            {
                Texture? t = sp.Texture;

                if (t != null)
                {
                    w.WritePropertyName("texture");
                    w.WriteStartObject();
                    var named = TextureNames.Lookup(t);
                    w.WriteString("name", named?.name ?? t.AssetName ?? "");
                    if (named != null) w.WriteString("store", named.Value.store);
                    w.Int("width", t.Width);
                    w.Int("height", t.Height);
                    fl(w, "scale_adjust", t.ScaleAdjust);
                    w.WriteEndObject();
                }

                RectangleF tr = sp.DrawTextureRectangle;
                w.WritePropertyName("texture_rect");
                w.WriteStartArray();
                fv(w, tr.X); fv(w, tr.Y); fv(w, tr.Width); fv(w, tr.Height);
                w.WriteEndArray();
            }
            else if (d is osu.Game.Graphics.Backgrounds.Triangles tri)
            {
                // the older `Triangles` (the Triangles skin's TrianglesPiece): its particles are private state, read by reflection:
                // [x, y, scale, shade] of each, in draw order, as `parts` holds them
                var list = (System.Collections.IEnumerable?)typeof(osu.Game.Graphics.Backgrounds.Triangles).GetField("parts", any)?.GetValue(tri);

                if (list != null)
                {
                    w.WritePropertyName("triangle_particles");
                    w.WriteStartArray();

                    foreach (object part in list)
                    {
                        Type pt = part.GetType();
                        var pos = (Vector2)pt.GetField("Position")!.GetValue(part)!;
                        w.WriteStartArray();
                        fv(w, pos.X);
                        fv(w, pos.Y);
                        fv(w, (float)pt.GetField("Scale")!.GetValue(part)!);
                        fv(w, (float)pt.GetField("ColourShade")!.GetValue(part)!);
                        w.WriteEndArray();
                    }

                    w.WriteEndArray();
                }
            }

            w.WriteEndObject();
        }

        // non-finite floats (infinite size, NaN) are not JSON numbers: written as the strings "inf", "-inf", "nan"
        private static void fv(Utf8JsonWriter w, float v)
        {
            if (float.IsFinite(v)) w.FloatValue(v);
            else w.WriteStringValue(float.IsNaN(v) ? "nan" : v > 0 ? "inf" : "-inf");
        }

        private static void fl(Utf8JsonWriter w, string name, float v)
        {
            w.WritePropertyName(name);
            fv(w, v);
        }

        private static void vec(Utf8JsonWriter w, string name, Vector2 v)
        {
            w.WritePropertyName(name);
            w.WriteStartArray();
            fv(w, v.X);
            fv(w, v.Y);
            w.WriteEndArray();
        }

        /// <summary>[r,g,b,a] sRGB floats for one colour, or {tl,tr,bl,br} when the colour is a gradient.</summary>
        private static void colour(Utf8JsonWriter w, ColourInfo c)
        {
            if (c.HasSingleColour)
            {
                srgb(w, c.TopLeft);
                return;
            }

            w.WriteStartObject();
            w.WritePropertyName("tl"); srgb(w, c.TopLeft);
            w.WritePropertyName("tr"); srgb(w, c.TopRight);
            w.WritePropertyName("bl"); srgb(w, c.BottomLeft);
            w.WritePropertyName("br"); srgb(w, c.BottomRight);
            w.WriteEndObject();
        }

        private static void srgb(Utf8JsonWriter w, SRGBColour c)
        {
            w.WriteStartArray();
            fv(w, c.SRGB.R);
            fv(w, c.SRGB.G);
            fv(w, c.SRGB.B);
            fv(w, c.SRGB.A);
            w.WriteEndArray();
        }
    }
}
