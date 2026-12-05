//! The song select screen around the carousel: title wedge, details area, filter control, offline footer buttons, the no-results
//! placeholder and the screen's glue (selection and filter debounces, typing, Esc).
//!
//! NOT PORTED YET. The carousel and its panels (`view`, `panel*`, `star`, `widgets`) are; the parts below are listed in the worker's report.
//! Every entry point stops the program rather than doing a part of the work.

/// lazer: osu.Game/Screens/SelectV2/SongSelect.cs: the screen (wedges, filter control, footer) around `CarouselView`.
pub struct SongSelectScreen;

impl SongSelectScreen {
    /// lazer: SongSelect.load: `TitleWedge`/`BeatmapTitleWedge`, `BeatmapDetailsArea`, `FilterControl` (a `ShearedSearchTextBox`), the footer's
    /// mods/random/options buttons and the `NoResultsPlaceholder`.
    #[allow(clippy::new_without_default)] // a stub that stops the program: no default makes sense
    pub fn new() -> SongSelectScreen {
        todo!("song select screen: title wedge, details area, filter control, footer buttons, no-results placeholder")
    }

    /// lazer: SongSelect: the 150 ms selection debounce, the 250 ms filter debounce, typing into the search box, Esc clearing it.
    pub fn handle_input(&mut self) {
        todo!("song select screen glue: debounces, typing, Esc")
    }
}
