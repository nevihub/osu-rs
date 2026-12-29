//! Pause, resume and deferred focus loss share one state.

/// The pause lifecycle of a play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PauseFlow {
    /// Playing with no pause owed.
    Playing,
    /// Focus was lost while a pause could not happen yet (a break or the pause cooldown).
    FocusPending,
    /// The play is paused (`screen` may still be Play for a paused replay or the stable fail sweep).
    Paused,
    /// A paused play is waiting for the player to confirm the resume.
    Resuming,
}

impl PauseFlow {
    pub(super) fn paused(self) -> bool {
        matches!(self, Self::Paused | Self::Resuming)
    }

    pub(super) fn waiting(self) -> bool {
        matches!(self, Self::Resuming)
    }

    pub(super) fn focus_pending(self) -> bool {
        matches!(self, Self::FocusPending)
    }

    /// The play pauses now (pause menu, fail): any resume wait or deferred focus pause ends.
    pub(super) fn on_pause(self) -> Self {
        Self::Paused
    }

    /// Continue on the pause menu starts waiting for the resume confirmation.
    /// Only a paused play can resume.
    pub(super) fn on_resume(self) -> Self {
        match self {
            Self::Paused | Self::Resuming => Self::Resuming,
            other => other,
        }
    }

    /// The resume completed (or the pause menu was closed): an unpaused play.
    pub(super) fn on_resume_finished(self) -> Self {
        match self {
            Self::Paused | Self::Resuming => Self::Playing,
            other => other,
        }
    }

    /// The resume was cancelled without unpausing: back to the pause menu.
    pub(super) fn on_resume_cancelled(self) -> Self {
        match self {
            Self::Resuming => Self::Paused,
            other => other,
        }
    }

    /// The play pauses or unpauses in place (replay Space, focus loss in the stable look).
    pub(super) fn toggled(self) -> Self {
        if self.paused() { Self::Playing } else { Self::Paused }
    }

    /// Focus was lost while the pause could not happen yet: defer it only while playing.
    pub(super) fn defer_focus_pause(self) -> Self {
        match self {
            Self::Playing | Self::FocusPending => Self::FocusPending,
            other => other,
        }
    }

    /// The deferred focus pause was cancelled or already happened: clear it, keeping a pause.
    pub(super) fn cancel_focus_pause(self) -> Self {
        match self {
            Self::FocusPending => Self::Playing,
            other => other,
        }
    }

    /// A new attempt: clears a pause/resume, while an unfocused window still owes its pause.
    pub(super) fn on_retry(self) -> Self {
        match self {
            Self::FocusPending => Self::FocusPending,
            _ => Self::Playing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_pause_transitions_cover_loss_regain_pause_and_retry() {
        let playing = PauseFlow::Playing;
        assert_eq!(playing.defer_focus_pause(), PauseFlow::FocusPending);
        assert_eq!(PauseFlow::FocusPending.defer_focus_pause(), PauseFlow::FocusPending);
        assert_eq!(PauseFlow::FocusPending.cancel_focus_pause(), PauseFlow::Playing);
        assert_eq!(PauseFlow::FocusPending.on_pause(), PauseFlow::Paused);
        assert_eq!(PauseFlow::FocusPending.on_retry(), PauseFlow::FocusPending);
        assert_eq!(PauseFlow::Paused.defer_focus_pause(), PauseFlow::Paused, "never both paused and owed");
        assert_eq!(PauseFlow::Paused.on_retry(), PauseFlow::Playing);
    }

    #[test]
    fn pause_resume_retry_transitions_keep_resume_only_while_paused() {
        assert_eq!(PauseFlow::Playing.on_pause(), PauseFlow::Paused);
        assert_eq!(PauseFlow::Paused.on_resume(), PauseFlow::Resuming);
        assert_eq!(PauseFlow::Resuming.on_resume(), PauseFlow::Resuming);
        assert_eq!(PauseFlow::Resuming.on_resume_cancelled(), PauseFlow::Paused);
        assert_eq!(PauseFlow::Resuming.on_resume_finished(), PauseFlow::Playing);
        assert_eq!(PauseFlow::Resuming.on_pause(), PauseFlow::Paused, "a pause cancels the resume wait");
        assert_eq!(PauseFlow::Resuming.on_retry(), PauseFlow::Playing);
        assert_eq!(PauseFlow::Paused.toggled(), PauseFlow::Playing);
        assert_eq!(PauseFlow::Playing.toggled(), PauseFlow::Paused);
        assert_eq!(PauseFlow::Playing.on_resume(), PauseFlow::Playing, "cannot resume an unpaused play");
        assert!(PauseFlow::Resuming.waiting());
        assert!(!PauseFlow::Paused.waiting());
        assert!(!PauseFlow::Paused.focus_pending());
    }
}
