use crate::reservation::{Reservation, SharedReservation};
use crate::sequence::SharedSequence;
use crate::tracking::TrackingBuffer;

use core::ops::RangeInclusive;
use core::sync::atomic::Ordering::{Acquire, Release};

#[derive(Clone, Copy, Debug)]
pub(crate) struct LogicalRange {
    low: i64,
    high: i64,
}

impl LogicalRange {
    pub fn new(low: i64, high: i64) -> Self {
        Self { low, high }
    }

    #[inline]
    pub fn len(&self) -> usize {
        (self.high - self.low + 1) as usize
    }

    #[inline]
    pub fn low(&self) -> i64 {
        self.low
    }

    #[inline]
    pub fn high(&self) -> i64 {
        self.high
    }
}

impl IntoIterator for &LogicalRange {
    type Item = i64;
    type IntoIter = RangeInclusive<i64>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.low..=self.high
    }
}

impl IntoIterator for LogicalRange {
    type Item = i64;
    type IntoIter = RangeInclusive<i64>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.low..=self.high
    }
}

pub(crate) trait Cursor {
    fn upper_bound(&self) -> i64;

    fn highest_available(&self, low: i64, high: i64, limit: i64) -> i64;
}

pub(crate) trait CancellableCursor<R: Reservation>: Cursor {
    fn cancel(&self, reservation: &R, range: LogicalRange);
}

pub(crate) trait ProducerCursor: Cursor {
    fn publish(&self, sequence: i64);

    fn publish_range(&self, range: LogicalRange);
}

pub(crate) trait ConsumerCursor: Cursor {
    fn complete(&self, sequence: i64);

    fn complete_range(&self, range: LogicalRange);
}

pub(crate) struct TrackedCursor {
    reservation: SharedReservation,
    availability: TrackingBuffer,
}

impl TrackedCursor {
    pub fn new(capacity: usize, reservation: SharedReservation) -> Self {
        Self {
            reservation,
            availability: TrackingBuffer::new(capacity),
        }
    }
}

impl Cursor for TrackedCursor {
    #[inline]
    fn upper_bound(&self) -> i64 {
        self.reservation.reserved()
    }

    #[inline]
    fn highest_available(&self, low: i64, high: i64, limit: i64) -> i64 {
        self.availability.get_available(low, high, limit)
    }
}

#[derive(Default)]
#[repr(transparent)]
pub(crate) struct DirectCursor {
    committed: SharedSequence,
}

impl Cursor for DirectCursor {
    #[inline]
    fn upper_bound(&self) -> i64 {
        self.committed.load(Acquire)
    }

    #[inline]
    fn highest_available(&self, _: i64, high: i64, _: i64) -> i64 {
        high
    }
}

impl ProducerCursor for DirectCursor {
    #[inline]
    fn publish(&self, sequence: i64) {
        self.committed.store(sequence, Release);
    }

    #[inline]
    fn publish_range(&self, range: LogicalRange) {
        self.committed.store(range.high(), Release);
    }
}

impl ConsumerCursor for DirectCursor {
    #[inline]
    fn complete(&self, sequence: i64) {
        self.committed.store(sequence, Release);
    }

    #[inline]
    fn complete_range(&self, range: LogicalRange) {
        self.committed.store(range.high(), Release);
    }
}

impl ProducerCursor for TrackedCursor {
    #[inline]
    fn publish(&self, sequence: i64) {
        self.availability.set(sequence);
    }

    #[inline]
    fn publish_range(&self, range: LogicalRange) {
        self.availability.set_range(range.low(), range.high());
    }
}

impl ConsumerCursor for TrackedCursor {
    #[inline]
    fn complete(&self, sequence: i64) {
        self.availability.set(sequence);
    }

    #[inline]
    fn complete_range(&self, range: LogicalRange) {
        self.availability.set_range(range.low(), range.high());
    }
}
