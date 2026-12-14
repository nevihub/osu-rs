//! `MenuTipDisplay`: a random tip in a rounded panel at the bottom of the main menu, and the flow that holds it.
//!
//! lazer: osu.Game/Screens/Menu/MenuTipDisplay.cs MenuTipDisplay (load, ShowNextTip, getRandomTip)
//! lazer: osu.Game/Localisation/MenuTipStrings.cs MenuTipStrings
//!
//! The key names are those of lazer's default bindings (`GlobalActionContainer`), as `RealmKeyBindingStore.GetReadableKeyCombinationsFor`
//! shows them for a player who never changed them.
//!
//! shortcut: the key names are the defaults, not the player's own bindings (osu-rs has no key binding store), upgrade when it has one.

use crate::colour::from_hex;
use crate::rng;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::Cell;

/// `available_tips`
pub const AVAILABLE_TIPS: i32 = 30;

/// The `MenuTipStrings` for tip number `index` (0..30), with the default key names filled in.
pub fn tip_text(index: i32) -> String {
    let (toolbar, settings, listing) = ("Ctrl-T", "Ctrl-O", "Ctrl-B");
    match index {
        0 => format!("Press {toolbar} anywhere in the game to toggle the toolbar!"),
        1 => format!("Press {settings} anywhere in the game to access settings!"),
        2 => "All settings are dynamic and take effect in real-time. Try changing the skin while watching autoplay!".into(),
        3 => "New features are coming online every update. Make sure to stay up-to-date!".into(),
        4 => "If you find the UI too large or small, try adjusting UI scale in settings!".into(),
        5 => "Try adjusting the \"Screen Scaling\" mode to change your gameplay or UI area, even in fullscreen!".into(),
        6 => format!("What used to be \"osu!direct\" is available to all users just like on the website. You can access it anywhere using {listing}!"),
        7 => "Seeking in replays is available by dragging on the progress bar at the bottom of the screen or by using the left and right arrow keys!".into(),
        8 => "Multithreading support means that even with low \"FPS\" your input and judgements will be accurate!".into(),
        9 => "Try scrolling right in mod select to find a bunch of new fun mods!".into(),
        10 => "Most of the web content (profiles, rankings, etc.) are available natively in-game from the icons on the toolbar!".into(),
        11 => "Get more details, hide or delete a beatmap by right-clicking on its panel at song select!".into(),
        12 => "All delete operations are temporary until exiting. Restore accidentally deleted content from the maintenance settings!".into(),
        13 => "Check out the \"playlists\" system, which lets users create their own custom and permanent leaderboards!".into(),
        14 => "Toggle advanced frame / thread statistics with Ctrl-F11!".into(),
        15 => "Take a look under the hood at performance counters and enable verbose performance logging with Ctrl-F2!".into(),
        16 => "You can pause during a replay by pressing Space!".into(),
        17 => "Most of the hotkeys in the game are configurable and can be changed to anything you want. Check the bindings panel under input settings!".into(),
        18 => "When your gameplay HUD is hidden, you can press and hold Ctrl to view it temporarily!".into(),
        19 => "Your gameplay HUD can be customised by using the skin layout editor. Open it at any time via Ctrl-Shift-S!".into(),
        20 => "Drag and drop any image into the skin editor to load it in quickly!".into(),
        21 => "You can create mod presets to make toggling your favourite mod combinations easier!".into(),
        22 => "Many mods have customisation settings that drastically change how they function. Click the Customise button in mod select to view settings!".into(),
        23 => "Press Ctrl-Shift-R to switch to a random skin! You can also use Ctrl-Shift-E and Ctrl-Shift-T to cycle through skins.".into(),
        24 => "While watching a replay, press Ctrl-H to toggle replay settings!".into(),
        25 => "You can easily copy the mods from scores on a leaderboard by right-clicking on them!".into(),
        26 => "Ctrl-Enter at song select will start a beatmap in autoplay mode!".into(),
        27 => "\"Lazer\" is not an English word. The correct spelling for the bright light is \"laser\".".into(),
        28 => "Try holding your right mouse button near the beatmap carousel to quickly scroll to an absolute position!".into(),
        29 => "Shift-click on a beatmap panel in the beatmap listing overlay to quickly download or view the beatmap in song select!".into(),
        _ => String::new(),
    }
}

/// A handle to the tip panel.
#[derive(Clone)]
pub struct MenuTipDisplay {
    root: NodeId,
    flow: TextFlow,
    /// lazer: `showMenuTips` (`OsuSetting.MenuTips`, default on)
    show: Cell<bool>,
}

impl MenuTipDisplay {
    /// `new MenuTipDisplay { Anchor = TopCentre, Origin = TopCentre }` added to `parent`; its `LoadComplete` binds `OsuSetting.MenuTips` and
    /// runs `ShowNextTip` at once (`BindValueChanged(..., true)`): with the setting off the panel only fades out.
    pub fn new(tree: &mut Tree, parent: NodeId, show_menu_tips: bool) -> MenuTipDisplay {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "MenuTipDisplay");
        tree.set_anchor(root, Anchor::TOP_CENTRE);
        tree.set_origin(root, Anchor::TOP_CENTRE);
        tree.set_auto_size_axes(root, Axes::BOTH);
        // no initial alpha: lazer's starts at 1 and `ShowNextTip`'s `FadeOut()` (on) or `FadeOut(100)` (off) is what moves it;
        // `show_tip` sets alpha 0 at once for the on path

