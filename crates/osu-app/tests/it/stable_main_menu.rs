//! The stable look's main menu drawn offscreen at 1920x1080: the cookie (pink centre, white ring) where the
//! owner's stable capture `00-main-menu-buttons.png` has it — centre (690, 540) with the bars open, (960, 540)
//! with them shut — Play/Options/Exit as purple bars stacked on stable's 146 px pitch from Play's measured
//! top (no Edit slot), and the skin cursor submitted to the shared painter at the pointer.
//!
//! The background picture is made here (a gradient), standing in for the skin's `menu-background`; in the game the
//! menu draws that picture when the skin has one. `OSU_RS_STABLE_MAIN_OUT=<dir>` writes the two renders there.

use osu_app::screens::View;
use osu_app::stable_main::{self, MainButton};
use osu_app::ui_assets::UiAssets;
use osu_menu::Img;
use osu_render::{RenderConfig, Renderer, Scene};

const W: u32 = 1920;
const H: u32 = 1080;

/// A sunset gradient 1920x1080, made here (no art from anywhere).
fn gradient() -> Vec<u8> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let t = y as f32 / H as f32;
        let (r, g, b) = ((255.0 * (1.0 - t) + 90.0 * t) as u8, (140.0 - 80.0 * t) as u8, (60.0 + 120.0 * t) as u8);
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            px[i] = r;
            px[i + 1] = g;
            px[i + 2] = b;
            px[i + 3] = 255;
        }
    }
    px
}

fn render(r: &mut Renderer, ui: &UiAssets, bg: Img, layout: stable_main::Layout, pointer: [f32; 2]) -> image::RgbaImage {
    let v = View::new(W as f32, H as f32);
    let mut scene = Scene::new();
    stable_main::draw(&mut scene, ui, &v, Some(bg), layout, 1.0, pointer, None);
    r.render(&scene).expect("render");
    r.read_pixels().expect("read back")
}

fn at(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let p = img.get_pixel(x, y);
    [p[0], p[1], p[2], p[3]]
}

fn pink(c: [u8; 4]) -> bool {
    c[0] > 180 && (60..170).contains(&c[1]) && (120..210).contains(&c[2])
}

fn purple(c: [u8; 4]) -> bool {
    c[2] > c[0] + 40 && (60..170).contains(&c[0]) && c[1] < 140
}

