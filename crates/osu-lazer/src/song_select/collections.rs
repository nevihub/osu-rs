//! Lazer's manage-collections dialog: the list of the user's collections (each a text box with its name and a
//! beatmap count, a delete button with a confirmation, a search box filtering the list, and a new-collection
//! entry pinned at the bottom), shown over song select.
//!
//! The collections are osu-rs's own data (the caller hands the dialog the merged list it gives the collection
//! dropdown and takes the changes back out through [`ManageCollectionsDialog::take_changes`]); nothing here
//! writes to lazers database. Lazer's list is ordered by name in its realm query, so rows are made and remade
//! in that order: a created collection's row is appended (its layout position is its sorted place), a renamed
//! one is taken out and put back at the end with its new layout position, exactly as lazers
//! `DrawableCollectionList.collectionsChanged` removes and reinserts the changed item.
//!
//! lazer: osu.Game/Collections/ManageCollectionsDialog.cs ManageCollectionsDialog,
//! osu.Game/Collections/DrawableCollectionList.cs DrawableCollectionList,
//! osu.Game/Collections/DrawableCollectionListItem.cs DrawableCollectionListItem (ItemContent, ItemTextBox, DeleteButton),
//! osu.Game/Collections/DeleteCollectionDialog.cs DeleteCollectionDialog (the confirmation is the host's `DeletionDialog`),
//! osu.Game/Graphics/Containers/OsuRearrangeableListItem.cs OsuRearrangeableListItem
//!
//! shortcut: lazers rows have `ShowDragHandle.Value = false` ("we don't support rearranging and always use
//! alphabetical sort"), so there is no drag-to-reorder here: the handle is built (hidden, as in the source) but
//! dragging a row does nothing, until lazer supports user sorting.
//! shortcut: no `OverlayColourProvider` is resolved for the text boxes (the oracle host resolves none, so the
//! fallbacks of `OsuTextBox.load`/`FocusedTextBox.load` are used: selection magenta, commit yellow, search
//! background `Color4(10,10,10)`); upgrade when a screen gives this dialog a provider.
//! (Clicking a text box places the caret at the click point, dragging selects and a double-click selects the word:
//! the framework `TextBox` mouse handling, in `TextBoxView`.)

use super::data::CollectionInfo;
use super::screen::Env;
use super::ui::{fill_box, fill_container, font, named, sprite_icon, text, Glyphs};
use crate::colour::{darken, from_hex, OsuColour};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::player_loader::widgets::IconButton;
use crate::report::{Pending, Reporter, SamplePlay};
use crate::results::scroll::Scroll;
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, Feedback, KeyMods};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: DrawableCollectionListItem.item_height
const ITEM_HEIGHT: f32 = 45.0;
/// lazer: DrawableCollectionListItem.button_width (`item_height * 0.75`)
const BUTTON_WIDTH: f32 = ITEM_HEIGHT * 0.75;
/// lazer: DrawableCollectionListItem.ItemTextBox.count_text_size
const COUNT_TEXT_SIZE: f32 = 12.0;
/// lazer: ManageCollectionsDialog.enter_duration / exit_duration
const ENTER_DURATION: f64 = 500.0;
const EXIT_DURATION: f64 = 200.0;

/// What changed in the user's collections since the last call (lazer's realm writes, for the app to keep as its own).
#[derive(Clone, Debug, PartialEq)]
pub enum CollectionChange {
    /// A collection was created through the new-collection entry (`NewCollectionEntryItem.OnCommit`).
    Created(CollectionInfo),
    /// Membership of the played or selected difficulty changed.
    Toggled(CollectionInfo),
    /// A collection was renamed in place (`ItemContent.onCommit`).
    Renamed(CollectionInfo),
    /// A collection was deleted (`DeleteButton.deleteCollection`, at once or after the confirmation).
    Deleted(String),
}

struct Silent;
impl Reporter for Silent {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    None,
    Search,
    NewEntry,
    Item(NodeId),
}

struct Item {
    id: String,
    row: NodeId,
    text_box: TextBoxView,
    matching: Cell<bool>,
}

struct Inner {
    root: NodeId,
    flow: NodeId,
    scroll: RefCell<Scroll>,
    search: RefCell<TextBoxView>,
    new_box: RefCell<TextBoxView>,
    close: IconButton,
    items: RefCell<Vec<Item>>,
    /// the collections by name (the order the list lays them out in)
    collections: RefCell<Vec<CollectionInfo>>,
    visible: Cell<bool>,
    /// an overlay over this dialog (the delete confirmation) has the focus: the search box does not retake it
    focus_blocked: Cell<bool>,
    focused: Cell<Focus>,
    search_term: RefCell<String>,
    pending: RefCell<Pending>,
    changes: RefCell<Vec<CollectionChange>>,
    delete_requests: RefCell<Vec<CollectionInfo>>,
    confirmed: Rc<RefCell<Vec<String>>>,
    /// clicks queued by the handlers until `update` (a handler cannot rebuild rows: it has no input manager)
    focus_requests: Rc<RefCell<Vec<Focus>>>,
    delete_clicks: Rc<RefCell<Vec<String>>>,
    now: Cell<f64>,
    glyphs: Glyphs,
    playback: LastHoverPlayback,
}

type Shared = Rc<Inner>;

/// lazer: ManageCollectionsDialog (an `OsuFocusedOverlayContainer`): the dialog over song select. Cloning gives
/// another handle to the same dialog.
#[derive(Clone)]
pub struct ManageCollectionsDialog {
    i: Shared,
}

pub(crate) fn sort_collections(collections: &[CollectionInfo]) -> Vec<CollectionInfo> {
    // lazer: DrawableCollectionList / CollectionDropdown (`All<BeatmapCollection>().OrderBy(c => c.Name)`; the
    // dropdown's ordering, case-insensitive then ordinal, is what `FilterControl::set_collections` uses)
    let mut sorted = collections.to_vec();
    sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
    sorted
}

