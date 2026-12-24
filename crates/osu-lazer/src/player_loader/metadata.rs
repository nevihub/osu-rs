//! `BeatmapMetadataDisplay`: the title, artist, cover, difficulty, star rating, source / mapper lines and the mods of the map being
//! loaded, in the middle of the loader.
//!
//! lazer: osu.Game/Screens/Play/BeatmapMetadataDisplay.cs BeatmapMetadataDisplay (load, LoadComplete, Loading, UserBlocked)
//! lazer: osu.Game/Graphics/Containers/LogoTrackingContainer.cs InternalFacade

use super::events::LoaderBeatmap;
use super::widgets::{pink_darker, Env, LoadingLayer};
use crate::hud::mods::ModDisplay;
use crate::hud::textures::HudTextures;
use crate::main_menu::beat::BeatSource;
use crate::report::Reporter;
use crate::song_select::star::{StarRatingDisplay, StarRatingDisplaySize};
use crate::song_select::ui::*;
use crate::text::init_osu_sprite_text;
use osu_ui::*;

/// The nodes and state of one `BeatmapMetadataDisplay`.
pub struct MetadataDisplay {
    pub root: NodeId,
    /// the flow that holds everything (the logo's facade is its first child)
    pub flow: NodeId,
    /// `LogoTrackingContainer.LogoFacade`
    pub facade: NodeId,
    pub cover: NodeId,
    pub loading: LoadingLayer,
    blocking: NodeId,
    version_flow: NodeId,
    star: StarRatingDisplay,
    star_circulars: Circulars,
    mod_display: NodeId,
    beatmap: LoaderBeatmap,
    loaded: bool,
    user_blocked: bool,
}

/// `OsuFont.GetFont(size: size, italics: true)`
fn italic(size: f32) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, FontWeight::Medium, true, false)
}

