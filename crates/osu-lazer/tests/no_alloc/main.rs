//! Every check that a steady-state frame touches the heap zero times, in one test binary because a binary holds one `#[global_allocator]`
//! (`counting.rs`). Same method as `crates/osu-ui/tests/no_alloc.rs`.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

mod circle;
mod counting;
mod cursor_ripples;
mod hud;
mod pause_slice;
mod playfield;
mod song_select_scroll;

#[path = "../common/mod.rs"]
mod common;
pub use common::pixel_lock;
