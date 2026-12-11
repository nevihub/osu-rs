use super::*;

#[test]
fn loader_atlas_prewarms_in_slices_and_skips_unused_fallback_pictures() {
    let dir = crate::skin::asset_dir().expect("lazer assets");
    let hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&dir).unwrap());
    let field = crate::lazer_field::LazerField::from_parts(crate::lazer_field::Parts::read(&dir).unwrap());
    let renderer = || pollster::block_on(osu_render::Renderer::new_offscreen(320, 180, osu_render::RenderConfig::default())).unwrap();
    let mut before = renderer();
    let image = hud.prewarm_images()[0];
    before.prewarm_ui_images(&[image]);
    let started = Instant::now();
    let old = Assets::load(&mut before);
    before.prewarm_ui_images(hud.prewarm_images());
    before.prewarm_ui_images(field.prewarm_images());
    let baseline = started.elapsed();
    drop(before);

    let total = hud.prewarm_images().len() + field.prewarm_images().len();
    let mut kit = Kit {
        text_upload: crate::skin::BitmapFont::read(&dir, "Fonts.Torus.Torus-Bold", crate::skin::BitmapFont::CHARSET),
        lazer_hud: Some(hud),
        lazer_field: Some(field),
        ..Kit::default()
    };
    assert!(kit.text_upload.is_some());
    let mut host = renderer();
    // Song select has already used the UI pipelines by the time the loader appears.
    host.prewarm_ui_images(&[image]);
    let mut frames = 0;
    let mut worst = Duration::ZERO;
    while kit.hud_uploaded + kit.field_uploaded < total || kit.text_upload.is_some() {
        let previous = kit.hud_uploaded + kit.field_uploaded;
        let started = Instant::now();
        kit.prewarm_loader_atlas(&mut host);
        worst = worst.max(started.elapsed());
        frames += 1;
        assert!(frames < 100);
        assert!(kit.hud_uploaded + kit.field_uploaded - previous <= 12);
    }

    let started = Instant::now();
    let mut actual = kit.assets.take().unwrap();
    actual.ensure(&mut host, false, false, false);
    let attach = started.elapsed();
    assert!(frames > 1);
    let width = |assets: &Assets| assets.torus_bold.as_ref().unwrap().width("LOOP 1.0s", 16.0, 0.0);
    assert_eq!(width(&actual), width(&old));
    assert!(actual.approach.is_none() && actual.repeat_edge.is_none() && actual.counter.is_none() && actual.blinds_panel.is_none());
    let available = |assets: &Assets| [assets.approach.is_some(), assets.repeat_edge.is_some(), assets.counter.is_some(), assets.blinds_panel.is_some()];
    assert!(available(&old).into_iter().any(|v| v));
    actual.ensure(&mut host, true, true, true);
    assert_eq!(available(&actual), available(&old));
    println!("attach pictures and uploads: old {:.3} ms, new remaining {:.3} ms, {frames} loader slices, largest slice {:.3} ms", baseline.as_secs_f64() * 1e3, attach.as_secs_f64() * 1e3, worst.as_secs_f64() * 1e3);
}
