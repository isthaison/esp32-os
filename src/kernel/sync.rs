//! Minimal interrupt-safe synchronisation primitives.
//!
//! Everything runs on a single core, so a `critical_section` is enough to get
//! mutual exclusion. Using the closure-based `with()` API (instead of a guard
//! type) makes it impossible to accidentally hold a lock across an `.await`.

use core::cell::UnsafeCell;
use critical_section::Mutex as CsMutex;

/// A mutex backed by a critical section (interrupts disabled while held).
pub struct Mutex<T> {
    inner: CsMutex<UnsafeCell<T>>,
}

// SAFETY: access is serialised by the critical section; `T: Send` is required
// because a value can move between contexts (task / interrupt handler).
unsafe impl<T: Send> Send for Mutex<T> {}
unsafe impl<T: Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            inner: CsMutex::new(UnsafeCell::new(value)),
        }
    }

    /// Run `f` with exclusive access to the protected value.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        critical_section::with(|cs| {
            let cell = self.inner.borrow(cs);
            // SAFETY: the critical section guarantees exclusive access and no
            // other reference to the value can exist at this point.
            f(unsafe { &mut *cell.get() })
        })
    }
}

/// A cell that can be written exactly once, useful for late initialisation.
#[allow(dead_code)]
pub struct Once<T> {
    inner: Mutex<Option<T>>,
}

#[allow(dead_code)]
impl<T> Once<T> {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub fn set(&self, value: T) {
        self.inner.with(|slot| {
            if slot.is_none() {
                *slot = Some(value);
            }
        });
    }

    pub fn with<R>(&self, f: impl FnOnce(Option<&mut T>) -> R) -> R {
        self.inner.with(|slot| f(slot.as_mut()))
    }
}
