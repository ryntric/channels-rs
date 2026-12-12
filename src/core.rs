use crate::cache::Cache;
use crate::claim::{AvailabilityResult, ClaimEndpoint};
use crate::cursor::{ConsumerCursor, LogicalRange, ProducerCursor};
use crate::lease::{ReadHandle, ReadLease, WriteHandle, WriteLease};
use crate::reservation::Reservation;
use crate::ring_buffer::RingBuffer;

use crate::buffer::RawParts;
use crate::claim;
use alloc::sync::Arc;
use claim::ClaimResult;
use core::mem::MaybeUninit;

pub type PushResult<T> = Result<(), T>;

pub(crate) struct ChannelCore<T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    producer_cursor: P,
    consumer_cursor: C,
    ring_buffer: RingBuffer<T>,
}

impl<T, P, C> ChannelCore<T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    pub fn new(ring_buffer: RingBuffer<T>, producer_cursor: P, consumer_cursor: C) -> Self {
        Self {
            producer_cursor,
            consumer_cursor,
            ring_buffer,
        }
    }

    #[inline]
    pub fn assert_claim_size(&self, n: i64) {
        let capacity = self.ring_buffer.capacity();

        assert!(
            n > 0 && n <= capacity,
            "claim size must be in 1..={capacity}, got {n}"
        );
    }

    #[inline]
    pub unsafe fn take(&self, sequence: i64) -> T {
        unsafe { self.ring_buffer.take(sequence) }
    }

    #[inline]
    pub unsafe fn write(&self, sequence: i64, value: T) {
        unsafe { self.ring_buffer.write(sequence, value) }
    }

    #[inline]
    pub unsafe fn raw_parts(&self, range: &LogicalRange) -> RawParts<'_, T> {
        unsafe { self.ring_buffer.raw_parts(range) }
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn get_ptr(&self, sequence: i64) -> *mut MaybeUninit<T> {
        unsafe { self.ring_buffer.get_ptr(sequence) }
    }

    #[inline]
    pub fn capacity(&self) -> i64 {
        self.ring_buffer.capacity()
    }

    #[inline]
    pub fn producer_cursor(&self) -> &P {
        &self.producer_cursor
    }

    #[inline]
    pub fn consumer_cursor(&self) -> &C {
        &self.consumer_cursor
    }

    #[inline]
    pub fn publish(&self, sequence: i64) {
        self.producer_cursor.publish(sequence);
    }

    #[inline]
    pub fn publish_range(&self, range: LogicalRange) {
        self.producer_cursor.publish_range(range);
    }

    #[inline]
    pub fn complete(&self, sequence: i64) {
        self.consumer_cursor.complete(sequence);
    }

    #[inline]
    pub fn complete_range(&self, range: LogicalRange) {
        self.consumer_cursor.complete_range(range);
    }
}

pub(crate) struct GenericSender<T, K, R, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    cache: K,
    reservation: R,
    core: Arc<ChannelCore<T, P, C>>,
}

pub(crate) struct GenericReceiver<T, K, R, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    cache: K,
    reservation: R,
    core: Arc<ChannelCore<T, P, C>>,
}

impl<T, K, R, P, C> ClaimEndpoint for GenericSender<T, K, R, P, C>
where
    K: Cache,
    R: Reservation,
    P: ProducerCursor,
    C: ConsumerCursor,
{
    type Cache = K;
    type Reservation = R;
    type Gating = C;

    #[inline]
    fn cache(&self) -> &Self::Cache {
        &self.cache
    }

    #[inline]
    fn reservation(&self) -> &Self::Reservation {
        &self.reservation
    }

    #[inline]
    fn gating(&self) -> &Self::Gating {
        self.core.consumer_cursor()
    }

    #[inline]
    fn try_claim(&self, n: i64, current: i64) -> ClaimResult {
        let next = current + n;
        let required = next - self.core.capacity();
        if self.try_ensure_availability(required, next) == AvailabilityResult::Unavailable {
            return ClaimResult::Unavailable;
        }

        match self.reservation().try_reserve(current, next) {
            Ok(sequence) => ClaimResult::Claimed(sequence),
            Err(actual) => ClaimResult::Contended(actual),
        }
    }
}

impl<T, K, R, P, C> ClaimEndpoint for GenericReceiver<T, K, R, P, C>
where
    K: Cache,
    R: Reservation,
    P: ProducerCursor,
    C: ConsumerCursor,
{
    type Cache = K;
    type Reservation = R;
    type Gating = P;

    #[inline]
    fn cache(&self) -> &Self::Cache {
        &self.cache
    }

    #[inline]
    fn reservation(&self) -> &Self::Reservation {
        &self.reservation
    }

    #[inline]
    fn gating(&self) -> &Self::Gating {
        self.core.producer_cursor()
    }

    #[inline]
    fn try_claim(&self, n: i64, current: i64) -> ClaimResult {
        if self.try_ensure_availability(current + 1, current + n) == AvailabilityResult::Unavailable
        {
            return ClaimResult::Unavailable;
        }

        let cache = self.cache();
        let next = core::cmp::min(current + n, cache.value());

        match self.reservation().try_reserve(current, next) {
            Ok(range) => ClaimResult::Claimed(range),
            Err(actual) => ClaimResult::Contended(actual),
        }
    }
}

