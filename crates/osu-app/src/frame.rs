//! One frame of the game screen: playfield, cursor and HUD.

use crate::cursor::{auto_cursor, Trail};
use crate::hud::{self, HudData, HudInfo};
use crate::input::InputFrame;
use crate::lazer_field::LazerField;
use crate::lazer_hud::LazerHud;
use crate::legacy::Legacy;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin;
use osu_render::{Layout, Scene};

/// Trail samples of the auto cursor: one every `TRAIL_STEP_MS`, as far back as the trail lives.
const TRAIL_POINTS: usize = 22;
const TRAIL_STEP_MS: f64 = 14.0;
/// How long a hit stays on the hit error bar. lazer: BarHitErrorMeter.JudgementLine (100 ms in, 5 s out).
const ERROR_BAR_MS: f64 = 5100.0;
/// The legacy bar lines fade over 10 s. lazer: LegacyBarHitErrorMeter.JudgementLine.
const LEGACY_ERROR_BAR_MS: f64 = 10_100.0;
/// Fills `scene` (cleared first) with everything visible at map time `t`.
///
/// `lazer` is lazer's HUD when the play has one (its `update` ran for this frame): it is drawn after the playfield and the cursor
/// and the legacy HUD's skin pieces are left out; the practice read-outs go on top either way.
///
/// `field` is lazer's playfield when the play has one (its `update` ran for this frame): it draws the hit objects in place of the
/// legacy painter, which keeps the follow points (under them) and the judgements (over them).
#[allow(clippy::too_many_arguments)]
pub fn compose(scene: &mut Scene, pf: &mut Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, ctx: &DrawCtx, lazer: Option<&mut LazerHud>, field: Option<&mut LazerField>) {
    scene.clear();
    // 100 % background dim: black behind everything. The renderer's clear colour is black for a play (no full-screen
    // quad is drawn for it, see `Renderer::set_clear_color`).
    scene.set_window_space(true);
    // hook (options/overlay): with the background dim below 100 % the map's picture shows, darkened by the dim.
    // lazer: UserDimContainer (the dim, lightened by 0.3 in break time, fades over 800 ms OutQuint).
    let break_time = pf.is_break_time(t);
    let dim = crate::break_dim::dim_level(crate::settings::dim(), crate::settings::lighten_during_breaks(), break_time);
    let bright = pf.break_dim.brightness(t, dim);
    // Presentation=Stable: the picture shows through the lead-in and dims as the first objects appear (measured on stable).
    // Presentation=Lazer: undimmed at the play's start, 800 ms OutQuint to the dim.
    let preempt = pf.map.objects.first().map_or(0.0, |o| o.time_preempt);
    let bright = crate::break_dim::intro_brightness(crate::settings::presentation(), bright, crate::settings::dim(), t, pf.lead_in_ms(), pf.first_hit_ms(), preempt);
    // lazer: ModCinema.ApplyToPlayer `b.IgnoreUserSettings.Value = true`: the picture is not dimmed
    let bright = if pf.cinema { 1.0 } else { bright };
    // lazer: FailAnimationContainer.Start `Background?.FadeColour(OsuColour.Gray(0.3f), 60)`: the picture's colour goes white -> grey 0.3, linearly, in 60 ms
    let bright = bright * info.fail_ms.map_or(1.0, |ms| 1.0 + (0.3 - 1.0) * (ms / 60.0).clamp(0.0, 1.0) as f32);
    if bright > 0.001
        && let Some(bg) = crate::hub::background()
    {
        let k = (info.window[0] / bg.size[0]).max(info.window[1] / bg.size[1]);
        scene.image(bg.id, [info.window[0] / 2.0, info.window[1] / 2.0], [bg.size[0] * k, bg.size[1] * k], 0.0, [bright, bright, bright, 1.0], osu_render::Blend::Alpha);
    }
    scene.set_window_space(false);
    crate::drawlog::space(crate::drawlog::Space::Playfield);
    if pf.cinema {
        // lazer: ModCinema hides the ruleset (it stays alive for the hit sounds), the HUD, the break overlay and the replay overlay
        return;
    }
    // lazer's playfield draws its own follow points, judgements and cursor (osu-lazer src/playfield).
    let field_drawn = match field.filter(|f| f.is_built()) {
        Some(f) => {
            f.draw(scene);
            crate::drawlog::space(crate::drawlog::Space::Playfield);
            true
        }
        None => {
            pf.build_scene(scene, t, ctx);
            // the Flashlight mod over the legacy painter's objects, under the cursor
            let in_break = break_time;
            let cursor = if input.mouse_seen { input.cursor } else { auto_cursor(pf, t) };
            if let Some(mut live) = pf.flashlight.as_mut().map(|fl| fl.take_live()) {
                pf.live_sliders(t, ctx, &mut live);
                let combo = ctx.judge.stats(t).combo;
                if let Some(fl) = pf.flashlight.as_mut() {
                    fl.update(t, cursor, combo, in_break, info.window, &live);
                    fl.put_live(live);
                    fl.draw(scene);
                }
                crate::drawlog::space(crate::drawlog::Space::Playfield);
            }
            false
        }
    };
    if ctx.legacy.is_none() && !field_drawn {
        if input.mouse_seen {
            trail.draw(scene, t, input.cursor);
            skin::cursor(scene, input.cursor);
        } else {
            // shortcut: auto cursor, with a trail sampled from its own past positions.
            let mut prev = auto_cursor(pf, t - TRAIL_POINTS as f64 * TRAIL_STEP_MS);
            for k in 1..=TRAIL_POINTS {
                let age = (TRAIL_POINTS - k) as f64 * TRAIL_STEP_MS;
                let p = auto_cursor(pf, t - age);
                skin::cursor_trail_segment(scene, prev, p, age);
                prev = p;
            }
            skin::cursor(scene, auto_cursor(pf, t));
        }
    }
    if let Some(blinds) = pf.blinds.as_mut() {
        draw_blinds(scene, blinds, t, ctx.judge.stats(t).health, info.window, field_drawn, ctx.assets.blinds_panel);
        crate::drawlog::space(crate::drawlog::Space::Playfield);
    }
    let mut errors = std::mem::take(&mut pf.errors);
    ctx.judge.hit_errors(t, if ctx.legacy.is_some() { LEGACY_ERROR_BAR_MS } else { ERROR_BAR_MS }, &mut errors);
    let data = HudData {
        stats: ctx.judge.stats(t),
        errors: &errors,
        windows: pf.hit_windows(),
        first_hit_ms: pf.first_hit_ms(),
        last_hit_ms: pf.end_ms(),
    };
    let lazer_drawn = lazer.is_some_and(|h| {
        h.draw(scene);
        h.is_built()
    });
    hud::draw(scene, info, &data, ctx.assets, ctx.legacy, lazer_drawn);
    pf.errors = errors;
    if let Some(l) = ctx.legacy {
        let (in_break, kiai) = (break_time, pf.kiai_tracking(t, ctx));
        legacy_cursor(scene, l, pf, t, input, trail, info, (in_break, kiai));
    }
}

