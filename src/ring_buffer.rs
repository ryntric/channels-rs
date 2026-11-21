use crate::buffer::{Buffer, RawParts};
use crate::cursor::LogicalRange;
use core::mem::MaybeUninit;

pub(crate) struct RingBuffer<T> {
    inner: Buffer<T>,
}

impl<T> RingBuffer<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Buffer::new(capacity),
        }
    }

    #[inline]
    pub const fn capacity(&self) -> i64 {
        self.inner.capacity()
    }

    #[inline]
    pub unsafe fn write(&self, sequence: i64, value: T) {
        unsafe { self.inner.write(sequence, value) }
    }

    #[inline]
    pub unsafe fn take(&self, sequence: i64) -> T {
        unsafe { self.inner.take(sequence) }
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn get_ptr(&self, sequence: i64) -> *mut MaybeUninit<T> {
        unsafe { self.inner.get_ptr(sequence) }
    }

    #[inline]
    pub unsafe fn raw_parts<'a>(&self, range: &LogicalRange) -> RawParts<'a, T> {
        unsafe { self.inner.raw_parts(range) }
    }

    #[inline]
    pub unsafe fn drop(&self, sequence: i64) {
        unsafe { self.inner.drop(sequence) }
    }

    #[inline]
    pub unsafe fn drop_range(&self, range: &LogicalRange) {
        unsafe { self.inner.drop_range(range) }
    }

    pub unsafe fn free(self, ranges: &[LogicalRange]) {
        unsafe { self.inner.free(ranges) }
    }
}
