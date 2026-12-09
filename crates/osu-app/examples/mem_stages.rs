//! What the menu's data costs in memory, headless: opens the player's lazer library the way the game does, builds the song menu's
//! model, and prints the working set and private bytes after each step. With `--features memprof` and `OSU_RS_MEMPROF=<file>` it
//! also writes the live heap by call site after each step to `<file>.<step>`.
//!   cargo run --profile fasttest -p osu-app --example mem_stages
#[cfg(feature = "memprof")]
#[global_allocator]
static ALLOC: osu_app::memprof::Prof = osu_app::memprof::Prof;

fn show(step: &str) {
    let m = osu_app::diag::mem_now().expect("process memory");
    let mb = |b: u64| b as f64 / 1048576.0;
    println!("{step}: working set {:.0} MB, private {:.0} MB", mb(m.working_set), mb(m.private));
    #[cfg(feature = "memprof")]
    if let Ok(f) = std::env::var("OSU_RS_MEMPROF") {
        osu_app::memprof::dump(&format!("{f}.{}", step.replace(' ', "_")));
    }
}

fn main() {
    show("start");
    {
        // the floor: a renderer with one empty frame, nothing of ours loaded
        let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(1920, 1080, osu_render::RenderConfig::default())).expect("renderer");
        show("renderer made");
        r.render(&osu_render::Scene::new()).expect("frame");
        r.settle();
        show("one empty frame");
    }
    show("renderer dropped");
    let args = osu_app::args::parse(std::iter::empty::<String>()).expect("args");
    let lib = osu_app::loader::open_library(&args).expect("library");
    show("library open");
    let model = osu_menu::PreparedModel::new(&lib);
    show("menu model");
    drop(model);
    show("model dropped");
    drop(lib);
    show("library dropped");
}
