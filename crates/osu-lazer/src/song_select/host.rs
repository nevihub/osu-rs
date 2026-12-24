//! The song select in a window: the node tree around the screen (lazer's `ScalingContainer`, the `GlobalActionContainer` with the screen's
//! bindings, the screen, the footer, the menu cursor), the real input (mouse, wheel, keys, typed text) fed to the framework's input
//! manager, and the drawing into a `Scene`.
//!
//! `slice.rs` is the oracle's headless harness; this is the app's. They build the same tree (`scaling_content`, `install_handlers`).
//!
//! lazer: osu.Game/OsuGame.cs (ScalingContainer under the game's screen stack), osu.Game/Graphics/Containers/ScalingContainer.cs

use crate::dropdown_core::NavKey;
use super::carousel::{Action, Sound};
use super::data::SetInfo;
use super::footer::{Footer, FooterEvent};
use super::options_popover::{OptionsAction, OptionsBeatmap, OptionsCaps, OptionsController};
use super::screen::{Env, ScreenEvent, ScreenKey, SongSelectScreen};
use super::theme::OverlayColourProvider;
use super::ui::{Circulars, Glyphs};
use crate::mod_select::footer::MapInfo;
use crate::scroll_drag::DragHandle;
use crate::tooltip::OsuTooltipContainer;
use crate::mod_select::layer::{ModsEvent, ModsLayer};
use crate::mod_select::model::Mod;
use crate::mod_select::overlay::ModSelectEnv;
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// osu.Game's `ScalingContainer` target size.
pub const TARGET_DRAW_SIZE: Vec2 = v2(1366.0, 768.0);

/// A sample the UI asked for (the trace entry of the oracle's `sample` kind, reduced to what a player needs).
#[derive(Clone, Debug, PartialEq)]
pub struct HostSample {
    pub name: String,
    pub frequency: f64,
    pub volume: f64,
    pub balance: f64,
}

/// The shared window-sized tree, scaled content and sound events for song select and the settings,
/// toolbar, listing and volume overlays. The song select screen adds its own global key bindings.
pub struct ScaledHost {
    pub tree: Tree,
    pub input: InputManager,
    pub content: NodeId,
    pub samples: Rc<RefCell<Vec<HostSample>>>,
}

impl ScaledHost {
    pub fn new(fonts: FontStore, size: Vec2) -> Self {
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let samples: Rc<RefCell<Vec<HostSample>>> = Rc::default();
        {
            let samples = samples.clone();
            input.set_sink(move |t| {
                if t.kind == "sample" {
                    let get = |k: &str| t.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                    samples.borrow_mut().push(HostSample { name: t.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) });
                }
            });
        }
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        Self { tree, input, content, samples }
    }
}

/// What the host reports to the app after a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Screen(ScreenEvent),
    Footer(FooterEvent),
    Sample(HostSample),
    /// an item of the Options popover was clicked (the popover hides itself 50 ms later)
    Options(OptionsAction),
    /// the mod select's `SelectedMods` changed
    ModsChanged(Vec<Mod>),
    /// the mod select closed (its back button, close button, Escape, F1 or Enter)
    ModsClosed,
    /// the presets osu-rs keeps itself changed (added or deleted): the whole list, to save
    PresetsChanged(Vec<crate::mod_select::presets::ModPreset>),
    /// an item of a local score's context menu was chosen
    Details(super::details::DetailsEvent),
    /// A completed hold for this set, in the same library in which the dialog opened.
    DeleteSet(u32),
    /// the song select collection filter changed (`OsuSetting.SongSelectCollectionFilter`: collection GUID, or `""` for "All beatmaps")
    CollectionFilterChanged(String),
    /// the song select star difficulty bounds changed (`OsuSetting.DisplayStarsMinimum` / `DisplayStarsMaximum`)
    StarBoundsChanged(f64, f64),
    /// the collection dropdown's +/- button changed a membership: the whole collection now, for the app to save as
    /// its own (lazer's `BeatmapCollection.PerformWrite` writes its realm; the app never writes lazer's files)
    CollectionToggled(super::data::CollectionInfo),
    /// the manage-collections dialog created, renamed or deleted a collection (lazer's realm writes there):
    /// the app saves it as its own (a deletion keeps the id, so the collection stays deleted here)
    CollectionsChanged(super::collections::CollectionChange),
}

/// lazer: ScalingContainer scale: `DrawSizePreservingFillContainer` with a 1366 x 768 target fills the window.
pub fn ui_scale(window: Vec2) -> f32 {
    (window.x / TARGET_DRAW_SIZE.x).max(window.y / TARGET_DRAW_SIZE.y)
}

/// A full-size named container shared by the scaling, screen and playfield hosts.
pub fn container(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, type_name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

/// osu.Game's `ScalingContainer` + `DrawSizePreservingFillContainer`: the node the game's screens go to (its scale is set by `set_scaling`).
pub fn scaling_content(tree: &mut Tree, root: NodeId) -> NodeId {
    let sizeable = container(tree, root, "SizeableAlwaysInputContainer");
    let scaling = container(tree, sizeable, "ScalingDrawSizePreservingFillContainer");
    crate::ui_scale::apply(tree, scaling);
    let content = container(tree, scaling, "Container");
    let size = tree.node(root).size;
    set_scaling(tree, content, size);
    content
}

pub fn set_scaling(tree: &mut Tree, content: NodeId, window: Vec2) {
    set_content_scale(tree, content, ui_scale(window));
}

pub(crate) fn set_content_scale(tree: &mut Tree, content: NodeId, scale: f32) {
    tree.set_scale(content, v2(scale, scale));
    let inv = if scale == 0.0 { 0.0 } else { 1.0 / scale };
    tree.set_width(content, inv);
    tree.set_height(content, inv);
}

/// The carousel's key binding handler and scroll handler (what `BeatmapCarousel` takes): the actions and wheel steps they took go to the two
/// lists, which the owner applies to the model in its next frame.
pub type Shared<T> = Rc<RefCell<Vec<T>>>;

pub fn install_handlers(tree: &mut Tree, input: &mut InputManager, screen: &SongSelectScreen) -> (Shared<Action>, DragHandle) {
    let actions: Rc<RefCell<Vec<Action>>> = Rc::default();
    let carousel = screen.view.root;
    tree.set_input(carousel, InputProps { handle_non_positional_input: true, key_binding_handler: true, ..InputProps::DEFAULT });
    let a = actions.clone();
    input.set_handler(
        carousel,
        Box::new(move |_, _, ev| match &ev.kind {
            EventKind::KeyBindingPress { action, .. } => match crate::actions::song_select_action_of(*action) {
                Some(act) => {
                    a.borrow_mut().push(act);
                    true
                }
                None => false,
            },
            _ => false,
        }),
    );
    // the scroll container's own node was given its input (and the scrollbar its handler) by the view
    let scroll = screen.view.scroll;
    let drag = screen.view.drag.clone();
    input.set_handler(
        scroll,
        Box::new(move |tree, _, ev| match &ev.kind {
            // ScrollContainer.OnScroll
            EventKind::Scroll { delta, precise } => drag.wheel(*delta, *precise),
            _ => drag.handle(tree, ev),
        }),
    );
    (actions, screen.view.drag.clone())
}

/// Keys the window can give the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostKey {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Space,
    Escape,
    F(u8),
    Shift,
    /// either Control key (the text boxes' `PlatformAction`s: word jumps, Ctrl+A/C/V/X)
    Ctrl,
    Delete,
    Tab,
    Backspace,
    /// a letter key (`'A'` to `'Z'`, upper case)
    Letter(char),
    /// the number row, `1` to `9`: the Options popover's items
    Digit(u8),
}

/// The shared logo as the screen stack hands it to the next screen.
#[derive(Clone, Copy)]
pub struct LogoPose {
    /// The centre in relative coordinates of the logo's parent.
    pub position: Vec2,
    pub scale: Vec2,
    pub alpha: f32,
}

pub struct SongSelectHost {
    pub logo_beat: crate::main_menu::BeatSource,
    logo: crate::main_menu::OsuLogo,
    logo_clicked: Rc<std::cell::Cell<bool>>,
    pub tree: Tree,
    pub input: InputManager,
    pub screen: SongSelectScreen,
    pub footer: Footer,
    /// the game's `PopoverContainer` the footer sits in, and the popover of the Options button
    pub options: OptionsController,
    /// lazer's `OsuTooltipContainer`: the tooltips of the screen, the footer and the mod select
    pub tooltips: OsuTooltipContainer,
    emitter: Emitter,
    circulars: Circulars,
    content: NodeId,
    cursor_layer: NodeId,
    cursor: NodeId,
    actions: Rc<RefCell<Vec<Action>>>,
    scrolls: DragHandle,
    samples: Rc<RefCell<Vec<HostSample>>>,
    inputs: Vec<Input>,
    size: Vec2,
    time: Option<f64>,
    keys_down: Vec<HostKey>,
    shift: bool,
    ctrl: bool,
    /// the last mouse position (window pixels), for the cursor
    pub mouse: Option<Vec2>,
    /// The menu cursor is drawn (off while another layer draws its own cursor over the screen).
    pub cursor_visible: bool,
    /// lazer: `OsuSetting.MenuCursorSize` (the host sets the player's value; default 1)
    pub menu_cursor_size: f32,
    /// `OsuSetting.CursorRotation`
    pub cursor_rotation: bool,
    drag: crate::cursor::DragRotation,
    /// where the mod select goes (between the screen and the footer)
    mods_node: NodeId,
    assets: std::path::PathBuf,
    playback: crate::hover::LastHoverPlayback,
    /// built on the first `open_mods`
    mods: Option<ModsLayer>,
    /// the selected mods as the app last reported them (`FooterButtonMods.Current`): what Control+Up/Down change
    /// while the overlay is closed (`ModSpeedHotkeyHandler`'s `selectedMods`)
    mods_current: Vec<Mod>,
    /// `ModSpeedHotkeyHandler.lastActiveRateAdjustMod` (the last rate adjust mod seen, settings kept)
    last_rate_mod: Option<Mod>,
    /// a speed-key change to report as `ModsChanged` on the next frame
    speed_pending: Option<Vec<Mod>>,
    /// the speed the last speed-key toast showed, until the app takes it
    speed_toast: Option<f64>,
    /// the mod presets the preset column lists (lazer's and osu-rs's own)
    presets: Vec<crate::mod_select::presets::ModPreset>,
    mods_close: bool,
    /// lazer's `ManageCollectionsDialog` (the game's, over the screens, under the dialog overlay)
    pub collections_dialog: super::collections::ManageCollectionsDialog,
    /// the dialog overlay was visible last frame (the manage dialog retakes its focus when it hides)
    dialogs_was_visible: bool,
    /// lazer's `DialogOverlay` (the game's, above the screens)
    pub dialogs: crate::dialog::DialogOverlay,
    dialog_pending: crate::report::Pending,
    dialog_fixups: crate::results::accuracy::Fixups,
    dialog_events: Rc<RefCell<Vec<HostEvent>>>,
    trash: Option<Texture>,
}

