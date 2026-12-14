//! Direct map launches have no loader to cover AppKit's animated Space switch.
//! Let the event loop finish the switch before starting the music and judge.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use objc2_foundation::{NSNotificationCenter, NSString};

pub(super) struct Transition {
    entered: Arc<AtomicBool>,
    deadline: Instant,
    unregister: Option<Box<dyn FnOnce()>>,
}

impl Transition {
    pub(super) fn observe() -> Self {
        let center = NSNotificationCenter::defaultCenter();
        let name = NSString::from_str("NSWindowDidEnterFullScreenNotification");
        let entered = Arc::new(AtomicBool::new(false));
        let flag = entered.clone();
        let block = block2::RcBlock::new(move |_| flag.store(true, Ordering::Release));
        // SAFETY: one application window, no object or queue constraint. The block
        // shares only an atomic and never borrows the window or the game.
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block) };
        // SAFETY: remove the retained token from its own center exactly once.
        let unregister = Some(Box::new(move || unsafe { center.removeObserver((*token).as_ref()) }) as Box<dyn FnOnce()>);
        Self { entered, unregister, deadline: Instant::now() + Duration::from_secs(2) }
    }

    pub(super) fn waiting(&self, el: &ActiveEventLoop) -> bool {
        if self.entered.load(Ordering::Acquire) {
            return false;
        }
        if Instant::now() >= self.deadline {
            crate::diag_warn!("fullscreen transition timed out, starting play");
            return false;
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        true
    }
}

impl Drop for Transition {
    fn drop(&mut self) {
        if let Some(remove) = self.unregister.take() {
            remove();
        }
    }
}