impl<T, K, R, P, C> GenericSender<T, K, R, P, C>
where
    K: Cache,
    R: Reservation,
    P: ProducerCursor,
    C: ConsumerCursor,
{
    pub fn new(cache: K, reservation: R, core: Arc<ChannelCore<T, P, C>>) -> Self {
        Self {
            cache,
            reservation,
            core,
        }
    }

    #[inline]
    pub fn core(&self) -> &Arc<ChannelCore<T, P, C>> {
        &self.core
    }

    #[inline]
    pub fn try_push(&self, value: T) -> PushResult<T> {
        let Some(range) = self.try_claim_n(1) else {
            return Err(value);
        };

        let sequence = range.high();

        unsafe { self.core.write(sequence, value) }
        self.core.publish(sequence);

        Ok(())
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn try_emplace<F>(&self, f: F) -> PushResult<F>
    where
        F: FnOnce(&mut MaybeUninit<T>),
    {
        let Some(range) = self.try_claim_n(1) else {
            return Err(f);
        };

        let sequence = range.high();

        unsafe { f(&mut *self.core.get_ptr(sequence)) };

        self.core.publish(sequence);

        Ok(())
    }

    #[inline]
    pub fn push(&self, value: T) {
        let range = self.claim_n(1);
        let sequence = range.high();

        unsafe { self.core.write(sequence, value) }
        self.core.publish(sequence);
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn emplace<F>(&self, f: F)
    where
        F: FnOnce(&mut MaybeUninit<T>),
    {
        let range = self.claim_n(1);
        let sequence = range.high();

        unsafe { f(&mut *self.core.get_ptr(sequence)) };

        self.core.publish(sequence);
    }

    #[inline]
    pub fn try_with_lease<'core, F, O>(&'core self, n: usize, f: F) -> Option<O>
    where
        F: for<'lease> FnOnce(WriteHandle<'lease, 'core, T>) -> O,
    {
        let n = n as i64;
        self.core.assert_claim_size(n);

        let range = self.try_claim_n(n)?;
        let parts = unsafe { self.core.raw_parts(&range) };

        let mut lease = WriteLease::new(&self.core, range, parts);

        let result = f(lease.handle());

        lease.commit().expect("Incomplete write");

        Some(result)
    }

    #[inline]
    pub fn with_lease<'core, F, O>(&'core self, n: usize, f: F) -> O
    where
        F: for<'lease> FnOnce(WriteHandle<'lease, 'core, T>) -> O,
    {
        let n = n as i64;
        self.core.assert_claim_size(n);

        let range = self.claim_n(n);
        let parts = unsafe { self.core.raw_parts(&range) };

        let mut lease = WriteLease::new(&self.core, range, parts);

        let result = f(lease.handle());

        lease.commit().expect("Incomplete write");

        result
    }
}

impl<T, K, R, P, C> GenericReceiver<T, K, R, P, C>
where
    K: Cache,
    R: Reservation,
    P: ProducerCursor,
    C: ConsumerCursor,
{
    pub fn new(cache: K, reservation: R, core: Arc<ChannelCore<T, P, C>>) -> Self {
        Self {
            cache,
            reservation,
            core,
        }
    }

    #[inline]
    pub fn core(&self) -> &Arc<ChannelCore<T, P, C>> {
        &self.core
    }

    #[inline]
    pub fn try_take(&self) -> Option<T> {
        let range = self.try_claim_n(1)?;
        let sequence = range.high();

        let value = unsafe { self.core.take(sequence) };
        self.core.complete(sequence);

        Some(value)
    }

    #[inline]
    pub fn take(&self) -> T {
        let range = self.claim_n(1);
        let sequence = range.high();

        let value = unsafe { self.core.take(sequence) };
        self.core.complete(sequence);

        value
    }

    #[inline]
    pub fn try_with_lease<'core, F, O>(&'core self, n: usize, f: F) -> Option<O>
    where
        F: for<'lease> FnOnce(ReadHandle<'lease, 'core, T>) -> O,
    {
        let n = n as i64;
        self.core.assert_claim_size(n);

        let range = self.try_claim_n(n)?;
        let parts = unsafe { self.core.raw_parts(&range) };

        let mut lease = ReadLease::new(&self.core, range, parts);

        let result = f(lease.handle());

        lease.commit().expect("Incomplete read");

        Some(result)
    }

    #[inline]
    pub fn with_lease<'core, F, O>(&'core self, n: usize, f: F) -> O
    where
        F: for<'lease> FnOnce(ReadHandle<'lease, 'core, T>) -> O,
    {
        let n = n as i64;
        self.core.assert_claim_size(n);

        let range = self.claim_n(n);
        let parts = unsafe { self.core.raw_parts(&range) };

        let mut lease = ReadLease::new(&self.core, range, parts);

        let result = f(lease.handle());

        lease.commit().expect("Incomplete read");

        result
    }
}