impl MetadataDisplay {
    /// `new BeatmapMetadataDisplay(beatmap, mods, logoFacade) { Alpha = 0 }` in `parent`, `load` done. `loading` is `Loading = true`
    /// (the screen's `contentIn` / the end of `load`).
    pub fn new(tree: &mut Tree, env: &Env, parent: NodeId, beatmap: &LoaderBeatmap, glyphs: &Glyphs, textures: &HudTextures, cover: Option<Texture>) -> MetadataDisplay {
        let root = named(tree, parent, "BeatmapMetadataDisplay");
        tree.set_alpha(root, 0.0);
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_auto_size_axes(root, Axes::BOTH);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_anchor(flow, Anchor::TOP_CENTRE);
        tree.set_origin(flow, Anchor::TOP_CENTRE);
        tree.set_direction(flow, FillDirection::Vertical);
        // `logoFacade.With(d => { Anchor = Origin = TopCentre })`: the `InternalFacade`, a drawable without size until a logo tracks it
        let facade = tree.add(flow, Kind::Container);
        tree.set_type_name(facade, "InternalFacade");
        tree.set_anchor(facade, Anchor::TOP_CENTRE);
        tree.set_origin(facade, Anchor::TOP_CENTRE);

        let title = text(tree, flow, &beatmap.title, italic(36.0));
        tree.set_anchor(title, Anchor::TOP_CENTRE);
        tree.set_origin(title, Anchor::TOP_CENTRE);
        tree.set_margin(title, MarginPadding { top: 15.0, ..MarginPadding::default() });
        let artist = text(tree, flow, &beatmap.artist, italic(26.0));
        tree.set_anchor(artist, Anchor::TOP_CENTRE);
        tree.set_origin(artist, Anchor::TOP_CENTRE);

        let cover_box = tree.add(flow, Kind::Container);
        tree.set_size(cover_box, v2(300.0, 60.0));
        tree.set_margin(cover_box, MarginPadding { left: 10.0, right: 10.0, top: 10.0, bottom: 10.0 });
        tree.set_anchor(cover_box, Anchor::TOP_CENTRE);
        tree.set_origin(cover_box, Anchor::TOP_CENTRE);
        tree.set_corner_radius(cover_box, 10.0);
        tree.set_masking(cover_box, true);
        let sprite = tree.add(cover_box, Kind::Sprite);
        tree.set_relative_size_axes(sprite, Axes::BOTH);
        tree.set_size(sprite, v2(1.0, 1.0));
        tree.set_anchor(sprite, Anchor::CENTRE);
        tree.set_origin(sprite, Anchor::CENTRE);
        tree.set_fill_mode(sprite, FillMode::Fill);
        tree.set_texture(sprite, cover);
        // `Loading = true` at the end of `load`
        let loading = LoadingLayer::new(tree, env, cover_box, true);
        let blocking = tree.add(cover_box, Kind::Container);
        tree.set_relative_size_axes(blocking, Axes::BOTH);
        tree.set_size(blocking, v2(1.0, 1.0));
        tree.set_alpha(blocking, 0.0);
        let b = fill_box(tree, blocking);
        tree.set_colour(b, ColourInfo::from_color4(pink_darker()));
        tree.set_alpha(b, 0.5);
        let paused = text(tree, blocking, "Loading paused...", font(Typeface::Torus, 18.0, FontWeight::SemiBold));
        tree.set_anchor(paused, Anchor::CENTRE);
        tree.set_origin(paused, Anchor::CENTRE);

        let version_flow = tree.add(flow, Kind::FillFlow);
        tree.set_auto_size_axes(version_flow, Axes::BOTH);
        tree.set_anchor(version_flow, Anchor::TOP_CENTRE);
        tree.set_origin(version_flow, Anchor::TOP_CENTRE);
        tree.set_direction(version_flow, FillDirection::Vertical);
        tree.set_spacing(version_flow, v2(5.0, 5.0));
        tree.set_margin(version_flow, MarginPadding { bottom: 40.0, ..MarginPadding::default() });
        let diff = text(tree, version_flow, &beatmap.difficulty_name, italic(26.0));
        tree.set_anchor(diff, Anchor::TOP_CENTRE);
        tree.set_origin(diff, Anchor::TOP_CENTRE);
        let star_circulars = Circulars::default();
        let star = StarRatingDisplay::new(tree, version_flow, glyphs, &star_circulars, StarRatingDisplaySize::Regular, false);
        // `StarRatingDisplay`'s `LoadComplete` (the colours and the text from `Current`) only runs once the display is reached by an
        // update, which is when it is first shown: until then it has its constructor's values. Put back what `new` did at once.
        {
            let circle = tree.node(star.root).children[0];
            let parts = tree.node(circle).children.clone();
            tree.set_colour(parts[0], ColourInfo::from_color4(Color4::WHITE));
            let grid = tree.node(parts[1]).children.clone();
            let icon = tree.node(grid[0]).children[0];
            tree.set_colour(icon, ColourInfo::from_color4(Color4::WHITE));
            let label = tree.node(grid[2]).children[0];
            tree.set_text(label, "");
        }
        tree.set_alpha(star.root, 0.0);
        tree.set_anchor(star.root, Anchor::TOP_CENTRE);
        tree.set_origin(star.root, Anchor::TOP_CENTRE);

        // the source / mapper lines
        let grid = tree.add(flow, Kind::Grid);
        tree.set_anchor(grid, Anchor::TOP_CENTRE);
        tree.set_origin(grid, Anchor::TOP_CENTRE);
        tree.set_auto_size_axes(grid, Axes::BOTH);
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE, Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::AUTO_SIZE]);
        let rows = [("Source", if beatmap.source.is_empty() { "-" } else { beatmap.source.as_str() }), ("Mapper", if beatmap.mapper.is_empty() { "-" } else { beatmap.mapper.as_str() })];
        for (r, (label, info)) in rows.into_iter().enumerate() {
            let l = tree.add_grid_cell(grid, r, 0, Kind::Text);
            init_osu_sprite_text(tree, l);
            tree.set_type_name(l, "MetadataLineLabel");
            tree.set_anchor(l, Anchor::TOP_RIGHT);
            tree.set_origin(l, Anchor::TOP_RIGHT);
            tree.set_margin(l, MarginPadding { right: 5.0, ..MarginPadding::default() });
            tree.set_colour(l, ColourInfo::from_color4(Color4::new(0.8, 0.8, 0.8, 1.0)));
            tree.set_text(l, label);
            let i = tree.add_grid_cell(grid, r, 1, Kind::Text);
            init_osu_sprite_text(tree, i);
            tree.set_type_name(i, "MetadataLineInfo");
            tree.set_margin(i, MarginPadding { left: 5.0, ..MarginPadding::default() });
            tree.set_text(i, info);
        }
        // `new ModDisplay { Current = mods }`: the icons are added when the display loads (`Current` is bound in its `LoadComplete`)
        let md = ModDisplay::add_with_mods(tree, flow, &[], textures, true, true);
        Self::style_mod_display(tree, &md, env);
        MetadataDisplay {
            root,
            flow,
            facade,
            cover: sprite,
            loading,
            blocking,
            version_flow,
            star,
            star_circulars,
            mod_display: md.root,
            beatmap: beatmap.clone(),
            loaded: false,
            user_blocked: false,
        }
    }

    /// The placement the metadata display gives its `ModDisplay` (`Anchor = Origin = TopCentre`, `Margin = { Top = 20 }`), and the
    /// contracted spacing of `ModDisplay.LoadComplete` (the HUD's expand and contract animations do not apply here).
    fn style_mod_display(tree: &mut Tree, md: &ModDisplay, _env: &Env) {
        // `new ModDisplay { ... }` shows the extended information: the extender behind the text and the two icons of the
        // settings marker are built by the icons themselves (`hud::mods::mod_icon`, lazers ModIcon), so nothing is added here.
        tree.set_anchor(md.root, Anchor::TOP_CENTRE);
        tree.set_origin(md.root, Anchor::TOP_CENTRE);
        tree.set_margin(md.root, MarginPadding { top: 20.0, ..MarginPadding::default() });
        tree.clear_transforms(md.flow, None);
        tree.clear_transforms(md.root, None);
        tree.set_spacing(md.flow, v2(-25.0, -25.0));
        tree.set_alpha(md.root, 1.0);
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// `LoadComplete` (the first update while the display is present): the mods' icons, the star rating, the spinner.
    pub fn load_complete(&mut self, tree: &mut Tree, env: &Env, textures: &HudTextures) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.loading.load_complete(tree);
        // `Current` bound to the mods: the icons are made
        let old = self.mod_display;
        env.circulars.forget_subtree(tree, old);
        tree.remove(old);
        // lazer: ModDisplay.updateDisplay adds a `ModIcon` per mod, each carrying its
        // `ExtendedIconInformation` and non-default-settings marker.
        let md = ModDisplay::add_with_mods(tree, self.flow, &self.beatmap.mods.clone(), textures, true, true);
        Self::style_mod_display(tree, &md, env);
        self.mod_display = md.root;
    }

    /// `starDifficulty.BindValueChanged(...)`, when the difficulty cache has the rating (it computes in the background): the rating is
    /// shown, `versionFlow.AutoSizeDuration = 300` (OutQuint) and `starRatingDisplay.FadeIn(300, InQuint)`.
    pub fn set_star_rating(&mut self, tree: &mut Tree, stars: f64) {
        let now = tree.time_of(self.root);
        self.star.set_current(tree, stars, now);
        tree.apply_op(self.star.root, Op::FadeIn { duration: 300.0, easing: Easing::InQuint });
        tree.set_auto_size_duration(self.version_flow, 300.0);
        tree.set_auto_size_easing(self.version_flow, Easing::OutQuint);
    }

    // lazer: BeatmapMetadataDisplay.cs BeatmapMetadataDisplay.LoadComplete
    /// The initial binding runs before the rating's first clock update. Its 300 ms fade
    /// has already elapsed when the metadata becomes visible after the 500 ms lead-in.
    pub fn show_cached_rating(&mut self, tree: &mut Tree, stars: f64) {
        self.set_star_rating(tree, stars);
        tree.finish_transforms(self.star.root, Some(Member::Alpha));
    }

    /// `Loading` setter
    pub fn set_loading(&mut self, tree: &mut Tree, loading: bool) {
        self.loading.set_visible(tree, loading);
    }

    /// `UserBlocked` setter
    pub fn set_user_blocked(&mut self, tree: &mut Tree, value: bool) {
        if value == self.user_blocked {
            return;
        }
        self.user_blocked = value;
        if value {
            // `using (BeginDelayedSequence(500))`: recursive by default, so the child's transforms start 500 ms later (PROVEN against the
            // oracle's `--window-inactive` capture, reference/golden/loader-inactive: the layer's alpha is 0 until 500 ms after the block)
            tree.begin_delayed_sequence(self.root, 500.0, true);
            let s = tree.apply_op(self.blocking, Op::FadeIn { duration: 300.0, easing: Easing::Out });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeTo { alpha: 0.6, duration: 1000.0, easing: Easing::In });
            tree.seq_loop(s, 0.0);
            tree.end_delayed_sequence(self.root, 500.0, true);
        } else {
            tree.apply_op(self.blocking, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
        }
    }

    pub fn update(&mut self, tree: &mut Tree, src: &BeatSource, own_time: f64, rep: &mut dyn Reporter) {
        if self.loaded {
            self.loading.update(tree, src, own_time, rep);
            // the rating's circle is only updated while it is shown (a `CircularContainer` updates its corner radius in `Update`)
            if tree.node(self.star.root).is_present() {
                self.star_circulars.update(tree);
                self.star.update(tree, tree.time_of(self.root));
            }
        }
    }

    pub fn update_after_children(&mut self, tree: &mut Tree) {
        if self.loaded {
            self.loading.update_after_children(tree);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::mods::HudMod;
    use crate::player_loader::events::Outbox;
    use crate::player_loader::widgets::{LoaderGlyphs, PURPLE};
    use crate::song_select::ui::Glyphs;

    /// lazer: `BeatmapMetadataDisplay`'s `ModDisplay` keeps each mod's `ExtendedIconInformation`
    /// (`ModDisplay`/`ModIcon.updateExtendedInformation`), so a 1.25x Double Time shows its speed
    /// in the loader, not only its acronym in the HUD.
    #[test]
    fn the_loaders_mod_display_shows_a_mods_extended_information() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let env = Env { circulars: Circulars::default(), glyphs: LoaderGlyphs::default(), playback: Default::default(), out: Outbox::default(), provider: PURPLE };
        let beatmap = LoaderBeatmap {
            title: "Title".into(),
            mods: vec![HudMod { acronym: "DT", extended: "1.25x".to_string(), has_non_default_settings: true }],
            ..Default::default()
        };
        let mut display = MetadataDisplay::new(&mut tree, &env, root, &beatmap, &Glyphs::default(), &HudTextures::default(), None);
        display.load_complete(&mut tree, &env, &HudTextures::default());
        tree.update();
        let mut texts = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if let Some(t) = tree.node(id).text.as_ref() {
                texts.push(t.text.clone());
            }
            stack.extend(tree.node(id).children.iter().copied());
        }
        assert!(texts.iter().any(|t| t == "1.25x"), "the loader shows the DT speed: {texts:?}");
    }
}
