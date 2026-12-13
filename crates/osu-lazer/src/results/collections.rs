//! The collection button and its menu for the played difficulty.
//! lazer: osu.Game/Screens/Ranking/CollectionButton.cs CollectionButton.updateState, CollectionPopover.cs CollectionPopover

use super::buttons::{AnimatedButton, collection_button};
use super::events::ResultsEvent;
use super::scroll::Scroll;
use super::util::*;
use super::Env;
use crate::popover::{Popover, PopoverContainer};
use crate::song_select::collections::{CollectionChange, ManageCollectionsDialog, sort_collections};
use crate::song_select::context_menu::{MenuEntry, MenuItemType, TernaryState, ToggleRows};
use crate::song_select::data::CollectionInfo;
use crate::song_select::theme::OverlayColourProvider;
use osu_ui::*;

pub(super) struct Collections {
    button: AnimatedButton,
    background: NodeId,
    marked: bool,
    popovers: PopoverContainer,
    menu: Option<Menu>,
    md5: String,
    list: Vec<CollectionInfo>,
    pub manager: Option<Manager>,
}

struct Menu {
    root: NodeId,
    items: NodeId,
    rows: ToggleRows,
    scroll: Scroll,
    needs_focus: bool,
}

impl Collections {
    pub fn new(tree: &mut Tree, env: &mut Env, buttons: NodeId, popovers: PopoverContainer) -> Self {
        let (button, background) = collection_button(tree, env, buttons);
        Self { button, background, marked: false, popovers, menu: None, md5: String::new(), list: Vec::new(), manager: None }
    }

    pub fn set(&mut self, tree: &mut Tree, md5: &str, list: &[CollectionInfo]) {
        self.close(tree);
        self.md5 = md5.to_owned();
        self.list = sort_collections(list);
        if let Some(m) = &mut self.manager { m.reload = true; }
        self.refresh(tree);
    }

    fn refresh(&mut self, tree: &mut Tree) {
        let marked = self.list.iter().any(|c| c.md5s.contains(&self.md5));
        if marked != self.marked {
            self.marked = marked;
            let colour = col(if marked { hex("#88b300") } else { gray_byte(0x44) });
            tree.apply_op(self.background, Op::FadeColour { colour, duration: 500.0, easing: Easing::InOutExpo });
        }
    }

    fn open(&mut self, tree: &mut Tree, env: &mut Env) {
        let mut entries = self.list.iter().map(|c| {
            let member = c.md5s.contains(&self.md5);
            let state = if member { TernaryState::True } else { TernaryState::False };
            MenuEntry::ternary(&c.name, state, if member { env.textures.check.clone() } else { None })
        }).collect::<Vec<_>>();
        entries.push(MenuEntry::new("Manage...", MenuItemType::Standard, true));
        self.popovers.show_popover(tree, self.button.root, |tree, parent| {
            let p = Popover::build(tree, parent, "CollectionPopover", MarginPadding::ZERO, OverlayColourProvider::AQUAMARINE.background4());
            tree.set_corner_radius(p.body, 4.0);
            p.install_handler(env.input, |_, _, _| false);
            let root = class(tree, p.content, "OsuMenu");
            let contents = container(tree, root);
            rel_both(tree, contents);
            tree.set_masking(contents, true);
            tree.set_corner_radius(contents, 4.0);
            let bg = fill_box(tree, contents);
            tree.set_colour(bg, col(Color4::new(0.0, 0.0, 0.0, 0.5)));
            let scroll = Scroll::new(tree, env.input, contents, "OsuScrollContainer", false);
            rel_both(tree, scroll.root);
            // framework: Menu.cs masks Our contents instead of its inner ScrollContainer.
            tree.set_masking(scroll.root, false);
            let handle = scroll.handle.clone();
            env.input.set_handler(scroll.root, Box::new(move |tree, _, e| match e.kind {
                EventKind::Scroll { delta, precise } => handle.wheel(delta, precise),
                _ => handle.handle(tree, e),
            }));
            let items = flow(tree, scroll.content, FillDirection::Vertical, Axes::Y);
            tree.set_type_name(items, "ItemsFlow");
            tree.set_relative_size_axes(items, Axes::X);
            tree.set_padding(items, MarginPadding::all(5.0));
            let rows = ToggleRows::new(tree, env.input, items, entries, &env.hover);
            let sub = container(tree, root);
            tree.set_name(sub, "Sub menu container");
            tree.set_auto_size_axes(sub, Axes::BOTH);
            self.menu = Some(Menu { root, items, rows, scroll, needs_focus: true });
            p
        });
    }

