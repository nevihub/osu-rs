//! Prints what the selected lazer skin gives every osu!standard gameplay element.
//!
//! ```text
//! cargo run -p osu-skin --example skin_report -- [--skins <skins.json>] [--skin <id>] [--fallback <folder>] [--brief]
//! ```
//!
//! Reads `reference/library/skins.json` (see `SkinIndex::default_path`). Without `--skin` it uses the selected skin.
//! `--fallback` is a plain folder of a skin used as the second layer. Without it a missing element is marked
//! "classic" when lazer's built-in classic skin has it (names only, see `elements::CLASSIC_DEFAULT_IMAGES`).

use osu_skin::elements::{CircleKind, Judgement, JudgementKind};
use osu_skin::{
    elements, AnimationSpec, Font, HitSample, Located, Skin, SkinIndex, SkinOptions, SkinStack, Tex,
};
use std::path::PathBuf;
use std::time::Instant;

fn layer_name(l: usize) -> &'static str {
    if l == 0 {
        "skin"
    } else {
        "fallback"
    }
}

fn tex(t: &Tex) -> String {
    format!(
        "{} {}x{} @{}x{}",
        t.file,
        t.width,
        t.height,
        t.scale,
        if t.is_placeholder() { " PLACEHOLDER(1x1, hides element)" } else { "" }
    )
}

fn missing(name: &str, has_fallback: bool) -> String {
    if has_fallback {
        "missing in both layers".to_string()
    } else if elements::classic_has_image(name) {
        "missing -> classic".to_string()
    } else {
        "missing -> not in classic (lazer draws its own)".to_string()
    }
}

struct Report {
    rows: Vec<(String, String)>,
    has_fallback: bool,
    decoded: usize,
}

impl Report {
    fn add(&mut self, label: &str, text: String) {
        self.rows.push((label.to_string(), text));
    }

    fn located(&mut self, label: &str, name: &str, got: Option<Located<Tex>>) {
        let text = match got {
            Some(l) => {
                self.decoded += 1;
                format!("{}: {}", layer_name(l.layer), tex(&l.value))
            }
            None => missing(name, self.has_fallback),
        };
        self.add(label, text);
    }

    fn animation(&mut self, label: &str, name: &str, a: Option<osu_skin::Animation>) {
        let text = match a {
            Some(a) => {
                self.decoded += a.frames.len();
                let ms = a.frame_length_ms.map_or("single image".to_string(), |m| format!("{m:.2} ms/frame"));
                format!("{}: {} frame(s), {}, first {}", layer_name(a.layer), a.frames.len(), ms, tex(&a.frames[0]))
            }
            None => missing(name, self.has_fallback),
        };
        self.add(label, text);
    }
}

