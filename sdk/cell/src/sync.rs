//! Waiting without using the processor.

use core::{
    cell::UnsafeCell,
    marker::PhantomData,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use evolos_api::{Call, Error};

/// Sleeps while `value` is still `expected`. Can also return without a reason.
pub fn futex_wait(value: &AtomicU32, expected: u32, limit: Option<Duration>) -> Result<(), Error> {
    let arguments = [
        value.as_ptr() as u64,
        expected.into(),
        crate::deadline(limit),
        0,
    ];
    match crate::plain(Call::FutexWait, arguments) {
        Ok(_) | Err(Error::Changed) => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn futex_wake(value: &AtomicU32, count: u32) {
    let _ = crate::plain(Call::FutexWake, [value.as_ptr() as u64, count.into(), 0, 0]);
}

const FREE: u32 = 0;
const TAKEN: u32 = 1;
const CONTESTED: u32 = 2;

pub struct Mutex<T> {
    state: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: The state gives access to one thread at a time.
unsafe impl<T: Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex {
            state: AtomicU32::new(FREE),
            value: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        let free = self
            .state
            .compare_exchange(FREE, TAKEN, Ordering::Acquire, Ordering::Relaxed);
        if free.is_err() {
            while self.state.swap(CONTESTED, Ordering::Acquire) != FREE {
                let _ = futex_wait(&self.state, CONTESTED, None);
            }
        }
        Guard(self, PhantomData)
    }
}

pub struct Guard<'a, T>(&'a Mutex<T>, PhantomData<*const ()>);

// SAFETY: A shared guard only gives out shared references to the value.
unsafe impl<T: Sync> Sync for Guard<'_, T> {}

impl<T> Deref for Guard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: This thread holds the lock.
        unsafe { &*self.0.value.get() }
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: This thread holds the lock.
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        if self.0.state.swap(FREE, Ordering::Release) == CONTESTED {
            futex_wake(&self.0.state, 1);
        }
    }
}