    pub fn close(&mut self, tree: &mut Tree) -> bool {
        self.menu = None;
        self.popovers.hide_popover(tree)
    }

    pub fn update(&mut self, tree: &mut Tree, env: &mut Env, parent: NodeId, now: f64) {
        self.button.update(tree);
        if self.popovers.process_requests(tree, now) {
            self.menu = None;
        }
        if let (Some(p), Some(menu)) = (self.popovers.current_popover(), &mut self.menu) {
            if menu.needs_focus {
                menu.needs_focus = !env.input.change_focus(tree, Some(p.root));
            } else if env.input.focused() != Some(p.root) {
                self.close(tree);
            }
        }
        if self.button.take_clicks() > 0 {
            self.open(tree, env);
        }
        if let Some(menu) = &self.menu
            && let Some(i) = menu.rows.take_chosen()
        {
            if let Some(c) = self.list.get_mut(i) {
                // lazer: CollectionToggleMenuItem.cs CollectionToggleMenuItem toggles a single BeatmapInfo.MD5Hash.
                let icon = if let Some(pos) = c.md5s.iter().position(|h| *h == self.md5) {
                    c.md5s.remove(pos);
                    None
                } else {
                    c.md5s.push(self.md5.clone());
                    env.textures.check.clone()
                };
                menu.rows.set_check(tree, i, icon);
                env.out.push(ResultsEvent::CollectionsChanged(CollectionChange::Toggled(c.clone())));
                self.refresh(tree);
            } else {
                self.close(tree);
                let manager = self.manager.get_or_insert_with(|| Manager::new(tree, env, parent));
                manager.show(tree, env.input, &self.list);
            }
        }
        if let Some(manager) = &mut self.manager
            && manager.update(tree, env, &mut self.list, now)
        {
            self.refresh(tree);
        }
        for shown in self.popovers.visibility_changes.borrow_mut().drain(..) {
            env.out.play(env.rep, if shown { "UI/overlay-pop-in" } else { "UI/overlay-pop-out" }, 1.0);
        }
    }

    pub fn after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        if let Some(manager) = &self.manager {
            manager.dialog.after_layout(tree);
            manager.circulars.update(tree);
        }
        if let Some(m) = &mut self.menu {
            // lazer: CollectionPopover.cs CollectionPopover, Menu.cs Menu.UpdateSize
            tree.set_size(m.root, v2(m.rows.width(tree), tree.draw_size(m.items).y.min(375.0)));
            m.scroll.update_after_children(tree, elapsed);
            self.popovers.update_after_children(tree);
        }
    }
}

/// The game-level collection editor, built only on the first Manage click. Its delete
/// confirmations must sit above it, and both must block shortcuts on the results underneath.
pub struct Manager {
    layer: NodeId,
    dialog: ManageCollectionsDialog,
    overlay: crate::dialog::DialogOverlay,
    circulars: crate::song_select::ui::Circulars,
    pending: crate::report::Pending,
    mods: crate::text_edit::KeyMods,
    confirming: bool,
    reload: bool,
    last: Option<f64>,
}

impl Manager {
    fn new(tree: &mut Tree, env: &mut Env, parent: NodeId) -> Self {
        let layer = container(tree, parent);
        rel_both(tree, layer);
        env.input.set_handler(layer, Box::new(|_, _, e| matches!(e.kind,
            EventKind::MouseDown { .. } | EventKind::MouseMove { .. } | EventKind::Hover | EventKind::Scroll { .. }
        )));
        let style = crate::song_select::screen::Env {
            glyphs: env.textures.glyphs.clone(), circulars: Default::default(), hover_playback: env.hover.clone(),
            provider: OverlayColourProvider::AQUAMARINE, mod_icons: Default::default(),
        };
        let dialog = ManageCollectionsDialog::build(tree, env.input, layer, &style, &[]);
        let overlay = crate::dialog::add_dialog_overlay(tree, env.input, layer);
        Self {
            layer, dialog, overlay, circulars: style.circulars, pending: Default::default(), mods: Default::default(),
            confirming: false, reload: false, last: None,
        }
    }