impl SongSelectHost {
    /// Builds the tree for a window of `size` pixels with `sets` in the carousel. `assets` is `.assets/lazer`.
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2], sets: Vec<SetInfo>) -> SongSelectHost {
        let size = v2(size[0], size[1]);
        let ScaledHost { mut tree, mut input, content, samples } = ScaledHost::new(fonts, size);
        let glyphs = Glyphs::load(assets);
        let circulars = Circulars::default();
        let env = Env { glyphs, circulars: circulars.clone(), hover_playback: Default::default(), provider: OverlayColourProvider::BLUE, mod_icons: super::footer_mods::ModIconEnv::load(assets) };
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(crate::actions::song_select_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let screen = SongSelectScreen::build(&mut tree, &mut input, global, &env, sets);
        let (actions, scrolls) = install_handlers(&mut tree, &mut input, &screen);
        // the mod select overlay (registered at the game level: above the screens, below the footer)
        let mods_node = container(&mut tree, content, "ModSelectLayer");
        // the footer is above the screen (`ScreenFooter` is a child of the game's screen stack container, after the screens)
        // OsuGame: `new PopoverContainer { Depth = -1, Child = screenStackFooter }`
        let options = OptionsController::new(&mut tree, &mut input, content, env.glyphs.clone(), env.hover_playback.clone());
        let mut footer = Footer::build(&mut tree, &mut input, options.popovers.content(), &env, assets);
        footer.show(&mut tree);
        // lazer: ScreenFooter.StartTrackingLogo and SongSelect.LogoArriving.
        let mut art = crate::main_menu::Assets::load(assets);
        let logo = crate::main_menu::OsuLogo::new(&mut tree, &mut input, content, &mut art, &Default::default());
        let node = logo.node();
        tree.set_relative_position_axes(node, Axes::NONE);
        tree.set_anchor(node, Anchor::BOTTOM_RIGHT);
        tree.set_position(node, v2(-76.0, -36.0));
        tree.set_scale(node, v2(0.4, 0.4));
        tree.set_alpha(node, 1.0);
        let logo_clicked = Rc::new(std::cell::Cell::new(false));
        let pressed = Rc::clone(&logo_clicked);
        logo.set_action(Some(Rc::new(move |_, _| { pressed.set(true); false })));
        // lazer's ManageCollectionsDialog (OsuGame loads it into the overlay content the screens sit under)
        let collections_dialog = super::collections::ManageCollectionsDialog::build(&mut tree, &mut input, content, &env, &[]);
        // lazer: OsuGameBase wraps the game's screens in an `OsuTooltipContainer`, so its tooltip is over them (and under the cursor)
        let dialogs = crate::dialog::add_dialog_overlay(&mut tree, &mut input, content);
        let trash = env.glyphs.trash.clone();
        // lazer: OsuGameBase.cs OsuGameBase.load and OsuGame.cs OsuGame.UpdateAfterChildren
        // The toolbar reduces ScreenOffsetContainer, but the tooltip and GlobalCursorDisplay
        // are outside it. They share the full window scale and the user's UI scale.
        let scaling = tree.node(content).parent.expect("song select has a scaling container");
        let cursor_layer = container(&mut tree, scaling, "Container");
        set_scaling(&mut tree, cursor_layer, size);
        let mut tooltips = OsuTooltipContainer::new(&mut tree, cursor_layer, None);
        // the menu cursor: `MenuCursorContainer` draws `Textures/Cursor/menu-cursor` at the pointer
        let cursor = tree.add(cursor_layer, Kind::Sprite);
        tree.set_type_name(cursor, "MenuCursor");
        // lazer: osu.Game/Graphics/Cursor/MenuCursorContainer.cs Cursor.load: the sprite's top-left (the arrow's tip) sits at the
        // pointer, and the cursor container is scaled by `MenuCursorSize * base_scale` (base_scale 0.15).
        tree.set_origin(cursor, Anchor::TOP_LEFT);
        tree.set_scale(cursor, osu_ui::Vec2::splat(MENU_CURSOR_SIZE * MENU_CURSOR_BASE_SCALE));
        let mut store = TextureStore::new(assets, "resources", 2.0);
        tree.set_texture(cursor, store.get("Cursor/menu-cursor"));
        tree.set_alpha(cursor, 0.0);
        tooltips.set_cursor(Some(cursor));
        tree.shrink_to_fit();
        SongSelectHost {
            logo, logo_clicked, logo_beat: Default::default(),
            tree,
            input,
            screen,
            footer,
            options,
            tooltips,
            emitter: Emitter::new(),
            circulars,
            content,
            cursor_layer,
            cursor,
            actions,
            scrolls,
            samples,
            inputs: Vec::new(),
            size,
            time: None,
            keys_down: Vec::new(),
            shift: false,
            ctrl: false,
            mouse: None,
            cursor_visible: true,
            menu_cursor_size: MENU_CURSOR_SIZE,
            cursor_rotation: true,
            drag: Default::default(),
            mods_node,
            assets: assets.to_path_buf(),
            playback: env.hover_playback.clone(),
            mods: None,
            mods_current: Vec::new(),
            last_rate_mod: None,
            speed_pending: None,
            speed_toast: None,
            presets: Vec::new(),
            mods_close: false,
            collections_dialog,
            dialogs_was_visible: false,
            dialogs,
            dialog_pending: Default::default(),
            dialog_fixups: Default::default(),
            dialog_events: Rc::default(),
            trash,
        }
    }

    // lazer: SongSelect.Delete and BeatmapDeleteDialog. The panel under the mouse need
    // not be the selected set. Capture its identity now and invalidate on a library swap.
    fn ask_delete_set(&mut self, index: u32) {
        let Some(set) = self.screen.model.sets.get(index as usize).filter(|s| s.can_delete) else { return };
        let prefer = self.screen.prefer_unicode();
        let title = format!("{} - {}", set.display_artist(prefer), set.display_title(prefer));
        let library = Rc::downgrade(&self.screen.library_token);
        let events = self.dialog_events.clone();
        let confirm: crate::button::ButtonAction = Box::new(move |_, _| {
            if library.upgrade().is_some() {
                events.borrow_mut().push(HostEvent::DeleteSet(index));
            }
        });
        self.push_dialog(crate::dialog::deletion_dialog_content("BeatmapDeleteDialog", self.trash.clone(), &title, confirm, None));
    }

    /// lazer: `DrawableCollectionListItem.DeleteButton.Action` with beatmaps in the collection:
    /// `dialogOverlay.Push(new DeleteCollectionDialog(collection, deleteCollection))`.
    fn ask_delete_collection(&mut self, coll: super::data::CollectionInfo) {
        let confirmed = self.collections_dialog.confirmed_handle();
        let id = coll.id.clone();
        let content = crate::dialog::delete_collection_content(self.trash.clone(), &coll.name, coll.md5s.len(), Box::new(move |_, _| confirmed.borrow_mut().push(id.clone())));
        self.push_dialog(content);
        self.collections_dialog.lose_focus(&mut self.tree, &mut self.input);
    }

    fn push_dialog(&mut self, content: crate::dialog::DialogContent) {
        let dialog = self.dialogs.create_dialog(&mut self.tree, &mut self.input, content, self.playback.clone(), &self.dialog_fixups);
        self.dialogs.push(&dialog);
    }

    /// Whether a dangerous dialog hold is running: the host (osu-app) watches this against the window's real
    /// button and focus state, because a release captured by an overlay above this screen (the notification
    /// panel) never reaches this tree — without the abort it would fire the deletion after the player let go.
    pub fn danger_hold_active(&self) -> bool {
        self.dialogs.danger_hold_active()
    }

    /// Aborts the current dialog's dangerous holds at `now` (see `DialogOverlay::abort_current_danger_holds`).
    pub fn abort_danger_holds(&mut self, now: f64) {
        self.dialogs.abort_current_danger_holds(now);
    }

    pub fn size(&self) -> [f32; 2] {
        [self.size.x, self.size.y]
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        set_scaling(&mut self.tree, self.content, size);
        set_scaling(&mut self.tree, self.cursor_layer, size);
    }

    // ---- the mod select ----

    /// Builds the hidden mod overlay during song-select setup.
    pub fn prepare_mods(&mut self, map: MapInfo) {
        if self.mods.is_none() {
            let env = ModSelectEnv::load(&self.assets, self.playback.clone(), self.circulars.clone());
            let mut layer = ModsLayer::build(&mut self.tree, &mut self.input, self.mods_node, self.footer.root, env, map);
            layer.set_presets(&mut self.tree, &mut self.input, self.presets.clone());
            self.mods = Some(layer);
        }
    }

    /// `ModSpeedHotkeyHandler.storeLastActiveRateAdjustMod`: a single rate mod in `mods` becomes the last active one.
    fn note_mods(&mut self, mods: &[Mod]) {
        self.mods_current = mods.to_vec();
        let mut rates = mods.iter().filter(|m| crate::mod_select::model::is_rate_mod(m));
        if let (Some(one), None) = (rates.next(), rates.next()) {
            self.last_rate_mod = Some(one.clone());
        }
    }

    /// lazer: `ModSpeedHotkeyHandler.ChangeSpeed` (±0.05): applies to the open overlay's selection, else to the
    /// mods the app last reported; the change is reported as `ModsChanged` and its toast speed kept for the app.
    fn apply_mod_speed(&mut self, delta: f64) {
        let (base, open) = if self.mods_open() { (self.mods.as_ref().unwrap().selected().to_vec(), true) } else { (self.mods_current.clone(), false) };
        let Some((new_mods, toast, new_last)) = crate::mod_select::model::change_speed(&base, delta, self.last_rate_mod.as_ref()) else { return };
        self.last_rate_mod = new_last;
        self.mods_current = new_mods.clone();
        if open && let Some(m) = self.mods.as_mut() {
            m.set_selected(&new_mods);
        }
        self.speed_pending = Some(new_mods);
        self.speed_toast = Some(toast);
    }

    /// The speed of the last speed-key change (`SpeedChangeToast`'s value), for the app to show as a toast.
    pub fn take_speed_toast(&mut self) -> Option<f64> {
        self.speed_toast.take()
    }

    /// The "Show converts" toggle's new value since the last call (the user clicked it; the app saves it like the
    /// star bounds so `follow_settings` does not snap it back).
    pub fn take_show_converts_change(&mut self) -> Option<bool> {
        self.screen.filter.take_show_converts_change()
    }

    /// The sort mode the user chose in the dropdown since the last call (`OsuSetting.SongSelectSortingMode`, bound in
    /// lazer's `FilterControl.load`); the app saves it (like the star bounds).
    pub fn take_sort_change(&mut self) -> Option<super::criteria::SortMode> {
        self.screen.filter.take_sort_change()
    }

    /// The group mode the user chose in the dropdown since the last call (`OsuSetting.SongSelectGroupMode`).
    pub fn take_group_change(&mut self) -> Option<super::criteria::GroupMode> {
        self.screen.filter.take_group_change()
    }

    /// Opens lazer's mod select with `mods` selected; `map` gives the footer's numbers.
    pub fn open_mods(&mut self, mods: &[Mod], map: MapInfo) {
        self.note_mods(mods);
        self.prepare_mods(map);
        // lazer: ShearedOverlayContainer.PopIn -> ScreenFooter.RegisterActiveOverlayContainer (the buttons after Mods slide away)
        let footer_delay = self.footer.register_active_overlay(&mut self.tree);
        if let Some(m) = self.mods.as_mut() {
            m.open(&mut self.tree, mods, map, footer_delay);
        }
    }

    /// Closes it.
    pub fn close_mods(&mut self) {
        if let Some(m) = self.mods.as_mut() {
            m.close(&mut self.tree);
            // lazer: ShearedOverlayContainer.PopOut -> the registration's disposal -> ScreenFooter.clearActiveOverlayContainer
            let content_end = self.tree.latest_transform_end_time(m.footer_content());
            self.footer.clear_active_overlay(&mut self.tree, content_end);
        }
    }

    pub fn mods_open(&self) -> bool {
        self.mods.as_ref().is_some_and(ModsLayer::is_open)
    }

    /// lazer: `FooterButtonOptions.Popover.UpdateState`: the Options button is tinted while its popover is open.
    pub fn set_options_popover_visible(&mut self, visible: bool) {
        self.footer.set_options_popover_visible(visible);
    }

    // ---- the Options popover ----

    /// lazer: `FooterButtonOptions.beatmapChanged`: the selected beatmap changed, `HidePopover`. The owner gives the beatmap the popover
    /// is about (`None`: none selected).
    pub fn set_options_beatmap(&mut self, beatmap: Option<OptionsBeatmap>) {
        self.options.set_beatmap(&mut self.tree, beatmap);
    }

    /// Sets the persisted collection filter ID (`OsuSetting.SongSelectCollectionFilter`, `""` for "All beatmaps").
    pub fn set_collection_filter(&mut self, id: &str) {
        self.screen.filter.set_collection_filter(&mut self.tree, id);
    }

    /// `OsuSetting.ShowConvertedBeatmaps` (the filter control's `showConvertedBeatmapsButton.Active`); a change refilters.
    pub fn set_show_converts(&mut self, v: bool) {
        self.screen.filter.set_show_converts(v);
    }

    /// `FrameworkSetting.ShowUnicode` (`LocalisationParameters.PreferOriginalScript`): the song select's panels and title
    /// wedge show each set's original-script title/artist instead of the romanised ones (a missing original falls back to the ordinary
    /// field). Call at boot and when the setting changes; the selection and scroll are preserved.
    pub fn set_prefer_unicode(&mut self, prefer: bool) {
        self.screen.set_prefer_unicode(&mut self.tree, prefer);
    }

    /// Whether the song select prefers original-script metadata (`FrameworkSetting.ShowUnicode`).
    pub fn prefer_unicode(&self) -> bool {
        self.screen.prefer_unicode()
    }

    /// Sets the persisted star difficulty bounds (`OsuSetting.DisplayStarsMinimum` / `DisplayStarsMaximum`).
    pub fn set_star_bounds(&mut self, min: f64, max: f64) {
        self.screen.filter.set_star_difficulty(&mut self.tree, min, max);
    }

    /// The user's collections for the filter's collection dropdown (and the manage dialog's list).
    pub fn set_collections(&mut self, collections: &[super::data::CollectionInfo]) {
        self.screen.filter.set_collections(&mut self.tree, &mut self.input, collections);
        self.collections_dialog.set_collections(&mut self.tree, &mut self.input, collections);
    }

    /// Shows lazers manage-collections dialog (`ManageCollectionsDialog.Show()`).
    pub fn open_collections(&mut self) {
        self.collections_dialog.show(&mut self.tree);
    }

    /// Whether the manage-collections dialog is shown (it then takes the text and the keys).
    pub fn collections_open(&self) -> bool {
        self.collections_dialog.is_visible()
    }

    /// Which items of the Options popover do something.
    pub fn set_options_caps(&mut self, caps: OptionsCaps) {
        self.options.caps = caps;
    }

    /// Whether the Options popover is open (visible): it then takes Escape and the number keys.
    pub fn options_open(&self) -> bool {
        self.options.is_open()
    }

    fn toggle_options(&mut self, out: &mut Vec<HostEvent>) {
        let mut samples = Vec::new();
        self.options.toggle(&mut self.tree, &mut self.input, &self.footer, &mut samples);
        out.extend(samples.into_iter().map(popover_sample));
    }

    /// Sets the list before opening. Open context menus address the rows by index.
    pub fn set_presets(&mut self, presets: Vec<crate::mod_select::presets::ModPreset>) {
        if self.mods_open() {
            return;
        }
        self.presets = presets;
        if let Some(m) = self.mods.as_mut() {
            m.set_presets(&mut self.tree, &mut self.input, self.presets.clone());
        }
    }

    /// The numbers of the selected difficulty, for the open overlay's footer.
    pub fn set_mods_map(&mut self, map: MapInfo) {
        if let Some(m) = self.mods.as_mut() {
            m.set_map(map);
        }
    }

    /// The mods the footer's Mods button shows (`ScreenFooter`'s `FooterButtonMods.Current`, bound to the game's selected mods).
    pub fn set_footer_mods(&mut self, mods: &[Mod], map: MapInfo) {
        self.note_mods(mods);
        self.screen.set_wedge_mods(&mut self.tree, mods);
        self.footer.set_mods(mods, map);
    }

    /// The saved plays of the selected difficulty for the details area's ranking.
    pub fn set_scores(&mut self, scores: &[super::details::LeaderboardScore]) {
        self.screen.details.set_scores(&mut self.tree, &mut self.input, scores);
    }

    // ---- input ----

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = Some(v2(x, y));
        let local = crate::screen_fx::child_position_at(&self.tree, self.cursor_layer, v2(x, y));
        self.drag.mouse_move(&mut self.tree, self.cursor, local);
        self.inputs.push(Input::MouseMove(v2(x, y)));
    }

    /// The cursor left the window: hover clears and the cursor sprite hides (framework: `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.mouse = None;
        self.inputs.push(Input::CursorLeft);
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        if let Some(m) = self.mouse {
            let local = crate::screen_fx::child_position_at(&self.tree, self.cursor_layer, m);
            if down {
                self.drag.mouse_down(self.cursor_rotation, local);
            } else {
                self.drag.mouse_up(&mut self.tree, self.cursor);
            }
        }
        self.inputs.push(Input::MouseButton(b, down));
    }

    /// A wheel step in notches, positive up (`MouseScrollRelativeInput`).
    pub fn scroll(&mut self, notches: f32) {
        self.scroll_delta(v2(0.0, notches), false);
    }

    /// A wheel movement on both axes, in notches (`MouseScrollRelativeInput`): a touchpad's
    /// sideways swipe arrives as `delta.x` and only a horizontal container (the mod columns)
    /// takes it, a vertical one takes `delta.y` (framework `ScrollContainer.OnScroll`).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.inputs.push(Input::Scroll { delta, precise });
    }

    /// Typed text goes to the search box (`HoldFocus`).
    pub fn type_text(&mut self, s: &str) {
        // the popover has the focus (`ChangeFocus(this)`): the search box gets no text
        if self.options_open() || self.dialogs.is_visible() {
            return;
        }
        // the manage dialog's focused text box takes the text
        if self.collections_open() {
            self.collections_dialog.type_text(&mut self.tree, s);
            return;
        }
        // the mod overlay's search box takes the text; the song select's search does not get it while the overlay is open
        if self.mods_open() {
            if let Some(m) = self.mods.as_mut() {
                m.text_input(&mut self.tree, s);
            }
            return;
        }
        self.screen.type_text(&mut self.tree, s);
    }

    /// One IME event, routed like `type_text` (the focused text box's composition/result callbacks).
    pub fn ime(&mut self, event: &ImeEvent) {
        if self.options_open() || self.dialogs.is_visible() {
            return;
        }
        if self.collections_open() {
            self.collections_dialog.ime(&mut self.tree, event);
            return;
        }
        if self.mods_open() {
            if let Some(m) = self.mods.as_mut() {
                m.ime(&mut self.tree, event);
            }
            return;
        }
        self.screen.ime(&mut self.tree, event);
    }

    /// Whether a text box has the focus and IME should be allowed on the window (so gameplay keys never open a candidate window).
    pub fn ime_allowed(&self) -> bool {
        self.ime_rect().is_some()
    }

    /// The IME candidate-window rectangle (screen space, logical units) of the focused text box, if any.
    pub fn ime_rect(&self) -> Option<(Vec2, Vec2)> {
        if self.options_open() || self.dialogs.is_visible() {
            return None;
        }
        if self.collections_open() {
            return self.collections_dialog.ime_rect(&self.tree);
        }
        if self.mods_open() {
            return self.mods.as_ref().and_then(|m| m.ime_rect(&self.tree));
        }
        self.screen.ime_rect(&self.tree)
    }

    pub fn backspace(&mut self) {
        if self.mods_open() || self.dialogs.is_visible() {
            // the key press `Backspace` reaches the overlay through `key` as well: nothing more to do here
            return;
        }
        if self.collections_open() {
            self.collections_dialog.edit_key(&mut self.tree, crate::text_edit::EditKey::BackSpace, crate::text_edit::KeyMods { shift: self.shift, ctrl: self.ctrl, alt: false });
            return;
        }
        self.screen.backspace(&mut self.tree);
    }

    /// The text editing key of a window key (`None`: it is not one; the letters are the clipboard keys with Control held).
    fn search_edit_key(&self, key: HostKey) -> Option<crate::text_edit::EditKey> {
        use crate::text_edit::EditKey;
        Some(match key {
            HostKey::Left => EditKey::Left,
            HostKey::Right => EditKey::Right,
            HostKey::Home => EditKey::Home,
            HostKey::End => EditKey::End,
            HostKey::Delete => EditKey::Delete,
            HostKey::Letter('A') if self.ctrl => EditKey::A,
            HostKey::Letter('C') if self.ctrl => EditKey::C,
            HostKey::Letter('V') if self.ctrl => EditKey::V,
            HostKey::Letter('X') if self.ctrl => EditKey::X,
            _ => return None,
        })
    }

    /// The window's real modifier state. An overlay that takes the keyboard (settings opened with Ctrl+O, the beatmap
    /// listing, the profile) swallows the Ctrl or Shift release, and a Ctrl left down here makes the next Enter start the
    /// map with autoplay. lazer reads the keyboard's state at `SoloSongSelect.OnStart`, so a modifier the window says is
    /// up is released here too.
    pub fn sync_modifiers(&mut self, ctrl: bool, shift: bool) {
        if self.ctrl && !ctrl {
            self.key(HostKey::Ctrl, false);
        }
        if self.shift && !shift {
            self.key(HostKey::Shift, false);
        }
    }

    /// Whether any key is down (the selection debounce doubles while one is: `SongSelect.updateDebounce`).
    pub fn key_held(&self) -> bool {
        !self.keys_down.is_empty()
    }

    // lazer: PassThroughInputManager.cs PassThroughInputManager.syncReleasedInputs
    /// An overlay can consume a modifier release after song select saw its press.
    /// Drop stale modifiers without turning a press in another screen into a shortcut here.
    pub fn sync_released_modifiers(&mut self, ctrl: bool, shift: bool) {
        if self.ctrl && !ctrl {
            self.key(HostKey::Ctrl, false);
        }
        if self.shift && !shift {
            self.key(HostKey::Shift, false);
        }
    }

    /// A key press or release. Navigation keys go through the framework's key bindings (`GlobalActionContainer`); the keys without a
    /// framework name (page, home, end) and the screen's own keys act directly.
    pub fn key(&mut self, key: HostKey, down: bool) {
        // the modifiers of the text boxes (`PlatformAction`s are matched with the keys held)
        match key {
            HostKey::Shift => {
                self.shift = down;
                // FooterButtonRandom.OnKeyDown / OnKeyUp: `updateText(e.ShiftPressed)`
                self.footer.flash_random_text(&mut self.tree, down);
            }
            HostKey::Ctrl => self.ctrl = down,
            _ => {}
        }
        // framework: a key's release reaches every handler its press reached (`KeyBindingContainer.handleNewReleased`), so a modifier
        // released while the mod overlay, a dialog or a dropdown has the keys still leaves the song select bindings (a release of a key
        // that is not held is ignored there)
        if !down && matches!(key, HostKey::Shift | HostKey::Ctrl) {
            self.inputs.push(Input::Key(if key == HostKey::Shift { Key::LSHIFT } else { Key::LCONTROL }, false));
        }
        self.screen.filter.set_mods(crate::text_edit::KeyMods { shift: self.shift, ctrl: self.ctrl, alt: false });
        // `DialogOverlay` (`BlockNonPositionalInput`): the dialog takes every key while it is shown
        if self.dialogs.is_visible() {
            if down {
                let k = match key {
                    HostKey::Escape => Some(Key::ESCAPE),
                    HostKey::Enter => Some(Key::parse("Enter")),
                    HostKey::Space => Some(Key::parse("Space")),
                    HostKey::Digit(n) => Some(Key::parse(&format!("Number{n}"))),
                    _ => None,
                };
                if let Some(k) = k {
                    self.dialogs.key_down(&mut self.tree, &mut self.dialog_pending, k);
                }
            }
            return;
        }
        if self.mods_open() {
            // `ModSelectOverlay`: `GlobalAction.ToggleModSelection` (F1) hides it; Back, Select, Tab, Backspace, the letters (text and the column
            // hotkeys) go to its own key handling; the screen under it gets nothing.
            // lazer: UserModSelectOverlay.OnPressed (Increase/DecreaseModSpeed) -> its ModSpeedHotkeyHandler, before
            // the overlay's own keys (the prioritised GlobalActionContainer takes Control+Up/Down first).
            if down && self.ctrl && matches!(key, HostKey::Up | HostKey::Down) {
                self.apply_mod_speed(if key == HostKey::Up { 0.05 } else { -0.05 });
                return;
            }
            if down && key == HostKey::F(1) {
                self.mods_close = true;
            } else if let Some(m) = self.mods.as_mut() {
                // the arrows, Home, End and Delete move the caret and the dropdown's rows; Shift and Ctrl are the modifiers of the text boxes
                let k = match key {
                    HostKey::Escape => Some(Key::ESCAPE),
                    HostKey::Enter => Some(Key::ENTER),
                    HostKey::Space => Some(Key::SPACE),
                    HostKey::Tab => Some(Key::TAB),
                    HostKey::Backspace => Some(Key::parse("BackSpace")),
                    HostKey::Up => Some(Key::parse("Up")),
                    HostKey::Down => Some(Key::parse("Down")),
                    HostKey::PageUp => Some(Key::parse("PageUp")),
                    HostKey::PageDown => Some(Key::parse("PageDown")),
                    HostKey::Left => Some(Key::parse("Left")),
                    HostKey::Right => Some(Key::parse("Right")),
                    HostKey::Shift => Some(Key::LSHIFT),
                    HostKey::Ctrl => Some(Key::LCONTROL),
                    HostKey::Letter(c) if c.is_ascii_uppercase() => Some(Key::parse(&c.to_string())),
                    _ => None,
                };
                let edit = match key {
                    HostKey::Home => Some(crate::text_edit::EditKey::Home),
                    HostKey::End => Some(crate::text_edit::EditKey::End),
                    HostKey::Delete => Some(crate::text_edit::EditKey::Delete),
                    _ => None,
                };
                if let Some(k) = k {
                    if down {
                        m.key_down(&mut self.tree, k);
                    } else {
                        m.key_up(k);
                    }
                } else if let Some(e) = edit
                    && down
                {
                    m.edit_key_down(&mut self.tree, e);
                }
            }
            return;
        }
        // the manage-collections dialog (a focused overlay) takes the keys: Escape and Enter and the focused
        // text box's editing keys; the screen and its dropdowns get nothing
        if self.collections_open() {
            if down {
                if !self.keys_down.contains(&key) {
                    self.keys_down.push(key);
                }
            } else {
                self.keys_down.retain(|k| *k != key);
            }
            if down {
                match key {
                    HostKey::Escape => {
                        self.collections_dialog.escape(&mut self.tree, &mut self.input);
                    }
                    HostKey::Enter => {
                        self.collections_dialog.enter(&mut self.tree, &mut self.input);
                    }
                    _ => {
                        if let Some(e) = self.search_edit_key(key) {
                            let mods = crate::text_edit::KeyMods { shift: self.shift, ctrl: self.ctrl, alt: false };
                            self.collections_dialog.edit_key(&mut self.tree, e, mods);
                        }
                    }
                }
            }
            return;
        }
        // an open dropdown menu has the focus (its search text box): the keys that move its preselection, commit it or go `Back`
        // (`DropdownMenu.OnKeyDown`, `TextBox.OnCommit`, `Dropdown.Back`) go to it and not to the carousel
        if self.screen.filter.dropdown_open() {
            // lazer: the prioritised `GlobalActionContainer` takes Control+Up/Down (the speed hotkeys) before the
            // dropdown's own arrow keys; queue the action for this frame's action pass like the bindings do.
            if down && self.ctrl && matches!(key, HostKey::Up | HostKey::Down) {
                self.actions.borrow_mut().push(if key == HostKey::Up { Action::IncreaseModSpeed } else { Action::DecreaseModSpeed });
                return;
            }
            let nav = match key {
                HostKey::Up => Some(NavKey::Up),
                HostKey::Down => Some(NavKey::Down),
                HostKey::PageUp => Some(NavKey::PageUp),
                HostKey::PageDown => Some(NavKey::PageDown),
                HostKey::Home => Some(NavKey::Home),
                HostKey::End => Some(NavKey::End),
                HostKey::Enter => Some(NavKey::Enter),
                HostKey::Escape => Some(NavKey::Escape),
                _ => None,
            };
            if let Some(n) = nav {
                if down {
                    self.screen.filter.dropdown_key(&self.tree, n);
                }
                return;
            }
            // the menu's search text box: the caret keys, Delete, Ctrl+A/C/V/X
            if let Some(e) = self.search_edit_key(key) {
                if down {
                    self.screen.filter.edit_key(&mut self.tree, e);
                }
                return;
            }
            if matches!(key, HostKey::Left | HostKey::Right | HostKey::Space) {
                return;
            }
        } else if down
            && !self.options_open()
            && let Some(e) = self.search_edit_key(key)
        {
            // `SongSelectSearchTextBox` (`HoldFocus`): Delete, Ctrl+A/C/V/X and the word jumps (Ctrl with Left or Right) are its own; Home and End also
            // reach the carousel (`PlatformAction.MoveToListStart` is bound to the same keys as `LineStart`)
            let handled = self.screen.filter.edit_key(&mut self.tree, e);
            if handled && !matches!(key, HostKey::Home | HostKey::End) {
                return;
            }
        }
        // `Popover.OnKeyDown` (Escape) and `FooterButtonOptions.Popover.OnKeyDown` (Number1 to Number9) while the popover is open
        if self.options_open() {
            let k = match key {
                HostKey::Escape => Some(Key::ESCAPE),
                HostKey::Digit(n) => Some(Key::parse(&format!("Number{n}"))),
                _ => None,
            };
            if let Some(k) = k {
                self.inputs.push(Input::Key(k, down));
                return;
            }
        }
        if key == HostKey::Shift {
            self.shift = down;
            self.inputs.push(Input::Key(Key::LSHIFT, down));
            return;
        }
        if key == HostKey::Ctrl {
            self.inputs.push(Input::Key(Key::LCONTROL, down));
            return;
        }
        if key == HostKey::Delete {
            return;
        }
        if down {
            if !self.keys_down.contains(&key) {
                self.keys_down.push(key);
            }
        } else {
            self.keys_down.retain(|k| *k != key);
        }
        // lazer: Carousel.OnKeyDown: Enter is hard-coded there because the binding container matches modifiers
        // exactly ("Ctrl+Enter would be ignored" in its `OnPressed`): it activates the selection whatever modifiers
        // are held, and `SoloSongSelect.OnStart` then sees Ctrl held and starts the map with autoplay.
        if down && key == HostKey::Enter && self.ctrl {
            self.actions.borrow_mut().push(Action::Select);
            return;
        }
        let named = match key {
            HostKey::Up => Some("Up"),
            HostKey::Down => Some("Down"),
            HostKey::Left => Some("Left"),
            HostKey::Right => Some("Right"),
            HostKey::Enter => Some("Enter"),
            HostKey::Space => Some("Space"),
            _ => None,
        };
        if let Some(name) = named {
            self.inputs.push(Input::Key(Key::parse(name), down));
            return;
        }
        if !down {
            return;
        }
        match key {
            HostKey::PageUp => self.screen.model.on_action(Action::PageUp),
            HostKey::PageDown => self.screen.model.on_action(Action::PageDown),
            HostKey::Home => self.screen.model.on_action(Action::ListStart),
            HostKey::End => self.screen.model.on_action(Action::ListEnd),
            HostKey::Escape => self.screen.key(&mut self.tree, ScreenKey::Escape),
            HostKey::F(1) => self.screen.key(&mut self.tree, ScreenKey::F1),
            HostKey::F(2) if self.shift => {
                // FooterButtonRandom.OnPressed: `TriggerClick()` (flash, then the rewind `Action`)
                self.footer.flash_random(&mut self.tree);
                self.footer.rewind_action(&mut self.tree);
                self.screen.key(&mut self.tree, ScreenKey::ShiftF2)
            }
            HostKey::F(2) => {
                self.footer.flash_random(&mut self.tree);
                self.screen.key(&mut self.tree, ScreenKey::F2)
            }
            HostKey::F(3) => self.screen.key(&mut self.tree, ScreenKey::F3),
            _ => false,
        };
    }

    // ---- frames ----

    // Zero is a valid first timestamp. Dropping its interval delays both search and carousel filtering.
    fn advance_time(&mut self, now: f64) -> f64 {
        self.time.replace(now).map_or(0.0, |previous| (now - previous).max(0.0))
    }

    /// One frame at `now` (ms, monotonic, any origin): the inputs since the last frame, the layout, the carousel, the footer. Returns what
    /// the app has to act on.
    pub fn frame(&mut self, now: f64) -> Vec<HostEvent> {
        let dt = self.advance_time(now);
        self.tree.set_clock_time(ClockId(0), now);
        // the toolbar's push down, the side shift and the dim (`OsuGame.ScreenOffsetContainer`); the default changes nothing
        crate::screen_fx::apply_layout(&mut self.tree, self.content);
        // what the handlers took last frame reaches the model now (the carousel acts on a press in its next update);
        // the speed hotkeys are the host's (`SongSelect.OnPressed` -> `ModSpeedHotkeyHandler`), not the model's
        let taken: Vec<Action> = std::mem::take(&mut *self.actions.borrow_mut());
        for a in taken {
            match a {
                Action::IncreaseModSpeed => self.apply_mod_speed(0.05),
                Action::DecreaseModSpeed => self.apply_mod_speed(-0.05),
                other => {
                    self.screen.model.on_action(other);
                }
            }
        }
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, now, &inputs);
        // the scroll container acts on what its handlers took (`OnScroll`, `OnDrag`, ...) as the events come in, before this frame's update
        self.screen.model.scroll.is_dragging = self.scrolls.is_dragging();
        for c in self.scrolls.take() {
            self.screen.model.scroll.apply(c);
        }
        let mut out = Vec::new();
        // the popover container: a mouse down on its dismiss layer, Escape, the delayed hide of an item click; then the footer's Options
        // click (`FooterButtonOptions.Action`), so that the popover is made in the frame of the click, as lazer's handler does
        let mut samples = Vec::new();
        self.options.process(&mut self.tree, now, &mut samples);
        let mut footer_events = self.footer.take_events();
        if !self.mods_open() && footer_events.contains(&FooterEvent::Options) {
            self.options.toggle(&mut self.tree, &mut self.input, &self.footer, &mut samples);
        }
        footer_events.retain(|e| *e != FooterEvent::Options);
        out.extend(samples.into_iter().map(popover_sample));
        self.tooltips.update(&mut self.tree, &self.input, now);
        self.inputs = inputs;
        self.inputs.clear();
        self.screen.update_carousel(&mut self.tree, &mut self.input, dt, now);
        self.circulars.update(&mut self.tree);
        for m in self.screen.view.take_clicks() {
            if let Some(i) = self.screen.model.item_of(m) {
                self.screen.model.activate(i);
                self.screen.view.activated(&mut self.tree, m);
            }
        }
        let held = self.key_held();
        let mut screen_events = self.screen.update(&mut self.tree, dt, held);
        let visible = !self.mods_open() && !self.dialogs.is_visible() && !self.footer.options_popover_visible();
        self.tree.set_alpha(self.logo.node(), if visible { 1.0 } else { 0.0 });
        if self.logo_clicked.replace(false) && visible && let Some((s, d)) = self.screen.selected {
            screen_events.push(ScreenEvent::Play(s, d, false));
        }
        self.logo.update(&mut self.tree, &self.logo_beat, &mut crate::report::Pending::default(), now, 1.0);
        self.screen.details.process(&mut self.tree, &mut self.input);
        self.screen.process_panels(&mut self.tree, &mut self.input);
        for e in self.screen.details.take_events() {
            match e {
                // lazer: ISongSelect.AddToSearch -> FilterControl.AddToSearch
                super::details::DetailsEvent::AddToSearch(q) => self.screen.filter.add_to_search(&mut self.tree, &q),
                e => out.push(HostEvent::Details(e)),
            }
        }
        self.footer.update(&mut self.tree);
        let mut mod_events = Vec::new();
        if let Some(m) = self.mods.as_mut() {
            mod_events = m.frame(&mut self.tree, &mut self.input, dt, now);
        }
        // the cursor follows the pointer (in the scaled content's units)
        if let Some(m) = self.mouse {
            let local = crate::screen_fx::child_position_at(&self.tree, self.cursor_layer, m);
            self.tree.set_position(self.cursor, local);
        }
        self.drag.tick(now);
        self.tree.set_scale(self.cursor, osu_ui::Vec2::splat(self.menu_cursor_size * MENU_CURSOR_BASE_SCALE));
        self.tree.set_alpha(self.cursor, if self.mouse.is_some() && self.cursor_visible { 1.0 } else { 0.0 });
        // the manage dialog: its queued clicks, the delete confirmations it asks for (lazer's
        // `dialogOverlay.Push(new DeleteCollectionDialog(...))`), and what it changed for the app to save
        self.collections_dialog.update(&mut self.tree, &mut self.input, dt, now);
        for coll in self.collections_dialog.take_delete_requests() {
            self.ask_delete_collection(coll);
        }
        for change in self.collections_dialog.take_changes() {
            let colls = self.collections_dialog.collections();
            self.screen.filter.set_collections(&mut self.tree, &mut self.input, &colls);
            out.push(HostEvent::CollectionsChanged(change));
        }
        for entry in self.collections_dialog.take_pending().0 {
            if entry.kind == "sample" {
                let get = |k: &str| entry.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                out.push(HostEvent::Sample(HostSample { name: entry.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0) * get("global_volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) }));
            }
        }
        if self.dialogs_was_visible && !self.dialogs.is_visible() {
            self.collections_dialog.retake_focus(&mut self.tree);
        }
        self.dialogs_was_visible = self.dialogs.is_visible();
        self.dialogs.update(&mut self.tree, &mut self.input, &mut self.dialog_pending);
        self.tree.update();
        self.logo.refresh_input(&mut self.tree);
        self.logo.build_bars(&mut self.tree);
        self.dialog_fixups.update(&mut self.tree);
        self.collections_dialog.after_layout(&mut self.tree);
        self.screen.filter.after_layout(&mut self.tree);
        // PopoverContainer.UpdateAfterChildren, then the placement shows in this frame's tree
        let clicked = self.options.after_update(&mut self.tree, &mut self.input, &mut self.footer);
        for e in screen_events {
            match e {
                ScreenEvent::Sound(s) => out.push(HostEvent::Sample(sound_sample(s))),
                // F3: `GlobalAction.ToggleBeatmapOptions` is the Options button's hotkey: the same as clicking it
                ScreenEvent::OpenOptions => self.toggle_options(&mut out),
                // lazer: `manageCollectionsDialog.Show()` from the collection dropdown and the panel menu
                ScreenEvent::OpenCollections => self.open_collections(),
                // lazer: SoloSongSelect.OnStart: "Ctrl+Enter should start map with autoplay enabled" (the Ctrl key
                // held when the play starts marks it; the app adds the autoplay mod the way lazer sets `Mods.Value`)
                ScreenEvent::Play(s, d, _) => {
                    out.push(HostEvent::Screen(ScreenEvent::Play(s, d, self.ctrl)));
                    // The loader receives the next key-up. Clear the filter and footer modifiers too.
                    self.sync_released_modifiers(false, false);
                }
                ScreenEvent::DeleteSet(index) => self.ask_delete_set(index),
                e => out.push(HostEvent::Screen(e)),
            }
        }
        for action in clicked {
            match action {
                OptionsAction::Delete => {
                    if let Some((index, _)) = self.screen.selected {
                        self.ask_delete_set(index);
                    }
                }
                _ => out.push(HostEvent::Options(action)),
            }
        }
        out.extend(std::mem::take(&mut *self.dialog_events.borrow_mut()));
        for entry in std::mem::take(&mut self.dialog_pending.0) {
            if entry.kind == "sample" {
                let get = |k: &str| entry.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                out.push(HostEvent::Sample(HostSample { name: entry.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0) * get("global_volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) }));
            }
        }
        // The samples the mod overlay made outside an input handler (typing in its search box: `OsuTextBox` feedback samples, kept in
        // `ModsLayer.pending` by `key_down` and `text_input`).
        if let Some(m) = self.mods.as_mut() {
            for entry in std::mem::take(&mut m.pending.0) {
                if entry.kind == "sample" {
                    let get = |k: &str| entry.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                    out.push(HostEvent::Sample(HostSample { name: entry.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0) * get("global_volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) }));
                }
            }
        }
        for e in mod_events {
            match e {
                ModsEvent::Changed(v) => {
                    self.note_mods(&v);
                    out.push(HostEvent::ModsChanged(v));
                }
                ModsEvent::Closed => self.mods_close = true,
                ModsEvent::PresetsChanged(own) => out.push(HostEvent::PresetsChanged(own)),
            }
        }
        // a speed-key change since the last frame (`SelectedMods.Value = intendedMods` in lazer)
        if let Some(mods) = self.speed_pending.take() {
            out.push(HostEvent::ModsChanged(mods));
        }
        let was_open = self.mods_open();
        for f in footer_events {
            match f {
                // the footer's back button hides the overlay it is under (`ScreenFooter.BackButton` -> `OnBackButton`)
                FooterEvent::Back if was_open => self.mods_close = true,
                _ if was_open => {}
                // FooterButtonRandom.OnClick: `rewindSearch |= e.ShiftPressed`
                FooterEvent::Random if self.shift => {
                    self.footer.rewind_action(&mut self.tree);
                    self.screen.key(&mut self.tree, ScreenKey::ShiftF2);
                }
                FooterEvent::Random => {
                    self.screen.key(&mut self.tree, ScreenKey::F2);
                }
                FooterEvent::PreviousRandom => {
                    // the right button's `OnMouseUp` -> `TriggerClick()`
                    self.footer.flash_random(&mut self.tree);
                    self.footer.rewind_action(&mut self.tree);
                    self.screen.key(&mut self.tree, ScreenKey::ShiftF2);
                }
                other => out.push(HostEvent::Footer(other)),
            }
        }
        if std::mem::take(&mut self.mods_close) && self.mods_open() {
            self.close_mods();
            out.push(HostEvent::ModsClosed);
        }
        out.extend(std::mem::take(&mut *self.samples.borrow_mut()).into_iter().map(HostEvent::Sample));
        // the key samples of the search box and of the open dropdown's text box
        for entry in self.screen.filter.take_pending() {
            if entry.kind == "sample" {
                let get = |k: &str| entry.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                out.push(HostEvent::Sample(HostSample { name: entry.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0) * get("global_volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) }));
            }
        }
        if let Some(id) = self.screen.filter.take_collection_filter_change() {
            out.push(HostEvent::CollectionFilterChanged(id));
        }
        if let Some((min, max)) = self.screen.filter.take_star_bounds_change() {
            out.push(HostEvent::StarBoundsChanged(min, max));
        }
        while let Some(c) = self.screen.filter.take_toggled_collection() {
            out.push(HostEvent::CollectionToggled(c));
        }
        out
    }

    /// The window draws the menu cursor itself, over every overlay and tooltip (`menu_cursor_quad`): the tree stops drawing its sprite.
    pub fn take_cursor_out(&mut self) {
        crate::cursor::hide_menu_cursor_sprite(&mut self.tree, self.cursor);
    }

    /// The menu cursor's quad in window pixels (after a frame's update), for the window to draw last.
    pub fn cursor_quad(&self) -> Option<osu_render::UiQuad> {
        crate::cursor::menu_cursor_quad(&self.tree, self.cursor)
    }

    // lazer: SongSelect.cs SongSelect.LogoSuspending and OsuScreen.cs OsuScreen.LogoArriving
    pub fn logo_pose(&self) -> LogoPose {
        let id = self.logo.node();
        let node = self.tree.node(id);
        let size = self.tree.relative_to_absolute_factor(node.parent.expect("song select logo has a parent"));
        let centre = self.tree.anchor_position(id) + self.tree.draw_position(id);
        let position = if size.x > 0.0 && size.y > 0.0 { centre / size } else { v2(0.5, 0.5) };
        LogoPose { position, scale: node.scale, alpha: node.alpha }
    }

    /// Starts the current screen's transition at the screen stack's clock.
    pub fn transition(&mut self, now: f64, arriving: bool, resuming: bool, focus_selected: bool) {
        self.tree.set_clock_time(ClockId(0), now);
        self.tree.update();
        self.time = Some(now);
        self.inputs.clear();
        if !arriving {
            // lazer: PassThroughInputManager.cs PassThroughInputManager.syncReleasedInputs
            // The loader owns subsequent releases. End this host's bindings now, before
            // the next frame can repeat Enter for the whole time the player was away.
            self.inputs.extend(self.input.state.keys.iter().copied().map(|k| Input::Key(k, false)));
            if !self.inputs.is_empty() {
                self.input.update(&mut self.tree, now, &self.inputs);
                self.inputs.clear();
            }
            self.input.cancel_all_mouse_buttons(&mut self.tree, now);
            self.actions.borrow_mut().clear();
            self.keys_down.clear();
            self.sync_released_modifiers(false, false);
            self.inputs.clear();
        }
        self.screen.transition(&mut self.tree, arriving, resuming, focus_selected);
        if arriving {
            self.footer.show(&mut self.tree);
            self.tree.set_scale(self.logo.node(), v2(0.2, 0.2));
            self.tree.apply_op(self.logo.node(), Op::ScaleTo { scale: v2(0.4, 0.4), duration: crate::fast_mode::duration(240.0), easing: Easing::OutQuint });
        } else {
            self.tree.set_alpha(self.logo.node(), 0.0);
            self.footer.hide(&mut self.tree);
        }
    }

    /// Advances a suspended screen's drawables without giving it input or dispatching events.
    pub fn tick_suspended(&mut self, now: f64) {
        let dt = self.advance_time(now);
        self.tree.set_clock_time(ClockId(0), now);
        self.screen.view.update(&mut self.tree, &mut self.input, &mut self.screen.model, dt, now);
        self.tree.update();
    }

    /// Appends the screen's drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
    }
}

/// The `HostSample` of a popover sound.
fn popover_sample(name: &'static str) -> HostEvent {
    HostEvent::Sample(HostSample { name: name.into(), frequency: 1.0, volume: 1.0, balance: 0.0 })
}

/// The sample of a carousel sound (`SongSelect/...` of lazer's sample store).
pub fn sound_sample(sound: Sound) -> HostSample {
    let (name, frequency) = match sound {
        Sound::Traversal | Sound::ChangeDifficulty => ("SongSelect/select-difficulty", 1.0),
        Sound::ChangeSet => ("SongSelect/select-expand", 1.0),
        Sound::ToggleGroup => ("SongSelect/select-group", 1.0),
        Sound::RandomSpin(f) => ("SongSelect/random-spin", f),
        Sound::RandomSelect => ("SongSelect/select-random", 1.0),
        Sound::GenericError => ("UI/generic-error", 1.0),
    };
    HostSample { name: name.to_string(), frequency, volume: 1.0, balance: 0.0 }
}

/// lazer: MenuCursorContainer.Cursor `base_scale`.
const MENU_CURSOR_BASE_SCALE: f32 = 0.15;
/// lazer: OsuConfigManager `MenuCursorSize` default.
const MENU_CURSOR_SIZE: f32 = 1.0;

#[cfg(test)]
mod transition_tests {
    use super::*;

    #[test]
    fn entering_the_left_wedge_centres_the_selection_once_and_blocks_plain_wheel_input() {
        use super::super::data::DifficultyInfo;
        let sets = (1..=16).map(|i| {
            let mut set = SetInfo::new(i, format!("Map {i:02}"), "Artist", "Creator");
            set.difficulties = vec![DifficultyInfo { name: "Normal".into(), md5: Some(i.to_string().into()), star_rating: Some(2.0), ..DifficultyInfo::default() }].into();
            set
        }).collect();
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1280.0, 720.0], sets);
        host.screen.model.set_current_beatmap(Some((5, 0)));
        host.screen.set_global_beatmap(&mut host.tree, Some((5, 0)));
        host.mouse_move(982.0, 350.0);
        for now in [1.0, 100.0, 500.0, 1000.0] {
            host.frame(now);
        }
        let selected = host.screen.model.current_selection_item().expect("a selection to scroll back to");
        let centred = host.screen.model.scroll.target;
        host.scroll(-3.0);
        host.frame(1020.0);
        assert!(host.screen.model.scroll.target > centred);
        host.mouse_move(300.0, 115.0);
        host.frame(1040.0);
        assert_eq!(host.screen.model.scroll.target, centred, "entering even over the title resets the list");
        host.scroll(-1.0);
        host.frame(1060.0);
        assert_eq!(host.screen.model.scroll.target, centred, "the left area consumes a plain wheel step");
        host.screen.model.on_scroll(-1.0);
        host.mouse_move(310.0, 308.0);
        host.frame(1080.0);
        assert!(host.screen.model.scroll.target > centred, "moving within the left area must not keep resetting it");
        host.mouse_move(954.0, 340.0);
        host.frame(1100.0);
        host.mouse_move(310.0, 308.0);
        host.frame(1120.0);
        assert_eq!(host.screen.model.scroll.target, centred);
        assert_eq!(host.screen.model.current_selection_item(), Some(selected));
    }

    #[test]
    fn returning_from_a_play_does_not_repeat_the_enter_that_started_it() {
        use super::super::data::DifficultyInfo;
        let mut set = SetInfo::new(1, "Map", "Artist", "Creator");
        set.difficulties = vec![DifficultyInfo { name: "Normal".into(), md5: Some("test".into()), star_rating: Some(2.0), ..DifficultyInfo::default() }].into();
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1280.0, 720.0], vec![set]);
        let starts = |events: &[HostEvent]| events.iter().filter(|e| matches!(e, HostEvent::Screen(ScreenEvent::Play(..)))).count();
        for now in [1.0, 100.0, 500.0, 1000.0] {
            host.frame(now);
        }
        host.key(HostKey::Enter, true);
        assert_eq!(starts(&host.frame(1010.0)) + starts(&host.frame(1020.0)), 1);
        host.transition(1020.0, false, false, true);
        // Enter is released over the loader. This host won't receive the key-up.
        host.tick_suspended(1200.0);
        host.transition(18000.0, true, true, false);
        for now in [18001.0, 18015.0, 18500.0] {
            assert_eq!(starts(&host.frame(now)), 0, "Quit should leave song select open");
        }
        assert!(!host.key_held());
        host.key(HostKey::Enter, true);
        host.key(HostKey::Enter, false);
        assert_eq!(starts(&host.frame(18600.0)) + starts(&host.frame(18610.0)), 1);
    }

    #[test]
    fn autoplay_needs_a_current_control_press_after_quitting_or_closing_an_overlay() {
        use super::super::data::DifficultyInfo;
        let mut set = SetInfo::new(1, "Map", "Artist", "Creator");
        set.difficulties = vec![DifficultyInfo { name: "Normal".into(), md5: Some("test".into()), star_rating: Some(2.0), ..DifficultyInfo::default() }].into();
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1280.0, 720.0], vec![set]);
        let mut now = 0.0;
        for (ctrl, released, expected) in [(true, false, true), (false, false, false), (true, true, false), (true, false, true)] {
            for dt in [1.0, 100.0, 500.0, 1000.0] {
                let events = host.frame(now + dt);
                assert!(!events.iter().any(|e| matches!(e, HostEvent::Screen(ScreenEvent::Play(..)))));
            }
            if ctrl {
                host.key(HostKey::Ctrl, true);
            }
            if released {
                // An overlay handled KeyUp. Only the window's modifier state reached song select.
                host.sync_released_modifiers(false, false);
            }
            host.key(HostKey::Enter, true);
            let starts: Vec<bool> = host.frame(now + 1010.0).into_iter().chain(host.frame(now + 1020.0)).filter_map(|e| {
                if let HostEvent::Screen(ScreenEvent::Play(_, _, autoplay)) = e { Some(autoplay) } else { None }
            }).collect();
            assert_eq!(starts, [expected], "ctrl {ctrl}, released behind overlay {released}");
            host.transition(now + 1020.0, false, false, true);
            now += 8000.0;
            host.transition(now, true, true, false);
        }
    }

    // lazer: SongSelect.CreateFooterButtons (`errorSample`), ScreenFooterButton.OnClick -> Flash, FooterButtonRandom.OnPressed -> TriggerClick
    #[test]
    fn a_failed_random_or_rewind_plays_the_error_sample_and_the_keys_flash_the_button() {
        for shift in [false, true] {
            let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1366.0, 768.0], Vec::new());
            host.frame(100.0);
            host.frame(2000.0);
            assert_eq!(host.footer.random_flash_alpha(&host.tree), 0.0);
            if shift {
                host.key(HostKey::Shift, true);
            }
            host.key(HostKey::F(2), true);
            let events = host.frame(2010.0);
            let errors = events.iter().filter(|e| matches!(e, HostEvent::Sample(s) if s.name == "UI/generic-error")).count();
            assert_eq!(errors, 1, "nothing to pick (shift {shift})");
            assert!(host.footer.random_flash_alpha(&host.tree) > 0.5, "the key flashes the button (shift {shift})");
        }
    }

    #[test]
    fn visible_toolbar_fits_the_screen_but_not_the_tooltip_or_cursor() {
        use crate::screen_fx::{layout, set_layout, ScreenLayout};
        let before = layout();
        set_layout(ScreenLayout { top_inset: 40.0, ..ScreenLayout::default() });
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1280.0, 720.0], Vec::new());
        for (i, (w, h)) in [(1280.0, 720.0), (1920.0, 1080.0)].into_iter().enumerate() {
            host.resize(w, h);
            host.mouse_move(686.0, 368.0);
            host.frame(100.0 + i as f64 * 100.0);
            let tree = &host.tree;
            let q = tree.screen_space_draw_quad(host.tooltips.root);
            assert!(q.tl.distance(Vec2::ZERO) < 0.001);
            assert!(q.br.distance(v2(w, h)) < 0.001);
            assert!(tree.node(host.content).scale.y < tree.node(host.cursor_layer).scale.y);
            assert_eq!(tree.node(host.cursor_layer).scale.y, h / 768.0);
            let pointer = tree.screen_space_draw_quad(host.cursor).tl;
            assert!(pointer.distance(v2(686.0, 368.0)) < 0.001);
        }
        set_layout(before);
    }

    #[test]
    fn song_select_suspends_and_resumes_with_the_details_panel() {
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1366.0, 768.0], Vec::new());
        let screen = host.screen.root;
        let details = host.screen.details.root;
        host.transition(0.0, false, false, true);
        assert!(host.screen.view.visually_focus_selected);
        host.tick_suspended(100.0);
        assert!((host.tree.node(screen).alpha - 0.13168724).abs() < 1e-6);
        assert_eq!(host.tree.node(details).alpha, 0.75);
        assert!((host.tree.node(details).position.x - (-89.71836)).abs() < 1e-4);
        host.tick_suspended(600.0);
        assert_eq!(host.tree.node(screen).alpha, 0.0);
        assert_eq!(host.tree.node(details).position.x, -150.0);
        host.transition(600.0, true, true, false);
        assert!(!host.screen.view.visually_focus_selected);
        host.tick_suspended(750.0);
        assert_eq!(host.tree.node(screen).alpha, 0.96875);
        assert!((host.tree.node(details).position.x - (-35.595703)).abs() < 1e-4);
        host.tick_suspended(1200.0);
        assert_eq!(host.tree.node(screen).alpha, 1.0);
        assert_eq!(host.tree.node(details).position.x, 0.0);
    }

    #[test]
    fn song_select_footer_slides_out_and_can_reverse_before_it_hides() {
        let mut host = SongSelectHost::new(FontStore::new(100.0), Path::new(""), [1366.0, 768.0], Vec::new());
        let footer = host.footer.root;
        host.tick_suspended(600.0);
        let shown_y = host.tree.node(footer).position.y;
        host.transition(600.0, false, false, true);
        host.tick_suspended(850.0);
        let halfway_y = host.tree.node(footer).position.y;
        assert!(halfway_y > shown_y);
        assert_eq!(host.tree.node(footer).alpha, 1.0);
        host.tick_suspended(1100.0);
        assert!(host.tree.node(footer).position.y > halfway_y);
        assert_eq!(host.tree.node(footer).alpha, 0.0);

        host.transition(1100.0, true, true, false);
        host.tick_suspended(1600.0);
        host.transition(1600.0, false, false, true);
        host.tick_suspended(1750.0);
        host.transition(1750.0, true, true, false);
        host.tick_suspended(2250.0);
        assert_eq!(host.tree.node(footer).position.y, shown_y);
        assert_eq!(host.tree.node(footer).alpha, 1.0);
    }

    /// lazer: `GlobalActionContainer.songSelectKeyBindings` (Shift+Left / Shift+Right / Shift+Enter expand groups,
    /// Control+Up / Control+Down change the speed mod), driven through `SongSelectHost::key` as the window drives it.
    #[test]
    fn shift_group_keys_and_ctrl_speed_keys_reach_the_carousel_and_the_mods() {
        use super::super::carousel::Model;
        use super::super::criteria::GroupMode;
        use super::super::data::DifficultyInfo;
        use crate::mod_select::model::{Mod, ModDef, SettingValue};

        let sets: Vec<SetInfo> = ["Alpha", "Alpha", "Beta", "Beta"]
            .iter()
            .enumerate()
            .map(|(i, artist)| {
                let mut s = SetInfo::new(i as u64 + 1, format!("Title {i}"), *artist, "Creator");
                s.difficulties = vec![DifficultyInfo { name: "Normal".into(), md5: Some(format!("md5-{i}").into()), star_rating: Some(1.0), ..DifficultyInfo::default() }].into();
                s
            })
            .collect();
        let assets = crate::manifest_dir().join("../../.assets/lazer");
        let mut host = SongSelectHost::new(FontStore::new(100.0), &assets, [1366.0, 768.0], sets);
        host.frame(0.0);
        host.frame(100.0);
        host.screen.filter.set_group(&mut host.tree, GroupMode::Artist);
        host.frame(200.0);
        host.frame(350.0); // SongSelect's 250 ms elapsed. The carousel starts its own 100 ms delay.
        host.frame(500.0);
        let group_titles = |host: &SongSelectHost| -> Vec<String> {
            host.screen.model.items.iter().filter_map(|it| match it.model { Model::Group(k) => Some(host.screen.model.group_def(k).title.clone()), _ => None }).collect()
        };
        let expanded = |host: &SongSelectHost| -> Vec<String> {
            host.screen.model.items.iter().filter_map(|it| match it.model { Model::Group(k) if it.expanded => Some(host.screen.model.group_def(k).title.clone()), _ => None }).collect()
        };
        assert_eq!(group_titles(&host), ["A", "B"], "grouped by artist (first letter)");
        assert!(expanded(&host).is_empty(), "no group expanded at first: {:?}", expanded(&host));

        // Shift+Right expands the next group.
        host.key(HostKey::Shift, true);
        host.key(HostKey::Right, true);
        host.key(HostKey::Right, false);
        host.key(HostKey::Shift, false);
        host.frame(600.0);
        host.frame(700.0);
        assert_eq!(expanded(&host).len(), 1, "Shift+Right expanded a group: {:?}", expanded(&host));

        // Shift+Enter toggles the current group closed again.
        host.key(HostKey::Shift, true);
        host.key(HostKey::Enter, true);
        host.key(HostKey::Enter, false);
        host.key(HostKey::Shift, false);
        host.frame(800.0);
        host.frame(900.0);
        assert!(expanded(&host).is_empty(), "Shift+Enter toggled the group closed: {:?}", expanded(&host));

        // Control+Up raises the speed mod (DT 1.25 -> 1.30) and reports the new mods, as `SelectedMods` does in lazer.
        let map = crate::mod_select::footer::MapInfo { stars: 1.0, bpm: 120.0, cs: 4.0, ar: 5.0, od: 5.0, hp: 5.0 };
        let mut dt = Mod::new(ModDef::find("DT").unwrap());
        dt.set_setting("SpeedChange", SettingValue::Double(1.25));
        host.set_footer_mods(std::slice::from_ref(&dt), map);
        host.key(HostKey::Ctrl, true);
        host.key(HostKey::Up, true);
        host.key(HostKey::Up, false);
        host.key(HostKey::Ctrl, false);
        let mut events = host.frame(1000.0);
        events.extend(host.frame(1100.0));
        let changed = events.iter().find_map(|e| match e { HostEvent::ModsChanged(m) => Some(m.clone()), _ => None }).expect("Control+Up reported the changed mods");
        let dt = changed.iter().find(|m| m.def.acronym == "DT").expect("DT still selected");
        assert!((dt.double("SpeedChange") - 1.30).abs() < 1e-9, "DT speed 1.30, got {}", dt.double("SpeedChange"));

        // Control+Down in the open mod select lowers it again and updates the overlay's selection.
        host.open_mods(&changed, map);
        host.frame(1200.0);
        host.key(HostKey::Ctrl, true);
        host.key(HostKey::Down, true);
        host.key(HostKey::Down, false);
        host.key(HostKey::Ctrl, false);
        let mut events = host.frame(1300.0);
        events.extend(host.frame(1400.0));
        let changed = events.iter().find_map(|e| match e { HostEvent::ModsChanged(m) => Some(m.clone()), _ => None }).expect("Control+Down in mod select reported the changed mods");
        let dt = changed.iter().find(|m| m.def.acronym == "DT").expect("DT still selected");
        assert!((dt.double("SpeedChange") - 1.25).abs() < 1e-9, "DT speed 1.25, got {}", dt.double("SpeedChange"));

        // Control pressed in song select and released inside mod select is released for the bindings too: a plain Up afterwards
        // moves the selection and does not change the speed (`KeyBindingContainer.handleNewReleased`).
        host.key(HostKey::F(1), true);
        host.key(HostKey::F(1), false);
        host.frame(1500.0);
        host.frame(2500.0);
        host.key(HostKey::Ctrl, true);
        host.open_mods(&changed, map);
        host.frame(2600.0);
        host.key(HostKey::Ctrl, false);
        host.key(HostKey::F(1), true);
        host.key(HostKey::F(1), false);
        host.frame(2700.0);
        host.frame(3700.0);
        host.key(HostKey::Up, true);
        host.key(HostKey::Up, false);
        let mut events = host.frame(3800.0);
        events.extend(host.frame(3900.0));
        assert!(!events.iter().any(|e| matches!(e, HostEvent::ModsChanged(_))), "Up after Control was released in mod select changed the mods");
    }

    /// lazer: `ModSelectOverlay.PopOut` collapses the customisation panel (`ExpandedState = Collapsed`) while it fades out, and the
    /// framework's `ScrollContainer.OnKeyDown` pages the columns on PageUp / PageDown.
    #[test]
    fn closing_the_mod_select_collapses_its_customisation_panel_and_page_keys_page_the_columns() {
        use crate::mod_select::model::{Mod, ModDef};

        let assets = crate::manifest_dir().join("../../.assets/lazer");
        let map = crate::mod_select::footer::MapInfo { stars: 1.0, bpm: 120.0, cs: 4.0, ar: 5.0, od: 5.0, hp: 5.0 };
        let dt = Mod::new(ModDef::find("DT").unwrap());
        let mut host = SongSelectHost::new(FontStore::new(100.0), &assets, [1366.0, 768.0], Vec::new());
        host.frame(0.0);
        host.frame(100.0);
        host.open_mods(std::slice::from_ref(&dt), map);
        host.frame(200.0);
        host.frame(300.0);
        host.frame(500.0);
        let column_target = |host: &SongSelectHost| host.mods.as_ref().map_or(0.0, ModsLayer::column_scroll_target);
        assert_eq!(column_target(&host), 0.0, "the columns scroll in to the start");

        // PageDown / PageUp page the columns by one displayable width.
        host.key(HostKey::PageDown, true);
        host.key(HostKey::PageDown, false);
        host.frame(600.0);
        let paged = column_target(&host);
        assert!(paged > 0.0, "PageDown scrolled the columns (target {paged})");
        host.key(HostKey::PageUp, true);
        host.key(HostKey::PageUp, false);
        host.frame(700.0);
        assert!(column_target(&host) < paged, "PageUp scrolled the columns back (target {}, was {paged})", column_target(&host));

        // Hovering the customisation header (DT has settings) opens the panel.
        let expanded = |host: &SongSelectHost| host.mods.as_ref().is_some_and(ModsLayer::customisation_expanded);
        let point = host.mods.as_ref().unwrap().customisation_header_point(&host.tree);
        host.mouse_move(point.x, point.y);
        host.frame(800.0);
        host.frame(900.0);
        assert!(expanded(&host), "hovering the header opens the customisation panel");

        // Closing collapses it at once, not on the next opening.
        host.key(HostKey::F(1), true);
        host.key(HostKey::F(1), false);
        host.frame(1000.0);
        assert!(!host.mods_open(), "F1 closed the mod select");
        assert!(!expanded(&host), "closing collapsed the customisation panel");
        host.open_mods(std::slice::from_ref(&dt), map);
        assert!(!expanded(&host), "reopening does not resurrect the expanded panel to collapse during PopIn");
        host.mouse_move(5.0, 5.0);
        host.frame(1100.0);
        host.frame(1200.0);
        assert!(!expanded(&host), "the panel stays collapsed after reopening (the pointer is not over its header)");
    }
}
