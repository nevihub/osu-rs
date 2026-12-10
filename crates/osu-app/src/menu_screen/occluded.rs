//! The menu while the window cannot be seen (see `crate::pacing::Visibility`): no image is acquired and
//! nothing is presented; the update still ticks on the slow occluded tick.

use super::*;

impl MenuApp<'_, '_> {
    /// The window cannot be seen (the window owner tracks it).
    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        // The hidden ticks moved the frame deadline on a period each: shown again, the next frame is due now.
        if self.occluded && !occluded {
            self.next_frame = Instant::now();
        }
        self.occluded = occluded;
    }
}