fn collect(stack: &SkinStack, has_fallback: bool) -> Result<Report, osu_skin::SkinError> {
    let mut r = Report { rows: Vec::new(), has_fallback, decoded: 0 };

    // circles
    for (kind, label) in [(CircleKind::HitCircle, "hit circle"), (CircleKind::SliderHead, "slider head"), (CircleKind::SliderTail, "slider tail")] {
        match stack.circle(kind)? {
            Some(p) => {
                r.decoded += usize::from(p.circle.is_some()) + usize::from(p.overlay.is_some());
                let c = p.circle.as_ref().map_or("none".into(), |l| format!("{} {}", layer_name(l.layer), tex(&l.value)));
                let o = p.overlay.as_ref().map_or("none".into(), |l| format!("{} {}", layer_name(l.layer), tex(&l.value)));
                r.add(label, format!("gate={} {}: {c}; overlay: {o}; above number: {}; number: {}", layer_name(p.gate_layer), p.circle_name, p.overlay_above_number, p.has_number));
            }
            None => r.add(label, "no hitcircle in any layer -> lazer draws its own circle".into()),
        }
    }
    match stack.hit_circle_number()? {
        Some(n) => r.add(
            "hit circle number",
            format!("font from {}: prefix '{}' overlap {} scale {} max glyph {:?}", layer_name(n.provider_layer), n.spec.prefix, n.spec.overlap, n.scale, n.max_glyph_size),
        ),
        None => r.add("hit circle number", "no `<prefix>-0` in any layer -> lazer draws its own digits".into()),
    }
    let got = stack.approach_circle()?;
    r.located("approach circle", "approachcircle", got);
    let ra = stack.reverse_arrow()?;
    match ra.and_then(|a| a.texture.map(|t| (t, a.tint_black_on_light_combo, a.rotates))) {
        Some((t, black, rot)) => {
            r.decoded += 1;
            r.add("reverse arrow", format!("{}: {} black-on-light {black} rotates {rot}", layer_name(t.layer), tex(&t.value)));
        }
        None => r.add("reverse arrow", missing("reversearrow", has_fallback)),
    }

    // sliders
    let a = stack.follow_point()?;
    r.animation("follow point", "followpoint", a);
    let a = stack.slider_score_point()?;
    r.animation("slider score point", "sliderscorepoint", a);
    let a = stack.slider_follow_circle()?;
    r.animation("slider follow circle", "sliderfollowcircle", a);
    match stack.slider_ball()? {
        Some(b) => {
            r.decoded += b.frames.len() + usize::from(b.nd.is_some()) + usize::from(b.spec.is_some());
            r.add(
                "slider ball",
                format!(
                    "{}: {} frame(s) first {}; nd {}; spec {}; colour {:?}; tint {}",
                    layer_name(b.layer),
                    b.frames.len(),
                    b.frames.first().map_or("-".into(), tex),
                    b.nd.is_some(),
                    b.spec.is_some(),
                    b.colour,
                    b.allow_tint
                ),
            );
        }
        None => r.add("slider ball", missing("sliderb0", has_fallback)),
    }
    r.add("slider ball frame delay @velocity 1", format!("{:.2} ms", SkinStack::slider_ball_frame_delay_ms(1.0)));
    for (label, name) in [("slider start circle", "sliderstartcircle"), ("slider end circle", "sliderendcircle")] {
        let got = stack.texture(name)?;
        r.located(label, name, got);
    }

    // cursor
    match stack.cursor()? {
        Some(c) => {
            r.decoded += 1 + usize::from(c.middle.is_some());
            r.add(
                "cursor",
                format!("{}: {}; middle {}; centre {} rotate {} expand {}", layer_name(c.layer), tex(&c.cursor), c.middle.as_ref().map_or("none".into(), tex), c.centre, c.rotate, c.expand),
            );
        }
        None => r.add("cursor", missing("cursor", has_fallback)),
    }
    match stack.cursor_trail()? {
        Some(t) => {
            r.decoded += 1;
            r.add("cursor trail", format!("{}: {}; disjoint {} rotate {} centre {}", layer_name(t.layer), tex(&t.texture), t.disjoint, t.rotate, t.centre));
        }
        None => r.add("cursor trail", missing("cursortrail", has_fallback)),
    }
    for (label, name) in [("cursor smoke", "cursor-smoke"), ("star2 (break)", "star2"), ("lighting", "lighting")] {
        let got = stack.texture(name)?;
        r.located(label, name, got);
    }
    r.add("magic scale factor (cursor, cursormiddle, cursortrail, star2)", osu_skin::STABLE_MAGIC_SCALE_FACTOR.to_string());

    // hit results
    for (kind, label, name) in [
        (JudgementKind::Miss, "judgement miss", "hit0"),
        (JudgementKind::Meh, "judgement 50", "hit50"),
        (JudgementKind::Ok, "judgement 100", "hit100"),
        (JudgementKind::Great, "judgement 300", "hit300"),
        (JudgementKind::LargeTickMiss, "large tick miss", "slidertickmiss"),
        (JudgementKind::SliderEndMiss, "slider end miss", "sliderendmiss"),
        (JudgementKind::LargeTickHit, "large tick hit", "sliderpoint30"),
        (JudgementKind::SliderTailHit, "slider tail hit", "sliderpoint10"),
    ] {
        match stack.judgement(kind)? {
            Some(l) => match l.value {
                Judgement::Animation { animation, particle } => {
                    r.decoded += animation.frames.len() + usize::from(particle.is_some());
                    r.add(
                        label,
                        format!(
                            "{}: {} frame(s) first {}; particle {}",
                            layer_name(l.layer),
                            animation.frames.len(),
                            tex(&animation.frames[0]),
                            particle.as_ref().map_or("none (old piece)".into(), tex)
                        ),
                    );
                }
                Judgement::SliderPoint(t) => {
                    r.decoded += 1;
                    r.add(label, format!("{}: sliderpoint {}", layer_name(l.layer), tex(&t)));
                }
                Judgement::Nothing => r.add(label, format!("{}: deliberately nothing", layer_name(l.layer))),
            },
            None => r.add(label, missing(name, has_fallback)),
        }
    }

    // spinner
    match stack.spinner()? {
        Some(s) => {
            let found = s.parts.iter().filter(|(_, t)| t.is_some()).count();
            r.decoded += found;
            r.add(
                "spinner",
                format!(
                    "gate {} {:?}; approach circle {}; blink {}; fm {}; bg {:?}; parts {}/{}",
                    layer_name(s.gate_layer),
                    s.style,
                    s.approach_circle,
                    s.blink,
                    s.frequency_modulate,
                    s.background_colour,
                    found,
                    s.parts.len()
                ),
            );
            for (name, t) in &s.parts {
                let text = t.as_ref().map_or_else(|| missing(name, has_fallback), |l| format!("{}: {}", layer_name(l.layer), tex(&l.value)));
                r.add(&format!("  {name}"), text);
            }
        }
        None => r.add("spinner", "no spinner-top in any layer".into()),
    }

    // HUD
    match stack.health_bar()? {
        Some(h) => {
            r.decoded += 2 + usize::from(h.marker.is_some());
            r.add(
                "health bar",
                format!(
                    "{}: {} style; bg {}; fill {} frame(s); marker {}; ki {} {} {}",
                    layer_name(h.layer),
                    if h.new_style { "new" } else { "old" },
                    tex(&h.bg),
                    h.fill.as_ref().map_or(0, |a| a.frames.len()),
                    h.marker.is_some(),
                    h.ki.is_some(),
                    h.ki_danger.is_some(),
                    h.ki_danger2.is_some()
                ),
            );
        }
        None => r.add("health bar", missing("scorebar-bg", has_fallback)),
    }
    for font in [Font::HitCircle, Font::Score, Font::Combo, Font::ScoreEntry] {
        let spec = stack.font(font);
        let mut have = String::new();
        let mut layers = [false; 2];
        for c in "0123456789,.%x".chars() {
            if let Some(l) = stack.glyph(&spec.prefix, c, None)? {
                r.decoded += 1;
                have.push(c);
                layers[l.layer.min(1)] = true;
            }
        }
        r.add(
            &format!("font {font:?}"),
            format!("prefix '{}' overlap {} glyphs [{have}] skin {} fallback {} gate {}", spec.prefix, spec.overlap, layers[0], layers[1], stack.has_font(font)?),
        );
    }

    // sounds
    let anim_check = stack.animation_chain(&AnimationSpec::new("followpoint", true, true))?;
    r.add("animation_chain(followpoint)", anim_check.map_or("none".into(), |a| format!("{} frames from {}", a.frames.len(), layer_name(a.layer))));
    for bank in ["normal", "soft", "drum"] {
        let mut line = String::new();
        for name in ["hitnormal", "hitwhistle", "hitfinish", "hitclap", "sliderslide", "slidertick", "sliderwhistle"] {
            let s = stack.hit_sample(&HitSample::new(bank, name))?;
            let mark = match s {
                Some(l) if l.value.silent => format!("{name}=SILENT({})", layer_name(l.layer)),
                Some(l) => format!("{name}={}({}b,{})", l.value.file.as_deref().unwrap_or("?"), l.value.bytes.len(), layer_name(l.layer)),
                None => format!("{name}=none"),
            };
            line.push_str(&mark);
            line.push(' ');
        }
        r.add(&format!("samples {bank}"), line);
    }
    for name in ["spinnerspin", "spinnerbonus"] {
        let s = stack.sample(&[name])?;
        r.add(name, s.map_or("none".into(), |l| format!("{}: {} {}b silent {}", layer_name(l.layer), l.value.file.as_deref().unwrap_or("?"), l.value.bytes.len(), l.value.silent)));
    }
    Ok(r)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut skins_json = SkinIndex::default_path();
    let mut skin_id: Option<String> = None;
    let mut fallback: Option<PathBuf> = None;
    let mut brief = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--skins" => skins_json = PathBuf::from(args.next().ok_or("--skins needs a path")?),
            "--skin" => skin_id = Some(args.next().ok_or("--skin needs an id")?),
            "--fallback" => fallback = Some(PathBuf::from(args.next().ok_or("--fallback needs a folder")?)),
            "--brief" => brief = true,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    if !skins_json.exists() {
        println!("no skins.json at {} (nothing to report)", skins_json.display());
        return Ok(());
    }

    let t0 = Instant::now();
    let index = SkinIndex::load(&skins_json)?;
    let t_index = t0.elapsed();
    let t1 = Instant::now();
    let user = match &skin_id {
        Some(id) => index.open(id)?,
        None => index.open_selected()?,
    };
    let t_open = t1.elapsed();
    let fb = match &fallback {
        Some(dir) => Some(Skin::from_folder(dir, SkinOptions { is_classic_default: true, ..SkinOptions::default() })?),
        None => None,
    };
    let has_fallback = fb.is_some();

    println!("index: lazer {} / {} skins / selected id found: {}", index.lazer_version, index.skins.len(), index.selected_skin_found);
    let cfg = user.config();
    println!(
        "skin '{}' name={:?} author={:?} version={} latest={} files={}",
        user.name(),
        cfg.name,
        cfg.author,
        cfg.version(),
        cfg.is_latest_version,
        user.files().len()
    );
    println!(
        "ini: combo colours {:?} animation framerate {:?} layered hit sounds {:?} slider ball tint {:?} cursor centre/expand/rotate {:?}/{:?}/{:?}",
        cfg.combo_colours().map(<[osu_skin::Colour]>::len),
        cfg.animation_framerate(),
        cfg.layered_hit_sounds(),
        cfg.allow_slider_ball_tint(),
        cfg.cursor_centre(),
        cfg.cursor_expand(),
        cfg.cursor_rotate()
    );
    println!("ini: slider border {:?} track override {:?} spinner bg {:?}", cfg.slider_border(), cfg.slider_track_override(), cfg.spinner_background());

    let stack = SkinStack::new(user, fb);
    let t2 = Instant::now();
    let report = collect(&stack, has_fallback)?;
    let t_decode = t2.elapsed();

    for (label, text) in &report.rows {
        if brief && text.starts_with("missing") {
            continue;
        }
        println!("{label:<26} {text}");
    }
    for (i, layer) in stack.layers().iter().enumerate() {
        for p in layer.problems() {
            println!("problem [{}]: {p}", layer_name(i));
        }
    }
    println!(
        "timing: index {:.1} ms, open selected skin {:.1} ms, decode all gameplay images ({} images) {:.1} ms, total {:.1} ms",
        t_index.as_secs_f64() * 1e3,
        t_open.as_secs_f64() * 1e3,
        report.decoded,
        t_decode.as_secs_f64() * 1e3,
        (t_index + t_open + t_decode).as_secs_f64() * 1e3
    );
    Ok(())
}
