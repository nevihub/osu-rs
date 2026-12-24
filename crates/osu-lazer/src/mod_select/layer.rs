//! The mod select overlay as a layer of a window's tree: built on first use, opened and closed by the host, its footer content in the
//! screen footer. `song_select::host` owns one; the oracle's headless harness is `slice.rs`.
//!
//! lazer: osu.Game/Screens/Footer/ScreenFooter.cs (SetOverlayContent), osu.Game/Overlays/Mods/ModSelectOverlay.cs (PopIn / PopOut)

use super::footer::{MapInfo, ModFooter};
use super::model::Mod;
use super::overlay::{ModSelect, ModSelectEnv, ModSelectEvent};
use super::parts::pad;
use osu_ui::*;

/// What the layer tells the host.
#[derive(Clone, Debug, PartialEq)]
pub enum ModsEvent {
    /// `SelectedMods.Value` changed
    Changed(Vec<Mod>),
    /// the overlay closed itself (the header's close button)
    Closed,
    /// the presets osu-rs keeps itself changed: the whole list of them, to save
    PresetsChanged(Vec<super::presets::ModPreset>),
}

pub struct ModsLayer {
    overlay: ModSelect,
    footer: ModFooter,
    open: bool,
    map: MapInfo,
    footer_version: u64,
    /// `ScheduleAfterChildren` of `PopIn`: the columns scroll in once the first layout is done
    scroll_pending: bool,
    mods: Vec<Mod>,
    /// the time of the last frame (`PopOut` starts its blur timer from it)
    now: f64,
    /// what the typing wrote to the event trace (samples), until the host takes it
    pub pending: crate::report::Pending,
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) {
    tree.set_relative_size_axes(n, axes);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
}

impl ModsLayer {
    /// Builds the overlay under `layer` (a node of the window's content, below the screen footer) and its footer content under
    /// `footer_root` (the screen footer).
    pub fn build(tree: &mut Tree, input: &mut InputManager, layer: NodeId, footer_root: NodeId, env: ModSelectEnv, map: MapInfo) -> ModsLayer {
        // the grid cell of `ScreenFooter` that takes an overlay's content: `Padding = Left 312 (back button), Right 12`, `Y = -12`
        let cell = tree.add(footer_root, Kind::Container);
        tree.set_name(cell, "Overlay-provided content");
        rel(tree, cell, Axes::BOTH);
        // lazer: ScreenFooter keeps FooterButtonMods visible while the overlay is open.
        let left = 312.0 + crate::song_select::footer::BUTTON_WIDTH;
        tree.set_padding(cell, pad(0.0, 12.0, 0.0, left));
        let slot = tree.add(cell, Kind::Container);
        rel(tree, slot, Axes::BOTH);
        tree.set_y(slot, -12.0);
        let footer = ModFooter::new(tree, input, slot, &env, &map);
        let mut overlay = ModSelect::new(tree, input, layer, env);
        // lazer: SongSelect's `ShowPresets = true`
        overlay.enable_presets(tree, input);
        ModsLayer { overlay, footer, open: false, map, footer_version: u64::MAX, scroll_pending: false, mods: Vec::new(), now: 0.0, pending: Default::default() }
    }

