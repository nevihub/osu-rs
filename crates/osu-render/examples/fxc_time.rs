//! Times the first frame that draws a UI quad of the special fragment shader (`fs_main`) on DX12.
//! Run with `WGPU_DX12_COMPILER=fxc OSU_RENDER_TRACE=1` to see the FXC cost the players without dxcompiler.dll pay.
use osu_render::{Blend, Corners, RenderConfig, Renderer, Scene, UiQuad, UiTexture};
fn quad(special: bool) -> UiQuad {
    let mut q = UiQuad::new(UiTexture::White, Corners { tl: [0.0, 0.0], tr: [10.0, 0.0], bl: [0.0, 10.0], br: [10.0, 10.0] }, Corners::splat([1.0; 4]));
    q.blend = Blend::Alpha;
    if special {
        q.triangle = Some([0.1, 0.0]);
    }
    q
}
fn main() {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen_on(64, 64, cfg, "dx12")).expect("dx12");
    for special in [false, true] {
        let mut s = Scene::new();
        s.ui_quad(&quad(special));
        let t = std::time::Instant::now();
        r.render(&s).unwrap();
        println!("first render (special={special}) {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
}
