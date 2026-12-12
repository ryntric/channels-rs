use crate::cursor::LogicalRange;
use crate::sequence::{LocalSequence, SharedSequence};
use alloc::sync::Arc;
use core::sync::atomic::Ordering::Relaxed;

pub(crate) type ReservationResult = Result<LogicalRange, i64>;

pub(crate) trait Reservation {
    fn reserved(&self) -> i64;

    fn try_reserve(&self, expected: i64, next: i64) -> ReservationResult;
}

#[derive(Default)]
#[repr(transparent)]
pub(crate) struct LocalReservation {
    inner: LocalSequence,
}

#[derive(Default, Clone)]
#[repr(transparent)]
pub(crate) struct SharedReservation {
    inner: Arc<SharedSequence>,
}

impl Reservation for LocalReservation {
    #[inline]
    fn reserved(&self) -> i64 {
        self.inner.get()
    }

    #[inline]
    fn try_reserve(&self, expected: i64, next: i64) -> ReservationResult {
        self.inner.set(next);
        Ok(LogicalRange::new(expected + 1, next))
    }
}

impl Reservation for SharedReservation {
    #[inline]
    fn reserved(&self) -> i64 {
        self.inner.load(Relaxed)
    }

    #[inline]
    fn try_reserve(&self, expected: i64, next: i64) -> ReservationResult {
        self.inner
            .compare_exchange_weak(expected, next, Relaxed, Relaxed)
            .map(|claimed| LogicalRange::new(claimed + 1, next))
    }
}