/// The Blinds mod's two black boxes and four panels (lazer: `DrawableOsuBlinds`: box left, box right, grey panel left, panel left,
/// grey panel right, panel right), in window space. Without the picture only the black boxes are drawn.
fn draw_blinds(scene: &mut Scene, blinds: &mut osu_lazer::playfield::blinds::Blinds, t: f64, health: f64, window: [f32; 2], lazer_field: bool, panel: Option<skin::Sprite>) {
    let [w, h] = window;
    let at = |x: f32| if lazer_field { osu_lazer::playfield::Playfield::to_window(window, x, 0.0)[0] } else { Layout::for_window(w, h).to_screen([x, 0.0])[0] };
    let l = blinds.layout(t, health, (at(0.0), at(512.0)), w);
    scene.set_window_space(true);
    crate::drawlog::space(crate::drawlog::Space::Window);
    let black = [0.0, 0.0, 0.0, 1.0];
    scene.rect([0.0, 0.0], [l.black_left_width.max(0.0), h], black);
    scene.rect([w - l.black_right_width.max(0.0), 0.0], [l.black_right_width.max(0.0), h], black);
    if let Some(sp) = panel {
        // the sprite is its picture's size in draw units (the resource store halves it); a draw unit is 1/768 of the window height
        let unit = h / 768.0;
        let (pw, ph) = (sp.size[0] / 2.0 * unit, sp.size[1] / 2.0 * unit);
        let src = [0.0, 0.0, sp.size[0], sp.size[1]];
        let grey = [0.5, 0.5, 0.5, 1.0];
        let white = [1.0, 1.0, 1.0, 1.0];
        // the left panels have `Origin = TopRight` (their x is their right edge), the right ones the default top left
        scene.sprite(sp.id, src, [l.bg_left_x - pw / 2.0, ph / 2.0], [pw, ph], 0.0, grey, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.panel_left_x - pw / 2.0, ph / 2.0], [pw, ph], 0.0, white, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.bg_right_x + pw / 2.0, ph / 2.0], [pw, ph], 0.0, grey, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.panel_right_x + pw / 2.0, ph / 2.0], [pw, ph], 0.0, white, osu_render::Blend::Alpha);
    }
    scene.set_window_space(false);
}