    /// The footer content's node: its `LatestTransformEndTime` says when the screen footer's buttons may take their space again.
    pub fn footer_content(&self) -> osu_ui::NodeId {
        self.footer.root
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the customisation panel is expanded (`ExpandedState != Collapsed`).
    #[cfg(test)]
    pub(crate) fn customisation_expanded(&self) -> bool {
        self.overlay.customisation_expanded()
    }

    /// The middle of the customisation panel's header (what the pointer hovers to open it), in screen space.
    #[cfg(test)]
    pub(crate) fn customisation_header_point(&self, tree: &Tree) -> Vec2 {
        self.overlay.customisation_header_point(tree)
    }

    /// The columns scroll's target (`ScrollContainer.Target`).
    #[cfg(test)]
    pub(crate) fn column_scroll_target(&self) -> f64 {
        self.overlay.column_scroll_target()
    }

    pub fn selected(&self) -> &[Mod] {
        &self.mods
    }

    /// Opens the overlay (`ModSelectOverlay.Show`) with `mods` selected and the numbers of the selected difficulty. `footer_delay` is
    /// the wait before the footer content shows: 60 ms while the screen footer's buttons slide away, else 0
    /// (lazer: ScreenFooter.RegisterActiveOverlayContainer, `this.Delay(60).Schedule(() => content?.Show())`).
    pub fn open(&mut self, tree: &mut Tree, mods: &[Mod], map: MapInfo, footer_delay: f64) {
        self.map = map;
        self.mods = mods.to_vec();
        self.overlay.set_selected(mods);
        self.overlay.set_hotkey_style(super::overlay::global_hotkey_style());
        self.footer_version = u64::MAX;
        self.set_open(tree, true);
        self.overlay.show(tree, 0.0);
        self.footer.show(tree, footer_delay);
        self.scroll_pending = true;
    }

    /// Closes it (`Hide`).
    pub fn close(&mut self, tree: &mut Tree) {
        if !self.open {
            return;
        }
        self.set_open(tree, false);
        self.overlay.hide(tree, self.now);
        self.footer.hide(tree);
    }

    /// A key press while open (lazer's `OnKeyDown` and `GlobalAction` routing of the overlay); returns whether the overlay took it.
    pub fn key_down(&mut self, tree: &mut Tree, key: Key) -> bool {
        self.open && self.overlay.key_down(tree, key, &mut self.pending)
    }

    /// A key release while open (the overlay tracks the modifier keys).
    pub fn key_up(&mut self, key: Key) {
        if self.open {
            self.overlay.key_up(key);
        }
    }

    /// A key that has no `Key` (Home, End, Delete, Insert) while open: text editing and the dropdown's keys.
    pub fn edit_key_down(&mut self, tree: &mut Tree, key: crate::text_edit::EditKey) -> bool {
        self.open && self.overlay.edit_key_down(tree, key, &mut self.pending)
    }

    /// Text typed while open (`TextInput`).
    pub fn text_input(&mut self, tree: &mut Tree, s: &str) {
        if self.open {
            self.overlay.text_input(tree, s, &mut self.pending);
        }
    }

    /// One IME event while open.
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent) {
        if self.open {
            self.overlay.ime(tree, event, &mut self.pending);
        }
    }

    /// The IME candidate-window rectangle of the focused box while open.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        if self.open { self.overlay.ime_rect(tree) } else { None }
    }

    /// The numbers of the difficulty changed while the overlay is on screen.
    pub fn set_map(&mut self, map: MapInfo) {
        self.map = map;
        self.footer_version = u64::MAX;
    }

    /// The presets the column lists (lazer's read-only ones and osu-rs's own).
    pub fn set_presets(&mut self, tree: &mut Tree, input: &mut InputManager, presets: Vec<super::presets::ModPreset>) {
        self.overlay.set_presets(tree, input, presets);
    }

    /// Replaces the selection from outside (`SelectedMods.Value = mods`).
    pub fn set_selected(&mut self, mods: &[Mod]) {
        self.mods = mods.to_vec();
        self.overlay.set_selected(mods);
        self.overlay.set_hotkey_style(super::overlay::global_hotkey_style());
        self.footer_version = u64::MAX;
    }

    // lazer: OverlayContainer.ReceivePositionalInputAtSubTree stops accepting clicks as soon as Hide starts.
    fn set_open(&mut self, tree: &mut Tree, open: bool) {
        self.open = open;
        for id in [self.overlay.root, self.footer.root] {
            let mut props = tree.node(id).input;
            props.block_positional_subtree = !open;
            tree.set_input(id, props);
        }
    }

    /// The overlay's panels, scrolls and footer numbers. `dt` is in milliseconds.
    pub fn frame(&mut self, tree: &mut Tree, input: &mut InputManager, dt: f64, now: f64) -> Vec<ModsEvent> {
        let mut out = Vec::new();
        if !self.open {
            self.overlay.update_blur(tree, now);
            return out;
        }
        if self.scroll_pending {
            // the first layout of the opened overlay is done by the update that ran after `show`
            self.scroll_pending = false;
            tree.update();
            self.overlay.scroll_in(tree);
        }
        self.now = now;
        // the previous frame's layout is done: the search box's caret follows its text
        self.overlay.after_layout(tree);
        self.overlay.before_input(tree, now);
        self.overlay.update(tree, input, dt, now);
        for e in self.overlay.take_events() {
            match e {
                ModSelectEvent::Changed => {
                    self.mods = self.overlay.selected();
                    out.push(ModsEvent::Changed(self.mods.clone()));
                }
                ModSelectEvent::Close => out.push(ModsEvent::Closed),
                ModSelectEvent::PresetsChanged(own) => out.push(ModsEvent::PresetsChanged(own)),
            }
        }
        let version = self.overlay.version();
        if self.footer_version != version {
            self.footer_version = version;
            let mods = self.overlay.selected();
            self.footer.set_state(tree, &self.map, &mods, now);
        }
        self.footer.update(tree, now);
        if self.footer.take_deselect() {
            self.overlay.deselect_all();
        }
        out
    }
}