fn matches(term: &str, name: &str) -> bool {
    if term.is_empty() {
        return true;
    }
    let lower = name.to_lowercase();
    term.split_whitespace().all(|w| lower.contains(&w.to_lowercase()))
}

/// lazer: CommonStrings.ItemsCount (the oracle runs in the invariant culture, where the plural reads "2 item")
fn items_count_text(count: usize) -> String {
    format!("{count} item")
}

fn new_collection_id() -> String {
    // lazer: `new BeatmapCollection(name)` takes `Guid.NewGuid()`; osu-rs has no uuid source, so a GUID-shaped
    // string from the clock, the process and a counter (its value only has to be unique and stable for the entry)
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut x = nanos ^ ((std::process::id() as u64) << 32) ^ CTR.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (x >> 32) as u32,
        (x >> 16) & 0xffff,
        (x >> 8) & 0xffff,
        x & 0xffff,
        x & 0xffff_ffff_ffff
    )
}

/// The search box's configuration (`FocusedTextBox.load` with no colour provider resolved).
fn search_text_box_cfg() -> TextBoxCfg {
    TextBoxCfg {
        font: font(Typeface::Torus, 20.0, FontWeight::Regular),
        font_size: 20.0,
        background: Color4::new(10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0, 1.0),
        background_focused: Color4::new(10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0, 1.0),
        selection_colour: from_hex("f95aff"),
        commit_colour: from_hex("ffcc22"),
        placeholder_text: "type to search".to_string(),
        placeholder_font: font(Typeface::Torus, 20.0, FontWeight::Regular),
        placeholder_colour: from_hex("b4b4b4"),
        placeholder_margin: 2.0,
        placeholder_type: None,
        placeholder_tween: false,
        focused: true,
        text_shear: 0.0,
        caret_start_width: 0.0,
    }
}

/// One row's text box configuration: a created collection's (`ItemTextBox`) or the new entry's.
fn item_text_box_cfg(created: bool, colours: &OsuColour) -> TextBoxCfg {
    let size = if created { (ITEM_HEIGHT - COUNT_TEXT_SIZE) * 0.5 } else { ITEM_HEIGHT * 0.5 };
    TextBoxCfg {
        font: font(Typeface::Torus, size, FontWeight::Regular),
        font_size: size,
        background: darken(colours.grey_sea_foam_darker, 0.5),
        background_focused: colours.grey_sea_foam,
        selection_colour: from_hex("f95aff"),
        commit_colour: colours.yellow,
        placeholder_text: if created { String::new() } else { "Create a new collection".to_string() },
        placeholder_font: font(Typeface::Torus, size, FontWeight::Regular),
        placeholder_colour: from_hex("b4b4b4"),
        placeholder_margin: 2.0,
        placeholder_type: None,
        placeholder_tween: false,
        focused: false,
        text_shear: 0.0,
        caret_start_width: 0.0,
    }
}

