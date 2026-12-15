//! The mods screen (F1 or the Mods button), laid out like stable's: the description at the top, the score multiplier,
//! three rows of mod icons (the ones this client cannot do are shown dimmed in their places) and the "Reset All Mods" and
//! "Close" bars. Our own practice settings (speed and AR/CS/OD/HP) sit in one extra row of sliders between the icons and
//! the bars.
//!
//! Positions are stable's, measured from `04-mods.png` and `05-mods-auto.png` at 1920 x 1080 and centred on wider
//! windows.

use crate::geo::{Geo, Rect};
use crate::options::Override;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stepper {
    Speed,
    Diff(Override),
}

/// Stable's mods in their places. `works` tells whether this client can play with the mod.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModKind {
    Easy,
    NoFail,
    Half,
    HardRock,
    SuddenDeath,
    Double,
    Hidden,
    Flashlight,
    Relax,
    Autopilot,
    SpunOut,
    Auto,
    ScoreV2,
}

impl ModKind {
    /// Rows as stable has them: reduction, increase, special.
    pub const ROWS: [&'static [ModKind]; 3] = [
        &[ModKind::Easy, ModKind::NoFail, ModKind::Half],
        &[ModKind::HardRock, ModKind::SuddenDeath, ModKind::Double, ModKind::Hidden, ModKind::Flashlight],
        &[ModKind::Relax, ModKind::Autopilot, ModKind::SpunOut, ModKind::Auto, ModKind::ScoreV2],
    ];

    pub fn works(self) -> bool {
        // shortcut: Score V2 is not ported in either look (lazer: ModScoreV2), so it stays greyed; port it with the score maths.
        !matches!(self, ModKind::ScoreV2)
    }

    pub fn picture(self) -> &'static str {
        match self {
            ModKind::Easy => "selection-mod-easy",
            ModKind::NoFail => "selection-mod-nofail",
            ModKind::Half => "selection-mod-halftime",
            ModKind::HardRock => "selection-mod-hardrock",
            ModKind::SuddenDeath => "selection-mod-suddendeath",
            ModKind::Double => "selection-mod-doubletime",
            ModKind::Hidden => "selection-mod-hidden",
            ModKind::Flashlight => "selection-mod-flashlight",
            ModKind::Relax => "selection-mod-relax",
            ModKind::Autopilot => "selection-mod-relax2",
            ModKind::SpunOut => "selection-mod-spunout",
            ModKind::Auto => "selection-mod-autoplay",
            ModKind::ScoreV2 => "selection-mod-scorev2",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ModKind::Easy => "Easy",
            ModKind::NoFail => "No Fail",
            ModKind::Half => "Half Time",
            ModKind::HardRock => "Hard Rock",
            ModKind::SuddenDeath => "Sudden Death",
            ModKind::Double => "Double Time",
            ModKind::Hidden => "Hidden",
            ModKind::Flashlight => "Flashlight",
            ModKind::Relax => "Relax",
            ModKind::Autopilot => "Autopilot",
            ModKind::SpunOut => "Spun Out",
            ModKind::Auto => "Auto",
            ModKind::ScoreV2 => "Score V2",
        }
    }

    /// The tooltip: stable's words for the mods that work here, a plain note for the others.
    pub fn tip(self) -> String {
        match self {
            ModKind::Easy => "Reduces overall difficulty - larger circles, more forgiving HP drain, less accuracy required.".into(),
            ModKind::Half => "Less zoom... (0.75x speed, pitch kept)".into(),
            ModKind::HardRock => "Everything just got a bit harder...".into(),
            ModKind::Double => "Zoooooooooom... (1.5x speed, pitch kept)".into(),
            ModKind::Hidden => "Play with no approach circles and fading notes for a slight score advantage.".into(),
            ModKind::Auto => "Watch a perfect automated play through the song.".into(),
            other => format!("{}: this practice client does not play with it.", other.name()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OvItem {
    Mod(ModKind),
    /// A slider of the practice row: a click sets the value where it lands.
    Slider(Stepper),
    Reset,
    Close,
}

pub(crate) struct OvLayout {
    pub items: Vec<(OvItem, Rect)>,
    /// The slider cells: label and value above, the bar below.
    pub cells: Vec<(Stepper, Rect)>,
    pub desc_x: f32,
    pub desc_baseline: [f32; 2],
    pub multiplier_baseline: f32,
    pub cat_x: f32,
    pub cat_baseline: [f32; 3],
    pub practice_label: (f32, f32),
    pub bar_baseline: [f32; 2],
}

pub(crate) fn layout(g: &Geo) -> OvLayout {
    let s = g.s;
    let ox = (g.w - 1920.0 * s) / 2.0;
    let r = |x: f32, y: f32, w: f32, h: f32| Rect { x: ox + x * s, y: y * s, w: w * s, h: h * s };
    let mut items = Vec::new();
    for (row, mods) in ModKind::ROWS.iter().enumerate() {
        for (i, m) in mods.iter().enumerate() {
            items.push((OvItem::Mod(*m), r(495.0 + 148.5 * i as f32, 267.0 + 135.0 * row as f32, 90.0, 87.0)));
        }
    }
    let mut cells = Vec::new();
    let sliders = [Stepper::Speed, Stepper::Diff(Override::Ar), Stepper::Diff(Override::Cs), Stepper::Diff(Override::Od), Stepper::Diff(Override::Hp)];
    for (i, st) in sliders.iter().enumerate() {
        let x = 495.0 + 195.0 * i as f32;
        cells.push((*st, r(x, 640.0, 175.0, 72.0)));
        items.push((OvItem::Slider(*st), r(x, 686.0, 175.0, 26.0)));
    }
    items.push((OvItem::Reset, r(453.0, 722.0, 1017.0, 78.0)));
    items.push((OvItem::Close, r(453.0, 834.0, 1017.0, 78.0)));
    OvLayout {
        items,
        cells,
        desc_x: ox + 12.0 * s,
        desc_baseline: [47.0 * s, 101.0 * s],
        multiplier_baseline: 203.0 * s,
        cat_x: ox + 55.0 * s,
        cat_baseline: [326.0 * s, 459.0 * s, 596.0 * s],
        practice_label: (ox + 55.0 * s, 693.0 * s),
        bar_baseline: [777.0 * s, 889.0 * s],
    }
}

/// The item under a window point and how far along it the point is (0..1, for sliders).
pub(crate) fn hit(g: &Geo, x: f32, y: f32) -> Option<(OvItem, f32)> {
    layout(g).items.iter().find(|(_, r)| r.contains(x, y)).map(|(i, r)| (*i, ((x - r.x) / r.w).clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_and_everything_fits() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (960, 540), (1920, 1200), (1280, 800), (2560, 1600), (1024, 768), (2560, 1080)] {
            let g = Geo::new(w, h).for_overlay();
            let l = layout(&g);
            for (i, (_, a)) in l.items.iter().enumerate() {
                assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= g.w + 0.5 && a.y + a.h <= g.h + 0.5, "{w}x{h}: item {i} {a:?} is outside");
                for (j, (_, b)) in l.items.iter().enumerate().skip(i + 1) {
                    let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                    assert!(apart, "{w}x{h}: items {i} and {j} overlap");
                }
            }
        }
    }

    #[test]
    fn stable_has_thirteen_mod_places() {
        assert_eq!(ModKind::ROWS.iter().map(|r| r.len()).sum::<usize>(), 13);
    }
}
