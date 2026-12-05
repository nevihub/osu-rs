//! lazer's texture atlas order for a pixel check: the oracle's `ORACLE_ATLAS_LOG` (one JSON line per `TextureAtlas.Add`) tells which
//! picture lazer put where, and osu-render places the pictures of the same name alike (`set_ui_atlas_script`), so the mipmap levels cut
//! glyphs and sprites as lazer's do. Call before any texture or font is loaded.

use std::path::Path;

/// Feeds the log to osu-render. Returns the number of pictures scripted, `None` when the log is missing or unreadable.
pub fn feed_atlas_order(log: &Path) -> Option<usize> {
    let text = std::fs::read_to_string(log).ok()?;
    let rows: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut n = 0;
    for (kind, store) in [("fonts", osu_render::UiStore::Fonts), ("textures", osu_render::UiStore::Textures)] {
        let entries: Vec<osu_render::UiScriptEntry> = rows
            .iter()
            .filter(|r| r["store"] == kind && !r["page"].is_null())
            .map(|r| osu_render::UiScriptEntry { name: r["name"].as_str().unwrap_or_default().to_string(), width: r["w"].as_u64().unwrap_or(0) as u32, height: r["h"].as_u64().unwrap_or(0) as u32 })
            .collect();
        n += entries.len();
        osu_render::set_ui_atlas_script(store, &entries);
    }
    Some(n)
}