/// One list row (`DrawableCollectionListItem`, or `NewCollectionEntryItem` for the entry). With `d` (rows built
/// after the dialog's shared state exists) its delete and focus clicks queue into the dialog.
fn build_row(
    d: Option<&Shared>,
    glyphs: &Glyphs,
    playback: &LastHoverPlayback,
    tree: &mut Tree,
    input: &mut InputManager,
    parent: NodeId,
    coll: Option<&CollectionInfo>,
) -> (NodeId, TextBoxView) {
    let colours = OsuColour::new();
    let created = coll.is_some();
    let row = named(tree, parent, if created { "DrawableCollectionListItem" } else { "NewCollectionEntryItem" });
    tree.set_relative_size_axes(row, Axes::X);
    tree.set_auto_size_axes(row, Axes::Y);
    tree.set_masking(row, true);
    tree.set_corner_radius(row, 10.0);
    tree.set_corner_exponent(row, 2.5);
    // OsuRearrangeableListItem.load: HoverClickSounds, then the grid of handle + content
    add_hover_sounds(tree, input, row, HoverSampleSet::Default, true, playback.clone(), Rc::new(Cell::new(true)));
    let grid = tree.add(row, Kind::Grid);
    tree.set_type_name(grid, "GridContainer");
    tree.set_relative_size_axes(grid, Axes::X);
    tree.set_auto_size_axes(grid, Axes::Y);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);

    // the drag handle cell (hidden: ShowDragHandle.Value = false in the source); add_grid_cell returns the content
    let handle_box = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.set_anchor(handle_box, Anchor::CENTRE);
    tree.set_origin(handle_box, Anchor::CENTRE);
    tree.set_auto_size_axes(handle_box, Axes::BOTH);
    tree.set_padding(handle_box, MarginPadding { left: 5.0, right: 5.0, ..MarginPadding::default() });
    tree.set_alpha(handle_box, 0.0);
    let handle = osu_ui::icons::add_sprite_icon(tree, handle_box, glyphs.bars.clone());
    tree.set_type_name(handle, "PlaylistItemHandle");
    tree.set_size(handle, v2(12.0, 12.0));
    tree.set_always_present(handle, true);
    tree.set_alpha(handle, 0.0);

    // the content cell (its content is the ItemContent)
    let content = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    tree.set_type_name(content, "ItemContent");
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_height(content, ITEM_HEIGHT);

    if let Some(coll) = coll {
        // ItemContent.load: the DeleteButton for a managed collection
        let db = named(tree, content, "DeleteButton");
        tree.set_relative_size_axes(db, Axes::Y);
        tree.set_width(db, BUTTON_WIDTH + ITEM_HEIGHT / 2.0);
        tree.set_anchor(db, Anchor::CENTRE_RIGHT);
        tree.set_origin(db, Anchor::CENTRE_RIGHT);
        tree.set_input(db, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        add_hover_sounds(tree, input, db, HoverSampleSet::Default, true, playback.clone(), Rc::new(Cell::new(true)));
        let clickable = tree.add(db, Kind::Container);
        tree.set_relative_size_axes(clickable, Axes::BOTH);
        let fade = tree.add(clickable, Kind::Container);
        tree.set_relative_size_axes(fade, Axes::BOTH);
        tree.set_alpha(fade, 0.1);
        let bg = fill_box(tree, fade);
        tree.set_colour(bg, ColourInfo::from_color4(colours.red));
        let icon = sprite_icon(tree, fade, glyphs.trash.clone(), 10.0);
        tree.set_anchor(icon, Anchor::CENTRE_RIGHT);
        tree.set_origin(icon, Anchor::CENTRE);
        tree.set_x(icon, -BUTTON_WIDTH * 0.6);
        if let Some(d) = d {
            let clicks = d.delete_clicks.clone();
            let id = coll.id.clone();
            input.set_handler(
                db,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    // lazer: DeleteButton.OnHover / OnHoverLost / OnClick
                    EventKind::Hover => {
                        tree.apply_op(fade, Op::FadeTo { alpha: 1.0, duration: 100.0, easing: Easing::Out });
                        false
                    }
                    EventKind::HoverLost => {
                        tree.apply_op(fade, Op::FadeTo { alpha: 0.1, duration: 100.0, easing: Easing::Out });
                        false
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        tree.apply_op(bg, Op::FlashColour { colour: ColourInfo::from_color4(Color4::WHITE), duration: 150.0, easing: Easing::None });
                        clicks.borrow_mut().push(id.clone());
                        true
                    }
                    _ => false,
                }),
            );
        }
    } else {
        // ItemContent.load: Empty() for the new-collection entry
        let empty = tree.add(content, Kind::Container);
        tree.set_type_name(empty, "EmptyDrawable");
    }

    // the text box, in a container padded on the right by the delete button's width
    let wrap = tree.add(content, Kind::Container);
    tree.set_relative_size_axes(wrap, Axes::BOTH);
    if created {
        tree.set_padding(wrap, MarginPadding { right: BUTTON_WIDTH, ..MarginPadding::default() });
    }
    let tb_root = named(tree, wrap, "ItemTextBox");
    tree.set_relative_size_axes(tb_root, Axes::X);
    tree.set_height(tb_root, ITEM_HEIGHT);
    tree.set_masking(tb_root, true);
    tree.set_corner_radius(tb_root, 10.0);
    tree.set_corner_exponent(tb_root, 2.5);
    tree.set_input(tb_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let mut text_box = TextBoxView::build(tree, tb_root, item_text_box_cfg(created, &colours));
    // lazer: ItemTextBox.LeftRightPadding = item_height / 2; its placeholder is an OsuSpriteText (shadow on)
    text_box.set_left_right_padding(tree, ITEM_HEIGHT / 2.0);
    text_box.set_border(tree, colours.yellow);
    tree.set_shadow(text_box.placeholder, true);
    if let Some(coll) = coll {
        // ItemTextBox.load: the text container shortened by the count text's height, the count at its bottom
        let tc = text_box.text_container;
        tree.set_height(tc, 0.5 * (ITEM_HEIGHT - COUNT_TEXT_SIZE) / ITEM_HEIGHT);
        tree.set_margin(tc, MarginPadding { bottom: COUNT_TEXT_SIZE, ..MarginPadding::default() });
        let count = text(tree, tc, &items_count_text(coll.md5s.len()), font(Typeface::Torus, COUNT_TEXT_SIZE, FontWeight::SemiBold));
        tree.set_anchor(count, Anchor::BOTTOM_LEFT);
        tree.set_origin(count, Anchor::TOP_LEFT);
        tree.set_margin(count, MarginPadding { top: 2.0, left: 2.0, ..MarginPadding::default() });
        tree.set_colour(count, ColourInfo::from_color4(colours.yellow));
        tree.change_child_depth(count, f32::MIN);
        if let Some(d) = d {
            let requests = d.focus_requests.clone();
            let shared = d.clone();
            input.set_handler(
                tb_root,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        requests.borrow_mut().push(Focus::Item(row));
                        true
                    }
                    EventKind::MouseDown { button: MouseButton::Left, .. }
                    | EventKind::DragStart { button: MouseButton::Left, .. }
                    | EventKind::Drag { button: MouseButton::Left, .. }
                    | EventKind::DoubleClick { button: MouseButton::Left, .. }
                    | EventKind::MouseUp { button: MouseButton::Left, .. } => box_mouse_event(&shared, Focus::Item(row), tree, ev),
                    // framework: `TextBox.OnFocusLost` (the row then commits in `update`, `CommitOnFocusLost`)
                    EventKind::FocusLost { next } => {
                        kill_focus_box(&shared, tree, Focus::Item(row));
                        if !dialog_box_contains(&shared, *next) {
                            requests.borrow_mut().push(Focus::None);
                        }
                        false
                    }
                    _ => false,
                }),
            );
        }
    }
    (row, text_box)
}

/// The mouse editing of the box `focus` names (`TextBox.OnMouseDown` / drag / double-click): the caret follows the pointer
/// (`getCharacterClosestTo` in the view); the focus itself is still taken on the Click, as before.
fn box_mouse_event(d: &Shared, focus: Focus, tree: &mut Tree, ev: &UiEvent) -> bool {
    // framework: `TextBox.OnDrag` focuses the box once the drag selects; a finished drag makes no click to do it
    if matches!(ev.kind, EventKind::DragStart { button: MouseButton::Left, .. }) {
        d.focus_requests.borrow_mut().push(focus);
    }
    let mut pending = d.pending.borrow_mut();
    let to = &mut *pending;
    match focus {
        Focus::Search => dispatch_mouse(&mut d.search.borrow_mut(), tree, ev, to),
        Focus::NewEntry => dispatch_mouse(&mut d.new_box.borrow_mut(), tree, ev, to),
        Focus::Item(row) => match d.items.borrow_mut().iter_mut().find(|i| i.row == row) {
            Some(item) => dispatch_mouse(&mut item.text_box, tree, ev, to),
            None => false,
        },
        Focus::None => false,
    }
}

