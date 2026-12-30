//! Limit concurrent device setup and use in the tests that open their own renderers.
//! Take one slot per case, before other locks and before spawning a copy of the test.
//! Each case keeps its own device, validation scopes and draw state.

use std::sync::{Condvar, Mutex};

static FREE: Mutex<usize> = Mutex::new(2);
static AVAILABLE: Condvar = Condvar::new();

pub(crate) struct Slot(());

pub(crate) fn slot() -> Slot {
    let free = FREE.lock().unwrap_or_else(|e| e.into_inner());
    let mut free = AVAILABLE.wait_while(free, |n| *n == 0).unwrap_or_else(|e| e.into_inner());
    *free -= 1;
    Slot(())
}

impl Drop for Slot {
    fn drop(&mut self) {
        *FREE.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        AVAILABLE.notify_one();
    }
}