/// The legacy cursor and its trail in window space, on top of everything.
/// `spew` is `(in a break, a kiai slider or spinner is tracked)`: when the skin's `star2` particles are thrown.
#[allow(clippy::too_many_arguments)]
fn legacy_cursor(scene: &mut Scene, l: &Legacy, pf: &Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, spew: (bool, bool)) {
    let layout = Layout::for_window(info.window[0], info.window[1]);
    let at = |p: [f32; 2]| layout.to_screen(p);
    // Window pixels per playfield unit: the cursor, its trail and its particles are drawn in the playfield's scale.
    let unit = layout.scale;
    // lazer: the red flash of a press Alternate or Single Tap blocked (`InputBlockingMod`), over the whole cursor container
    let tint = trail.tint(t);
    scene.set_window_space(true);
    crate::drawlog::space(crate::drawlog::Space::Window);
    let pos = if input.mouse_seen {
        l.cursor_trail(scene, unit, tint, trail.points().map(|(pt, p)| (t - pt, at(p))));
        input.cursor
    } else {
        // shortcut: auto cursor, with a trail sampled from its own past positions.
        let pts = (0..TRAIL_POINTS).map(|k| {
            let age = k as f64 * TRAIL_STEP_MS;
            (age, at(auto_cursor(pf, t - age)))
        });
        l.cursor_trail(scene, unit, tint, pts);
        auto_cursor(pf, t)
    };
    // lazer: LegacyCursorParticles: `star2` stars from the cursor in breaks and while a kiai slider or spinner is tracked.
    if l.star.is_some() {
        let mut stars = trail.stars();
        stars.set_unit(unit);
        stars.update(t, at(pos), input.z || input.mouse_left, input.x || input.mouse_right, spew.0, spew.1);
        l.cursor_stars(scene, unit, tint, stars.alive(t));
    }
    let map_scale = pf.map.objects.first().map_or(0.5, |o| o.scale);
    l.cursor(scene, at(pos), [t, pf.lead_in_ms().min(0.0)], info.keys.cursor.scale(t), map_scale, unit, tint);
    crate::drawlog::clear();
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use osu_render::Layout;

    /// The legacy cursor, its trail and particles are drawn at the playfield's scale: 1.6 * min(w/1024, h/768).
    /// lazer: OsuPlayfieldAdjustmentContainer (the cursor is a child of the playfield).
    #[test]
    fn cursor_unit_is_the_playfield_scale() {
        let u = Layout::for_window(1920.0, 1080.0).scale;
        assert!((u - 1.6 * 1080.0 / 768.0).abs() < 1e-4, "{u}");
        let u = Layout::for_window(1024.0, 768.0).scale;
        assert!((u - 1.6).abs() < 1e-4, "{u}");
    }
}
