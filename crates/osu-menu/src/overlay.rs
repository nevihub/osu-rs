//! The practice options overlay (F1), laid out like stable's mods screen: category names on the left, square icons in
//! rows, "Reset All Mods" and "Close" bars at the bottom. Our extra row of steppers (speed and AR/CS/OD/HP) is in the
//! same style under the icons.

use crate::geo::{Geo, Rect};
use crate::options::Override;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stepper {
    Speed,
    Diff(Override),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OvItem {
    Easy,
    HardRock,
    Hidden,
    /// Speed 0.75, or back to 1.
    Half,
    /// Speed 1.5, or back to 1.
    Double,
    Minus(Stepper),
    Plus(Stepper),
    Reset,
    Close,
}

pub(crate) struct OvLayout {
    pub items: Vec<(OvItem, Rect)>,
    /// Cells of the steppers (for their label and value).
    pub cells: Vec<(Stepper, Rect)>,
    pub header_y: [f32; 2],
    pub multiplier_y: f32,
    pub cat_x: f32,
    pub cat_y: [f32; 3],
}

pub(crate) fn layout(g: &Geo) -> OvLayout {
    let s = g.s;
    // stable's mods screen is centred on a 1920 wide design; keep it centred on wider windows.
    let ox = (g.w - 1920.0 * s) / 2.0;
    let r = |x: f32, y: f32, w: f32, h: f32| Rect { x: ox + x * s, y: y * s, w: w * s, h: h * s };
    let icon = 90.0;
    let step = 148.5;
    let col = |i: usize| 495.0 + step * i as f32;
    let mut items = vec![
        (OvItem::Easy, r(col(0), 267.0, icon, icon)),
        (OvItem::Half, r(col(1), 267.0, icon, icon)),
        (OvItem::HardRock, r(col(0), 402.0, icon, icon)),
        (OvItem::Hidden, r(col(1), 402.0, icon, icon)),
        (OvItem::Double, r(col(2), 402.0, icon, icon)),
    ];
    let mut cells = Vec::new();
    let steppers = [Stepper::Speed, Stepper::Diff(Override::Ar), Stepper::Diff(Override::Cs), Stepper::Diff(Override::Od), Stepper::Diff(Override::Hp)];
    for (i, st) in steppers.iter().enumerate() {
        let x = 495.0 + i as f32 * 232.0;
        cells.push((*st, r(x, 537.0, 220.0, 90.0)));
        items.push((OvItem::Minus(*st), r(x + 128.0, 565.0, 40.0, 40.0)));
        items.push((OvItem::Plus(*st), r(x + 174.0, 565.0, 40.0, 40.0)));
    }
    items.push((OvItem::Reset, r(453.0, 722.0, 1017.0, 78.0)));
    items.push((OvItem::Close, r(453.0, 834.0, 1017.0, 78.0)));
    OvLayout { items, cells, header_y: [30.0 * s, 85.0 * s], multiplier_y: 183.0 * s, cat_x: ox + 55.0 * s, cat_y: [310.0 * s, 442.0 * s, 580.0 * s] }
}

pub(crate) fn hit(g: &Geo, x: f32, y: f32) -> Option<OvItem> {
    layout(g).items.iter().find(|(_, r)| r.contains(x, y)).map(|(i, _)| *i)
}