    fn show(&mut self, tree: &mut Tree, input: &mut InputManager, list: &[CollectionInfo]) {
        self.reload = false;
        self.mods = Default::default();
        self.dialog.set_collections(tree, input, list);
        tree.set_input(self.layer, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        self.dialog.show(tree);
    }

    pub fn visible(&self) -> bool {
        self.dialog.is_visible() || self.overlay.is_visible()
    }

    /// A confirmation takes the focus from every editor field.
    pub fn editor(&self) -> Option<&ManageCollectionsDialog> {
        (self.dialog.is_visible() && !self.overlay.is_visible()).then_some(&self.dialog)
    }

    pub fn abort_hold(&self, now: f64) {
        self.overlay.abort_current_danger_holds(now);
    }

    pub fn type_text(&self, tree: &mut Tree, text: &str) {
        if !self.mods.ctrl && let Some(editor) = self.editor() {
            let text = text.chars().filter(|c| !c.is_control()).collect::<String>();
            if !text.is_empty() {
                editor.type_text(tree, &text);
            }
        }
    }

    pub fn key(&mut self, tree: &mut Tree, input: &mut InputManager, key: Key, down: bool) {
        match key {
            Key::LSHIFT | Key::RSHIFT => self.mods.shift = down,
            Key::LCONTROL | Key::RCONTROL => self.mods.ctrl = down,
            Key::LALT | Key::RALT => self.mods.alt = down,
            _ => {}
        }
        if !down {
            return;
        }
        if self.overlay.is_visible() {
            self.overlay.key_down(tree, &mut self.pending, key);
        } else if key == Key::ESCAPE {
            self.dialog.escape(tree, input);
        } else if key == Key::ENTER {
            self.dialog.enter(tree, input);
        } else if let Some(edit) = crate::text_edit::EditKey::parse(key.name()) {
            self.edit_key(tree, edit);
        }
    }

    pub fn edit_key(&self, tree: &mut Tree, key: crate::text_edit::EditKey) {
        if let Some(editor) = self.editor() {
            editor.edit_key(tree, key, self.mods);
        }
    }

    fn update(&mut self, tree: &mut Tree, env: &mut Env, list: &mut Vec<CollectionInfo>, now: f64) -> bool {
        if self.reload {
            self.dialog.set_collections(tree, env.input, list);
            self.reload = false;
        }
        let dt = now - self.last.replace(now).unwrap_or(now);
        self.dialog.update(tree, env.input, dt, now);
        for c in self.dialog.take_delete_requests() {
            // lazer: DrawableCollectionListItem.cs DeleteButton.Action, DeleteCollectionDialog
            let confirmed = self.dialog.confirmed_handle();
            let content = crate::dialog::delete_collection_content(env.textures.glyphs.trash.clone(), &c.name, c.md5s.len(),
                Box::new(move |_, _| confirmed.borrow_mut().push(c.id.clone())));
            let dialog = self.overlay.create_dialog(tree, env.input, content, env.hover.clone(), env.circulars);
            self.overlay.push(&dialog);
            self.dialog.lose_focus(tree, env.input);
        }
        if self.confirming && !self.overlay.is_visible() {
            self.dialog.retake_focus(tree);
        }
        self.overlay.update(tree, env.input, &mut self.pending);
        self.confirming = self.overlay.is_visible();
        if !self.visible() {
            tree.set_input(self.layer, InputProps::DEFAULT);
        }
        for entry in self.pending.0.drain(..).chain(self.dialog.take_pending().0) {
            if entry.kind == "sample" {
                let get = |k: &str| entry.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                let mut sample = crate::report::SamplePlay::new(&entry.event);
                sample.frequency = get("frequency").unwrap_or(1.0);
                sample.volume = get("volume").unwrap_or(1.0);
                sample.balance = get("balance").unwrap_or(0.0);
                env.out.play_sample(env.rep, sample);
            }
        }
        let changes = self.dialog.take_changes();
        if changes.is_empty() {
            return false;
        }
        *list = self.dialog.collections();
        for change in changes {
            env.out.push(ResultsEvent::CollectionsChanged(change));
        }
        true
    }
}
