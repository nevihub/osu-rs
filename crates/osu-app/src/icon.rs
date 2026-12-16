//! The app's own icon. The picture is drawn by `examples/make_icon.rs`, which writes `assets/icon.ico` (the exe's icon,
//! embedded by `build.rs`) and `assets/icon64.png` (the window icon, kept here).

/// The window icon, or `None` when the picture does not decode or winit refuses it.
pub fn window_icon() -> Option<winit::window::Icon> {
    let img = image::load_from_memory(include_bytes!("../assets/icon64.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// The project logo, available before the first resource download.
pub(crate) fn startup_logo() -> osu_render::LazyImage {
    static LOGO: std::sync::OnceLock<osu_render::LazyImage> = std::sync::OnceLock::new();
    *LOGO.get_or_init(|| {
        let image = image::load_from_memory(include_bytes!("../../../docs/brand/logo.png")).expect("bundled osu-rs logo").into_rgba8();
        let (w, h) = image.dimensions();
        osu_render::register_image(image.into_raw(), w, h).expect("register osu-rs logo")
    })
}