/// One mouse event to one box (the arms `install_mouse_handler` registers, here inline because these nodes already carry the
/// focus-request click).
fn dispatch_mouse(view: &mut TextBoxView, tree: &mut Tree, ev: &UiEvent, to: &mut dyn Reporter) -> bool {
    match &ev.kind {
        EventKind::MouseDown { button: MouseButton::Left, .. } => {
            let shift = ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT);
            view.mouse_down(tree, ev.mouse_position, shift, ev.time, to)
        }
        EventKind::DragStart { button: MouseButton::Left, down_position } => view.drag_start(down_position.unwrap_or(ev.mouse_position), ev.mouse_position),
        EventKind::Drag { button: MouseButton::Left, .. } => {
            view.drag(tree, ev.mouse_position, to);
            true
        }
        EventKind::DoubleClick { button: MouseButton::Left, .. } => view.double_click(tree, ev.mouse_position, ev.time, to),
        EventKind::MouseUp { button: MouseButton::Left, .. } => {
            view.mouse_up();
            false
        }
        _ => false,
    }
}

fn register_focus_handler(d: &Shared, input: &mut InputManager, root: NodeId, focus: Focus) {
    let requests = d.focus_requests.clone();
    let shared = d.clone();
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Click { button: MouseButton::Left, .. } => {
                requests.borrow_mut().push(focus);
                true
            }
            EventKind::MouseDown { button: MouseButton::Left, .. }
            | EventKind::DragStart { button: MouseButton::Left, .. }
            | EventKind::Drag { button: MouseButton::Left, .. }
            | EventKind::DoubleClick { button: MouseButton::Left, .. }
            | EventKind::MouseUp { button: MouseButton::Left, .. } => box_mouse_event(&shared, focus, tree, ev),
            // framework: `TextBox.OnFocusLost` finalizes a composition at once; the modelled focus follows in
            // `update` (a click on another box of this dialog queues that box, a click elsewhere queues none,
            // after which the search box retakes the focus: `FocusedTextBox.RequestsFocus`)
            EventKind::FocusLost { next } => {
                kill_focus_box(&shared, tree, focus);
                if !dialog_box_contains(&shared, *next) {
                    requests.borrow_mut().push(Focus::None);
                }
                false
            }
            _ => false,
        }),
    );
}

/// Whether `next` is one of this dialog's text boxes (search, new entry, or a collection row's).
fn dialog_box_contains(d: &Shared, next: Option<NodeId>) -> bool {
    let Some(next) = next else { return false };
    next == d.search.borrow().root
        || next == d.new_box.borrow().root
        || d.items.borrow().iter().any(|i| i.text_box.root == next)
}

fn kill_focus_box(d: &Shared, tree: &mut Tree, focus: Focus) {
    match focus {
        Focus::Search => d.search.borrow_mut().kill_focus(tree),
        Focus::NewEntry => d.new_box.borrow_mut().kill_focus(tree),
        Focus::Item(row) => {
            if let Some(item) = d.items.borrow_mut().iter_mut().find(|i| i.row == row) {
                item.text_box.kill_focus(tree);
            }
        }
        Focus::None => {}
    }
}

/// Takes the focus to `focus` (the focus manager's `ChangeFocus`): the box losing it commits if it is a
/// collection row or the new entry (`CommitOnFocusLost` on `ItemTextBox`).
fn focus_box(d: &Shared, tree: &mut Tree, input: &mut InputManager, focus: Focus) {
    let old = d.focused.get();
    if old == focus {
        return;
    }
    let mut rebuilt = false;
    match old {
        Focus::Item(row) => rebuilt = commit_item(d, tree, input, row),
        Focus::NewEntry => commit_new(d, tree, input),
        _ => {}
    }
    if !rebuilt {
        kill_focus_box(d, tree, old);
    }
    d.focused.set(focus);
    match focus {
        Focus::Search => d.search.borrow_mut().take_focus(tree),
        Focus::NewEntry => d.new_box.borrow_mut().take_focus(tree),
        Focus::Item(row) => {
            if let Some(item) = d.items.borrow_mut().iter_mut().find(|i| i.row == row) {
                item.text_box.take_focus(tree);
            }
        }
        Focus::None => {}
    }
}

/// The search box retakes the focus when nothing has it (`FocusedTextBox.RequestsFocus = HoldFocus`).
fn retake_search(d: &Shared, tree: &mut Tree) {
    if d.visible.get() && !d.focus_blocked.get() && d.focused.get() == Focus::None {
        d.focused.set(Focus::Search);
        d.search.borrow_mut().take_focus(tree);
    }
}

