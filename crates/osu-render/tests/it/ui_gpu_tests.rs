use super::ui_shader_source;

/// The generated shader declares exactly the set's pages, switches over them, and leaves no placeholder.
#[test]
fn the_ui_shader_is_generated_for_the_sets_page_count() {
    for pages in [8u32, 16, 32] {
        let src = ui_shader_source(pages);
        assert!(!src.contains("__UI_") && !src.contains("__WHITE_SLOT__"), "placeholder left for {pages}");
        assert!(src.contains(&format!("@binding({pages}) var ui{}: texture_2d<f32>;", pages - 1)), "last page declared for {pages}");
        assert!(src.contains(&format!("const WHITE_SLOT: u32 = {pages}u;")), "white slot for {pages}");
        assert!(src.contains(&format!("case {}u: {{ return textureSampleLevel(ui{}, ui_sampler, uv, lod); }}", pages - 1, pages - 1)), "sample case for {pages}");
    }
}
