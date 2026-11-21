use crate::buffer::Buffer;
use crate::cursor::LogicalRange;
use crate::sequence::INITIAL_VALUE;
use core::sync::atomic::AtomicI64;
use core::sync::atomic::Ordering::{Acquire, Release};
use std::sync::atomic::Ordering::Relaxed;

const INVALIDATION_BIT: i64 = 0x1;

pub(crate) struct TrackingBuffer {
    inner: Buffer<AtomicI64>,
}

impl TrackingBuffer {
    pub fn new(capacity: usize) -> Self {
        let buffer = Buffer::new(capacity);
        let capacity = capacity as i64;
        for i in 0..capacity {
            unsafe { buffer.write(i, AtomicI64::new(INITIAL_VALUE)) }
        }
        Self { inner: buffer }
    }

    #[inline]
    pub fn get_available(&self, low: i64, high: i64, limit: i64) -> i64 {
        let upper = high.min(limit);
        if low > upper {
            return low - 1;
        }

        for sequence in low..=upper {
            let value = unsafe { self.inner.get_ref(sequence) };
            let raw = value.load(Acquire);
            let generation = (raw & !INVALIDATION_BIT) | (sequence & INVALIDATION_BIT);
            if generation < sequence {
                return sequence - 1;
            }
        }

        upper
    }

    #[inline]
    pub unsafe fn invalidate(&self, range: &LogicalRange) {
        for sequence in range {
            let value = unsafe { self.inner.get_ref(sequence) };
            value.store(sequence ^ INVALIDATION_BIT, Relaxed);
        }
    }

    #[inline]
    pub fn set(&self, sequence: i64) {
        let value = unsafe { self.inner.get_ref(sequence) };
        value.store(sequence, Release);
    }

    #[inline]
    pub fn set_range(&self, low: i64, high: i64) {
        for sequence in low..=high {
            self.set(sequence);
        }
    }
}