        let panel = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(panel, Axes::BOTH);
        tree.set_size(panel, v2(1.0, 1.0));
        tree.set_masking(panel, true);
        tree.set_corner_exponent(panel, 2.5);
        tree.set_corner_radius(panel, 10.0);
        let bx = tree.add(panel, Kind::Box);
        tree.set_colour(bx, ColourInfo::from_color4(from_hex("#171A1C")));
        tree.set_relative_size_axes(bx, Axes::BOTH);
        tree.set_size(bx, v2(1.0, 1.0));
        tree.set_alpha(bx, 0.75);

        let flow = add_osu_text_flow(tree, root);
        tree.set_type_name(flow.outer, "LinkFlowContainer");
        tree.set_type_name(flow.inner, "LinkFlow");
        tree.set_width(flow.outer, 600.0);
        tree.set_text_flow_auto_size_axes(flow, Axes::Y);
        tree.set_text_anchor(flow, Anchor::TOP_CENTRE);
        tree.set_spacing(flow.inner, v2(0.0, 2.0));
        tree.set_margin(flow.outer, MarginPadding::all(10.0));
        let d = MenuTipDisplay { root, flow, show: Cell::new(show_menu_tips) };
        // lazer: `ShowNextTip` runs in `LoadComplete`, after the panel and the flow are loaded: the tip's text is added to a loaded flow, so its
        // pieces are alive only when the flow next updates, which a tip that is not shown (alpha 0) never does (the oracle's flow stays height 0)
        tree.load_now(root);
        d.show_next_tip(tree);
        d
    }

    pub fn node(&self) -> NodeId {
        self.root
    }

    /// lazer: `showMenuTips.BindValueChanged(_ => ShowNextTip())`: the setting changed, so show the next tip (or fade out when off).
    pub fn set_show_menu_tips(&self, tree: &mut Tree, on: bool) {
        if self.show.get() != on {
            self.show.set(on);
            self.show_next_tip(tree);
        }
    }

    /// lazer: MenuTipDisplay.ShowNextTip: with `MenuTips` off, `FadeOut(100, OutQuint)` and nothing else; on, a random tip fades in after
    /// 600 ms and out after a time that follows its length.
    pub fn show_next_tip(&self, tree: &mut Tree) {
        if !self.show.get() {
            tree.apply_op(self.root, Op::FadeOut { duration: 100.0, easing: Easing::OutQuint });
            return;
        }
        let tip = tip_text(rng::next_int(AVAILABLE_TIPS));
        self.show_tip(tree, &tip);
    }

    /// `ShowNextTip` with the tip text given.
    pub fn show_tip(&self, tree: &mut Tree, tip: &str) {
        let flow = self.flow;
        let pink = ColourInfo::from_color4(from_hex("ff99c7"));
        let regular = OsuFont::get_font(Typeface::Torus, 16.0, FontWeight::Regular, false, false);
        tree.text_flow_clear(flow);
        // `AddIcon(Lightbulb, icon => { Colour = Pink0; Size = (16, 16) })`
        let icon = osu_text_flow_add_text(tree, flow, "\u{f0eb}", &regular, None);
        for n in icon {
            tree.set_colour(n, pink);
            tree.set_size(n, v2(16.0, 16.0));
        }
        osu_text_flow_add_text(tree, flow, " ", &regular, None);
        // `AddText(MenuTipTitle.ToSentence(), formatSemiBold)`
        let semi = OsuFont::get_font(Typeface::TorusAlternate, 16.0, FontWeight::SemiBold, false, false);
        for n in osu_text_flow_add_text(tree, flow, "A tip for you:", &semi, None) {
            tree.set_colour(n, pink);
        }
        // `AddParagraph(tip, formatRegular)`
        tree.text_flow_new_line(flow, true);
        osu_text_flow_add_text(tree, flow, tip, &regular, None);

        let len = tip.chars().count() as f64;
        let r = self.root;
        tree.apply_op(r, Op::FadeOut { duration: 0.0, easing: Easing::None });
        tree.apply_op(r, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 0.0, easing: Easing::None });
        // zero-length transforms take effect at once (`Transformable.AddTransform`), before the first layout
        tree.set_alpha(r, 0.0);
        tree.set_scale(r, v2(0.9, 0.9));
        let s = tree.delay(r, 600.0);
        let s = tree.seq_append_op(s, Op::FadeInFromZero { duration: 800.0, easing: Easing::OutQuint });
        let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 800.0, easing: Easing::OutElasticHalf });
        let s = tree.seq_delay(s, 1000.0 + 80.0 * len);
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeOutFromOne { duration: 2000.0, easing: Easing::OutQuint });
    }
}
