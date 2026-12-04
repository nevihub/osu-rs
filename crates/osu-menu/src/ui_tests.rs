//! `Painter::fit` against the cut as it was first written (the width of every prefix measured again).

use crate::look;
use crate::text::Fonts;
use crate::ui::{Painter, Weight};
use osu_render::Scene;

const ELLIPSIS: &str = "...";

fn naive_fit(p: &mut Painter, s: &str, ppem: u16, w: Weight, max_w: f32) -> String {
    let s = p.clean(s).into_owned();
    if p.width(&s, ppem, w) <= max_w {
        return s;
    }
    let ell = p.width(ELLIPSIS, ppem, w);
    if ell > max_w {
        return String::new();
    }
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let upto = &s[..i + c.len_utf8()];
        if p.width(upto, ppem, w) + ell > max_w {
            break;
        }
        end = i + c.len_utf8();
    }
    let mut out = s[..end].trim_end().to_string();
    out.push_str(ELLIPSIS);
    out
}

#[test]
fn one_pass_fit_cuts_where_the_prefix_widths_say() {
    let mut scene = Scene::new();
    let mut fonts = Fonts::new();
    let mut pics = look::PicCache::default();
    // With Aller when the local fonts are there, else with the bundled font: both paths run where they can.
    for k in [1.40625f32, 1.0, 0.9375] {
        let mut p = Painter { scene: &mut scene, fonts: &mut fonts, pics: &mut pics, sf: look::fonts(), k, tmp: String::new() };
        let texts = [
            "A very long song title that cannot possibly fit in this narrow space",
            "short",
            "",
            "Ünïcödé tëxt with accents and パリ kana mixed in, plus   spaces   ",
            "tab\there and a long tail that goes on and on and on and on",
            "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii",
        ];
        for t in texts {
            for (ppem, w) in [(22, Weight::Light), (16, Weight::Regular), (16, Weight::Bold)] {
                for max_w in [0.0, 5.0, 20.0, 60.0, 150.0, 333.3, 700.0, 5000.0] {
                    let want = naive_fit(&mut p, t, ppem, w, max_w);
                    let got = p.fit(t, ppem, w, max_w);
                    assert_eq!(got, want, "{t:?} at {ppem} {w:?} in {max_w}");
                }
            }
        }
    }
}
