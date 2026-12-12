use core::mem::{ManuallyDrop, MaybeUninit};
use core::ops::{Deref, DerefMut};

#[repr(transparent)]
pub struct ReadSlot<'slot, T>(&'slot mut MaybeUninit<T>);

impl<'slot, T> ReadSlot<'slot, T> {
    /// # Safety
    ///
    /// The slot must contain a valid, initialized value of `T`.
    /// The caller transfers responsibility for destroying
    /// the value to this guard.
    pub(crate) unsafe fn new(slot: &'slot mut MaybeUninit<T>) -> Self {
        Self(slot)
    }

    #[inline]
    pub fn into_inner(self) -> T {
        let guard = ManuallyDrop::new(self);
        unsafe { guard.0.assume_init_read() }
    }
}

impl<T> Deref for ReadSlot<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &Self::Target {
        unsafe { self.0.assume_init_ref() }
    }
}

impl<T> DerefMut for ReadSlot<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { self.0.assume_init_mut() }
    }
}

impl<T> Drop for ReadSlot<'_, T> {
    #[inline]
    fn drop(&mut self) {
        unsafe { self.0.assume_init_drop() }
    }
}