/// lazer: ItemContent.onCommit (Enter through `TextBox.Commit` and commit-on-focus-lost): a changed name is
/// written and the row rebuilt at its new sorted place. Returns whether the row was rebuilt.
fn commit_item(d: &Shared, tree: &mut Tree, input: &mut InputManager, row: NodeId) -> bool {
    let Some(idx) = d.items.borrow().iter().position(|i| i.row == row) else { return false };
    let id = d.items.borrow()[idx].id.clone();
    let new_name = {
        let mut items = d.items.borrow_mut();
        let item = &mut items[idx];
        item.text_box.commit(tree, &mut *d.pending.borrow_mut());
        item.text_box.text().to_string()
    };
    let Some(coll) = d.collections.borrow().iter().find(|c| c.id == id).cloned() else { return false };
    if coll.name == new_name {
        return false;
    }
    let mut updated = coll;
    updated.name = new_name;
    {
        let mut colls = d.collections.borrow_mut();
        *colls.iter_mut().find(|c| c.id == id).expect("the collection") = updated.clone();
        *colls = sort_collections(&colls);
    }
    d.changes.borrow_mut().push(CollectionChange::Renamed(updated.clone()));
    let old_row = d.items.borrow()[idx].row;
    tree.remove(old_row);
    let (new_row, mut text_box) = build_row(Some(d), &d.glyphs, &d.playback, tree, input, d.flow, Some(&updated));
    text_box.set_text(tree, &updated.name, &mut Silent);
    let matching = matches(&d.search_term.borrow(), &updated.name);
    if !matching {
        tree.set_alpha(new_row, 0.0);
    }
    d.items.borrow_mut()[idx] = Item { id: updated.id.clone(), row: new_row, text_box, matching: Cell::new(matching) };
    layout_positions(d, tree);
    true
}

/// lazer: NewCollectionEntryItem.LoadComplete (`TextBox.OnCommit`): a non-empty text creates the collection and
/// clears the box.
fn commit_new(d: &Shared, tree: &mut Tree, input: &mut InputManager) {
    let text = {
        let mut tb = d.new_box.borrow_mut();
        tb.commit(tree, &mut *d.pending.borrow_mut());
        tb.text().to_string()
    };
    if text.is_empty() {
        return;
    }
    let coll = CollectionInfo { id: new_collection_id(), name: text, md5s: Vec::new() };
    {
        let mut colls = d.collections.borrow_mut();
        colls.push(coll.clone());
        *colls = sort_collections(&colls);
    }
    d.changes.borrow_mut().push(CollectionChange::Created(coll.clone()));
    let (row, mut text_box) = build_row(Some(d), &d.glyphs, &d.playback, tree, input, d.flow, Some(&coll));
    text_box.set_text(tree, &coll.name, &mut Silent);
    let matching = matches(&d.search_term.borrow(), &coll.name);
    if !matching {
        tree.set_alpha(row, 0.0);
    }
    d.items.borrow_mut().push(Item { id: coll.id.clone(), row, text_box, matching: Cell::new(matching) });
    layout_positions(d, tree);
    // lazers DrawableCollectionList.OnItemsChanged scrolls the created item into view
    let sorted_idx = d.collections.borrow().iter().position(|c| c.id == coll.id).unwrap_or(0) as f64;
    let mut scroll = d.scroll.borrow_mut();
    let displayable = scroll.displayable_content(tree) as f64;
    let y = sorted_idx * (ITEM_HEIGHT as f64 + 5.0);
    if y + ITEM_HEIGHT as f64 > displayable {
        scroll.scroll_to(tree, y + ITEM_HEIGHT as f64 - displayable, true);
    }
    drop(scroll);
    d.new_box.borrow_mut().set_text(tree, "", &mut Silent);
}

fn delete_by_id(d: &Shared, tree: &mut Tree, id: &str) {
    let found = d.items.borrow().iter().position(|i| i.id == id).map(|pos| (pos, d.items.borrow()[pos].row));
    if let Some((pos, row)) = found {
        tree.remove(row);
        d.items.borrow_mut().remove(pos);
    }
    d.collections.borrow_mut().retain(|c| c.id != id);
    d.changes.borrow_mut().push(CollectionChange::Deleted(id.to_string()));
    layout_positions(d, tree);
}

/// lazer: DeleteButton.Action: no beatmaps deletes at once, otherwise the confirmation dialog is pushed.
fn on_delete_click(d: &Shared, tree: &mut Tree, id: &str) {
    let Some(coll) = d.collections.borrow().iter().find(|c| c.id == id).cloned() else { return };
    if coll.md5s.is_empty() {
        delete_by_id(d, tree, id);
    } else {
        d.delete_requests.borrow_mut().push(coll);
    }
}

fn layout_positions(d: &Shared, tree: &mut Tree) {
    let colls = d.collections.borrow();
    for item in d.items.borrow().iter() {
        if let Some(idx) = colls.iter().position(|c| c.id == item.id) {
            tree.set_layout_position(item.row, idx as f32);
        }
    }
}

/// lazer: DrawableCollectionListItem.MatchingFilter (the search box's term through `Flow.SearchContainer`).
fn apply_search(d: &Shared, tree: &mut Tree) {
    let term = d.search_term.borrow().clone();
    let colls = d.collections.borrow();
    for item in d.items.borrow().iter() {
        let name = colls.iter().find(|c| c.id == item.id).map(|c| c.name.as_str()).unwrap_or("");
        let matching = matches(&term, name);
        if matching != item.matching.get() {
            item.matching.set(matching);
            if matching {
                tree.apply_op(item.row, Op::FadeIn { duration: 200.0, easing: Easing::OutQuad });
            } else {
                tree.apply_op(item.row, Op::FadeOut { duration: 200.0, easing: Easing::OutQuad });
            }
        }
    }
}