#[test]
fn stable_main_menu_matches_the_capture_layout() {
    let mut r = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())).expect("offscreen renderer");
    let ui = UiAssets::load(&mut r);
    let bg = Img { id: r.add_image(&gradient(), W, H).expect("background uploads"), size: [W as f32, H as f32] };
    let v = View::new(W as f32, H as f32);

    // Open (the `00-main-menu-buttons` state): cookie left, bars out.
    let open = render(&mut r, &ui, bg, stable_main::layout_at(10_000.0), [0.0, 0.0]);
    assert!(pink(at(&open, 690, 300)), "cookie pink at its measured place, got {:?}", at(&open, 690, 300));
    assert_eq!(at(&open, 690, 145), [255, 255, 255, 255], "the white ring at radius 400");
    for (b, y) in [(MainButton::Play, 321), (MainButton::Options, 467), (MainButton::Exit, 613)] {
        assert!(purple(at(&open, 1300, y)), "{b:?} bar is purple at y {y}, got {:?}", at(&open, 1300, y));
        let rect = stable_main::button_rect(&v, b);
        assert!((rect.y - y as f32 + rect.h / 2.0).abs() < 2.0, "{b:?} bar centre near {y}");
    }
    assert!(!purple(at(&open, 1300, 394)), "no bar in the gap between Play and Options");
    // The Play label's white ink is in its bar.
    let ink = (291..351).map(|y| (1110..1260).filter(|&x| at(&open, x, y) == [255, 255, 255, 255]).count()).sum::<usize>();
    assert!(ink > 100, "Play text ink in the bar, got {ink}");
    // The "osu!" ink is in the pink.
    let ink = (470..610).map(|y| (450..930).filter(|&x| at(&open, x, y) == [255, 255, 255, 255]).count()).sum::<usize>();
    assert!(ink > 1000, "osu! ink in the cookie, got {ink}");

    // Even while hovered, Options leaves a gutter before the white checkbox icon.
    let hover = render(&mut r, &ui, bg, stable_main::layout_at(10_000.), [1220., 465.]);
    assert!((417..480).all(|y| (1398..1407).all(|x| at(&hover, x, y)[1] < 180)), "Options runs into its icon");

    // Shut (the `00-main-menu` state): cookie centred, no bars.
    let shut = render(&mut r, &ui, bg, stable_main::layout_at(400.0), [0.0, 0.0]);
    assert!(pink(at(&shut, 960, 300)), "cookie centred while shut, got {:?}", at(&shut, 960, 300));
    assert!(!purple(at(&shut, 1300, 321)), "no Play bar while shut");

    // The loading screen: dimmed background, the turning ring's bright stroke at angle 0, the map's name.
    let mut lscene = Scene::new();
    stable_main::draw_loader(&mut lscene, &ui, &v, Some(bg), "Artist - Title [Insane]", 0.0, [0.0, 0.0], None);
    r.render(&lscene).expect("render loader");
    let loader = r.read_pixels().expect("read loader");
    // The ring's radius is 90 (outer edge) with a 13 px stroke, so its middle is at x 960 + 83.
    // The cursor: the stable main menu submits the skin cursor to the shared painter, and `hub::paint`'s last
    // step (`menu_cursor::paint`) draws it over everything. A solid white 32x32 picture stands in for the skin's.
    let solid = r.create_picture(&vec![255u8; 32 * 32 * 4], 32, 32).expect("cursor picture uploads");
    let pics = stable_main::CursorPics { cursor: (solid, [32.0, 32.0]), middle: None };
    let mut cscene = Scene::new();
    stable_main::draw(&mut cscene, &ui, &v, Some(bg), stable_main::layout_at(10_000.0), 1.0, [1500.0, 900.0], Some(&pics));
    assert!(osu_app::menu_cursor::paint(&mut cscene, [0.0, 0.0]), "a cursor was submitted for the painter");
    r.render(&cscene).expect("render cursor");
    let with_cursor = r.read_pixels().expect("read cursor");
    assert_eq!(at(&with_cursor, 1500, 900), [255, 255, 255, 255], "the cursor is at the pointer");
    assert_eq!(at(&with_cursor, 1512, 900), [255, 255, 255, 255], "and across its 32 px");
    assert!(!osu_app::menu_cursor::paint(&mut cscene, [0.0, 0.0]), "submitted once per frame");

    if let Some(dir) = std::env::var_os("OSU_RS_STABLE_MAIN_OUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        loader.save(dir.join("stable-loader.png")).unwrap();
        with_cursor.save(dir.join("stable-main-menu-cursor.png")).unwrap();
    }
    let ring = at(&loader, 1043, 540);
    assert!(ring[0] > 200 && ring[1] > 200 && ring[2] > 200, "the ring stroke at (1043, 540), got {ring:?}");
    // The light font's strokes are anti-aliased, so count bright (not only pure-white) pixels.
    let ink = (20..80).map(|y| (20..600).filter(|&x| at(&loader, x, y).iter().all(|c| *c > 170)).count()).sum::<usize>();
    assert!(ink > 100, "the map name's ink top-left, got {ink}");

    if let Some(dir) = std::env::var_os("OSU_RS_STABLE_MAIN_OUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        hover.save(dir.join("stable-options-hover.png")).unwrap();
        open.save(dir.join("stable-main-menu-open.png")).unwrap();
        shut.save(dir.join("stable-main-menu-shut.png")).unwrap();
        loader.save(dir.join("stable-loader.png")).unwrap();
    }
}
