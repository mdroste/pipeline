//! A pretend drive under every folder a test uses, on the test's own thread: it can
//! be connected again, which gives its folders another device number, or be swapped
//! for another drive prepared the same way.

use std::cell::{Cell, RefCell};

thread_local! {
    static MOUNTS: Cell<u64> = const { Cell::new(0) };
    static VOLUME: RefCell<Option<Option<String>>> = const { RefCell::new(None) };
}

/// Added to the device number of each folder.
pub(super) fn mounts() -> u64 {
    MOUNTS.get()
}

/// The volume each folder is on, when a pretend drive is in use.
pub(super) fn volume() -> Option<Option<String>> {
    VOLUME.with_borrow(Clone::clone)
}

pub(crate) struct TestDrive;

impl TestDrive {
    pub(crate) fn new(volume: &str) -> Self {
        let drive = Self;
        drive.swap(Some(volume));
        drive
    }

    pub(crate) fn connect_again(&self) {
        MOUNTS.set(MOUNTS.get() + 1);
    }

    /// `None` is a file system that doesn't say which volume it is.
    pub(crate) fn swap(&self, volume: Option<&str>) {
        VOLUME.set(Some(volume.map(str::to_owned)));
    }
}

impl Drop for TestDrive {
    fn drop(&mut self) {
        MOUNTS.set(0);
        VOLUME.set(None);
    }
}