impl ManageCollectionsDialog {
    /// `new ManageCollectionsDialog` under `parent`, hidden, listing `collections`.
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, collections: &[CollectionInfo]) -> ManageCollectionsDialog {
        let colours = OsuColour::new();
        let root = named(tree, parent, "ManageCollectionsDialog");
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(0.5, 0.8));
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 10.0);
        tree.set_alpha(root, 0.0);
        tree.set_input(root, InputProps { handle_positional_input: true, propagate_input: false, ..InputProps::DEFAULT });

        let bg = fill_box(tree, root);
        tree.set_colour(bg, ColourInfo::from_color4(colours.grey_sea_foam_dark));

        let container = fill_container(tree, root);
        let grid = tree.add(container, Kind::Grid);
        tree.set_type_name(grid, "GridContainer");
        tree.set_relative_size_axes(grid, Axes::BOTH);
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED], &[Dimension::DISTRIBUTED]);

        // the title row
        let title_cell = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_relative_size_axes(title_cell, Axes::X);
        tree.set_auto_size_axes(title_cell, Axes::Y);
        let title = text(tree, title_cell, "Manage Collections", font(Typeface::Torus, 30.0, FontWeight::Regular));
        tree.set_anchor(title, Anchor::CENTRE);
        tree.set_origin(title, Anchor::CENTRE);
        tree.set_padding(title, MarginPadding { top: 10.0, bottom: 10.0, ..MarginPadding::default() });
        let widget_env = crate::player_loader::widgets::Env {
            circulars: env.circulars.clone(),
            glyphs: Default::default(),
            playback: env.hover_playback.clone(),
            out: Default::default(),
            provider: env.provider,
        };
        let close = IconButton::new(tree, input, &widget_env, title_cell, env.glyphs.times.clone());
        tree.set_anchor(close.root, Anchor::CENTRE_RIGHT);
        tree.set_origin(close.root, Anchor::CENTRE_RIGHT);
        tree.set_x(close.root, -10.0);
        tree.set_scale(close.root, v2(0.8, 0.8));
        tree.set_colour(close.root, ColourInfo::from_color4(colours.grey_sea_foam_darker));

        // the list row
        let body_cell = tree.add_grid_cell(grid, 1, 0, Kind::Container);
        tree.set_relative_size_axes(body_cell, Axes::BOTH);
        tree.set_masking(body_cell, true);
        let body_bg = fill_box(tree, body_cell);
        tree.set_colour(body_bg, ColourInfo::from_color4(colours.grey_sea_foam_darker));
        let padded = fill_container(tree, body_cell);
        tree.set_padding(padded, MarginPadding { top: 10.0, right: 10.0, bottom: 10.0, left: 10.0 });

        // DrawableCollectionList: padding vertical 50, then its scroll container
        let list = named(tree, padded, "DrawableCollectionList");
        tree.set_relative_size_axes(list, Axes::BOTH);
        tree.set_padding(list, MarginPadding { top: 50.0, bottom: 50.0, ..MarginPadding::default() });
        let scroll = Scroll::new(tree, input, list, "Scroll", false);
        tree.set_relative_size_axes(scroll.root, Axes::BOTH);
        // Scroll (DrawableCollectionList.Scroll): its content is a FillFlowContainer (LayoutDuration 200 OutQuint)
        let scroll_content = tree.add(scroll.content, Kind::FillFlow);
        tree.set_type_name(scroll_content, "FillFlowContainer");
        tree.set_relative_size_axes(scroll_content, Axes::X);
        tree.set_auto_size_axes(scroll_content, Axes::Y);
        tree.set_layout_duration(scroll_content, 200.0);
        tree.set_auto_size_easing(scroll_content, Easing::OutQuint);
        // Flow (DrawableCollectionList.Flow): spacing 5, right padding 5
        let flow = tree.add(scroll_content, Kind::FillFlow);
        tree.set_type_name(flow, "Flow");
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(0.0, 5.0));
        tree.set_padding(flow, MarginPadding { right: 5.0, ..MarginPadding::default() });

        // the search box (focused, as HoldFocus in the source)
        let search_root = named(tree, padded, "BasicSearchTextBox");
        tree.set_relative_size_axes(search_root, Axes::X);
        tree.set_height(search_root, 40.0);
        tree.set_masking(search_root, true);
        tree.set_corner_radius(search_root, 5.0);
        let mut search = TextBoxView::build(tree, search_root, search_text_box_cfg());
        // lazer: ManageCollectionsDialog.cs `BasicSearchTextBox { HoldFocus = true }`
        search.set_hold_focus(true);
        tree.set_shadow(search.placeholder, true);
        tree.set_padding(search.flow(), MarginPadding { right: 35.0, ..MarginPadding::default() });
        let search_icon = sprite_icon(tree, search_root, env.glyphs.search.clone(), 20.0);
        tree.set_anchor(search_icon, Anchor::CENTRE_RIGHT);
        tree.set_origin(search_icon, Anchor::CENTRE_RIGHT);
        tree.set_margin(search_icon, MarginPadding { right: 10.0, ..MarginPadding::default() });

        // the new-collection entry, pinned at the bottom of the padded container
        let new_holder = tree.add(padded, Kind::Container);
        tree.set_relative_size_axes(new_holder, Axes::X);
        tree.set_auto_size_axes(new_holder, Axes::Y);
        tree.set_anchor(new_holder, Anchor::BOTTOM_LEFT);
        tree.set_origin(new_holder, Anchor::BOTTOM_LEFT);
        let (_new_row, new_text_box) = build_row(None, &env.glyphs, &env.hover_playback, tree, input, new_holder, None);
        let new_tb_root = new_text_box.root;

        let inner = Rc::new(Inner {
            root,
            flow,
            scroll: RefCell::new(scroll),
            search: RefCell::new(search),
            new_box: RefCell::new(new_text_box),
            close,
            items: RefCell::new(Vec::new()),
            collections: RefCell::new(sort_collections(collections)),
            visible: Cell::new(false),
            focus_blocked: Cell::new(false),
            focused: Cell::new(Focus::Search),
            search_term: RefCell::new(String::new()),
            pending: RefCell::new(Pending::default()),
            changes: RefCell::new(Vec::new()),
            delete_requests: RefCell::new(Vec::new()),
            confirmed: Rc::default(),
            focus_requests: Rc::default(),
            delete_clicks: Rc::default(),
            now: Cell::new(0.0),
            glyphs: env.glyphs.clone(),
            playback: env.hover_playback.clone(),
        });
        register_focus_handler(&inner, input, search_root, Focus::Search);
        register_focus_handler(&inner, input, new_tb_root, Focus::NewEntry);
        let dialog = ManageCollectionsDialog { i: inner };
        dialog.set_collections(tree, input, collections);
        dialog
    }

    pub fn node(&self) -> NodeId {
        self.i.root
    }

    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// The collections as the list shows them (by name).
    pub fn collections(&self) -> Vec<CollectionInfo> {
        self.i.collections.borrow().clone()
    }

    /// Replaces the listed collections (the caller gives the merged list again, e.g. on reopen). Rows are remade.
    pub fn set_collections(&self, tree: &mut Tree, input: &mut InputManager, collections: &[CollectionInfo]) {
        for item in self.i.items.borrow().iter() {
            tree.remove(item.row);
        }
        self.i.items.borrow_mut().clear();
        *self.i.collections.borrow_mut() = sort_collections(collections);
        let colls = self.i.collections.borrow().clone();
        for coll in &colls {
            let (row, mut text_box) = build_row(Some(&self.i), &self.i.glyphs, &self.i.playback, tree, input, self.i.flow, Some(coll));
            text_box.set_text(tree, &coll.name, &mut Silent);
            let matching = matches(&self.i.search_term.borrow(), &coll.name);
            if !matching {
                tree.set_alpha(row, 0.0);
            }
            self.i.items.borrow_mut().push(Item { id: coll.id.clone(), row, text_box, matching: Cell::new(matching) });
        }
        layout_positions(&self.i, tree);
    }

    /// `Show()` (PopIn: the big pop-in sample, fade and scale in over 500 ms OutQuint).
    pub fn show(&self, tree: &mut Tree) {
        if self.i.visible.get() {
            return;
        }
        self.i.visible.set(true);
        tree.set_input(self.i.root, InputProps { handle_positional_input: true, propagate_input: true, ..InputProps::DEFAULT });
        SamplePlay::new("UI/overlay-big-pop-in").report(&mut *self.i.pending.borrow_mut());
        tree.apply_op(self.i.root, Op::FadeIn { duration: ENTER_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.i.root, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 0.0, easing: Easing::None });
        let s = tree.delay(self.i.root, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: ENTER_DURATION, easing: Easing::OutQuint });
        retake_search(&self.i, tree);
    }

    /// `Hide()` (PopOut: commits the text boxes through the focus contention, fades and scales out over 200 ms).
    pub fn hide(&self, tree: &mut Tree, input: &mut InputManager) {
        if !self.i.visible.get() {
            return;
        }
        // lazer: ManageCollectionsDialog.PopOut commits the textboxes (TriggerFocusContention)
        match self.i.focused.get() {
            Focus::Item(row) => {
                commit_item(&self.i, tree, input, row);
            }
            Focus::NewEntry => commit_new(&self.i, tree, input),
            _ => {}
        }
        kill_focus_box(&self.i, tree, self.i.focused.get());
        self.i.focused.set(Focus::None);
        self.i.visible.set(false);
        tree.set_input(self.i.root, InputProps { handle_positional_input: true, propagate_input: false, ..InputProps::DEFAULT });
        SamplePlay::new("UI/overlay-big-pop-out").report(&mut *self.i.pending.borrow_mut());
        tree.apply_op(self.i.root, Op::FadeOut { duration: EXIT_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.i.root, Op::ScaleTo { scale: v2(0.9, 0.9), duration: EXIT_DURATION, easing: Easing::Out });
    }

    /// The focus went to an overlay over this dialog (the delete confirmation).
    pub fn lose_focus(&self, tree: &mut Tree, input: &mut InputManager) {
        self.i.focus_blocked.set(true);
        let old = self.i.focused.get();
        let mut rebuilt = false;
        match old {
            Focus::Item(row) => rebuilt = commit_item(&self.i, tree, input, row),
            Focus::NewEntry => commit_new(&self.i, tree, input),
            _ => {}
        }
        if !rebuilt {
            kill_focus_box(&self.i, tree, old);
        }
        self.i.focused.set(Focus::None);
    }

    /// The overlay over this dialog hid: the search box retakes the focus.
    pub fn retake_focus(&self, tree: &mut Tree) {
        self.i.focus_blocked.set(false);
        retake_search(&self.i, tree);
    }

    /// Typed text for the focused box.
    pub fn type_text(&self, tree: &mut Tree, s: &str) {
        match self.i.focused.get() {
            Focus::Search => {
                if self.i.search.borrow_mut().insert(tree, s, &mut *self.i.pending.borrow_mut()) {
                    self.sync_search(tree);
                }
            }
            Focus::NewEntry => {
                self.i.new_box.borrow_mut().insert(tree, s, &mut *self.i.pending.borrow_mut());
            }
            Focus::Item(row) => {
                if let Some(item) = self.i.items.borrow_mut().iter_mut().find(|i| i.row == row) {
                    item.text_box.insert(tree, s, &mut *self.i.pending.borrow_mut());
                }
            }
            Focus::None => {}
        }
    }

    /// One IME event for the focused box (the dialog's text boxes).
    pub fn ime(&self, tree: &mut Tree, event: &ImeEvent) {
        match self.i.focused.get() {
            Focus::Search => {
                let before = self.i.search.borrow().text().to_string();
                self.i.search.borrow_mut().ime(tree, event, &mut *self.i.pending.borrow_mut());
                if self.i.search.borrow().text() != before {
                    self.sync_search(tree);
                }
            }
            Focus::NewEntry => {
                self.i.new_box.borrow_mut().ime(tree, event, &mut *self.i.pending.borrow_mut());
            }
            Focus::Item(row) => {
                if let Some(item) = self.i.items.borrow_mut().iter_mut().find(|i| i.row == row) {
                    item.text_box.ime(tree, event, &mut *self.i.pending.borrow_mut());
                }
            }
            Focus::None => {}
        }
    }

    /// The IME candidate-window rectangle of the focused box, if any.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        match self.i.focused.get() {
            Focus::Search => self.i.search.borrow().ime_rect(tree),
            Focus::NewEntry => self.i.new_box.borrow().ime_rect(tree),
            Focus::Item(row) => self.i.items.borrow().iter().find(|i| i.row == row).and_then(|i| i.text_box.ime_rect(tree)),
            Focus::None => None,
        }
    }

    fn sync_search(&self, tree: &mut Tree) {
        let term = self.i.search.borrow().text().to_string();
        *self.i.search_term.borrow_mut() = term;
        apply_search(&self.i, tree);
    }

    /// A text editing key for the focused box. Returns whether the box took it.
    pub fn edit_key(&self, tree: &mut Tree, key: EditKey, mods: KeyMods) -> bool {
        let focus = self.i.focused.get();
        let (handled, changed) = match focus {
            Focus::Search => self.i.search.borrow_mut().edit_key(tree, key, mods, &mut *self.i.pending.borrow_mut()),
            Focus::NewEntry => self.i.new_box.borrow_mut().edit_key(tree, key, mods, &mut *self.i.pending.borrow_mut()),
            Focus::Item(row) => match self.i.items.borrow_mut().iter_mut().find(|i| i.row == row) {
                Some(item) => item.text_box.edit_key(tree, key, mods, &mut *self.i.pending.borrow_mut()),
                None => (false, false),
            },
            Focus::None => (false, false),
        };
        if changed && focus == Focus::Search {
            self.sync_search(tree);
        }
        handled
    }

    /// Enter in the focused box (`TextBox.Commit`; the search box allows no commit and takes nothing).
    pub fn enter(&self, tree: &mut Tree, input: &mut InputManager) -> bool {
        match self.i.focused.get() {
            Focus::Item(row) => {
                commit_item(&self.i, tree, input, row);
                kill_focus_box(&self.i, tree, Focus::Item(row));
                self.i.focused.set(Focus::None);
                retake_search(&self.i, tree);
                true
            }
            Focus::NewEntry => {
                commit_new(&self.i, tree, input);
                self.i.new_box.borrow_mut().kill_focus(tree);
                self.i.focused.set(Focus::None);
                retake_search(&self.i, tree);
                true
            }
            _ => false,
        }
    }

    /// Escape (`GlobalAction.Back`): the search box clears its text with it (`FocusedTextBox.OnPressed`),
    /// otherwise the dialog hides (its pop-out commits the boxes).
    pub fn escape(&self, tree: &mut Tree, input: &mut InputManager) -> bool {
        if self.i.focused.get() == Focus::Search && !self.i.search.borrow().text().is_empty() {
            self.i.search.borrow_mut().set_text(tree, "", &mut Silent);
            self.i.search.borrow_mut().feedback(Feedback::TextRemove, &mut *self.i.pending.borrow_mut());
            self.sync_search(tree);
            return true;
        }
        self.hide(tree, input);
        true
    }

    /// One frame: the queued clicks land (focus changes and delete buttons), the confirmed deletions land, the
    /// close button is polled, the text boxes beat and the scroll container updates. Call `after_layout` after
    /// the tree's layout.
    pub fn update(&self, tree: &mut Tree, input: &mut InputManager, dt_ms: f64, now: f64) {
        self.i.now.set(now);
        for focus in std::mem::take(&mut *self.i.focus_requests.borrow_mut()) {
            focus_box(&self.i, tree, input, focus);
        }
        for id in std::mem::take(&mut *self.i.delete_clicks.borrow_mut()) {
            on_delete_click(&self.i, tree, &id);
        }
        for id in std::mem::take(&mut *self.i.confirmed.borrow_mut()) {
            delete_by_id(&self.i, tree, &id);
        }
        if self.i.close.clicked.get() {
            self.i.close.clicked.set(false);
            self.hide(tree, input);
        }
        self.i.search.borrow_mut().set_clock(now);
        self.i.search.borrow_mut().update(tree, now);
        self.i.new_box.borrow_mut().set_clock(now);
        self.i.new_box.borrow_mut().update(tree, now);
        for item in self.i.items.borrow_mut().iter_mut() {
            item.text_box.set_clock(now);
            item.text_box.update(tree, now);
        }
        self.i.scroll.borrow_mut().update_after_children(tree, dt_ms / 1000.0);
        retake_search(&self.i, tree);
    }

    /// `UpdateAfterChildren` of the text boxes (their caret and layout), after the tree's layout.
    pub fn after_layout(&self, tree: &mut Tree) {
        self.i.search.borrow_mut().update_after_children(tree);
        self.i.new_box.borrow_mut().update_after_children(tree);
        for item in self.i.items.borrow_mut().iter_mut() {
            item.text_box.update_after_children(tree);
        }
    }

    /// The collections whose delete buttons asked for a confirmation (the host pushes `DeleteCollectionDialog`
    /// for each; its action pushes the id into [`Self::confirmed_handle`]).
    pub fn take_delete_requests(&self) -> Vec<CollectionInfo> {
        std::mem::take(&mut *self.i.delete_requests.borrow_mut())
    }

    /// Where the host reports a confirmed deletion (the confirmation's dangerous action).
    pub fn confirmed_handle(&self) -> Rc<RefCell<Vec<String>>> {
        self.i.confirmed.clone()
    }

    /// What changed since the last call.
    pub fn take_changes(&self) -> Vec<CollectionChange> {
        std::mem::take(&mut *self.i.changes.borrow_mut())
    }

    /// The samples the dialog asked for outside an input handler (text feedback, pop-in/out), until taken.
    pub fn take_pending(&self) -> Pending {
        std::mem::take(&mut *self.i.pending.borrow_mut())
    }
}
