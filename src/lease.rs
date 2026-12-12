use crate::buffer::RawParts;
use crate::core::ChannelCore;
use crate::cursor::{ConsumerCursor, LogicalRange, ProducerCursor};
use crate::slot::ReadSlot;
use core::fmt::{Debug, Formatter};
use std::mem::MaybeUninit;

pub struct WriteHandle<'lease, 'core, T> {
    parts: &'lease mut RawParts<'core, T>,
}

impl<T> WriteHandle<'_, '_, T> {
    #[inline]
    pub fn write(&mut self, value: T) -> Result<(), T> {
        let Some(slot) = self.parts.next() else {
            return Result::Err(value);
        };

        slot.write(value);
        Result::Ok(())
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn slot(&mut self) -> Option<&mut MaybeUninit<T>> {
        self.parts.next()
    }
}

pub struct ReadHandle<'lease, 'core, T> {
    parts: &'lease mut RawParts<'core, T>,
}

impl<T> ReadHandle<'_, '_, T> {
    #[inline]
    pub fn peek(&self) -> Option<&T> {
        self.parts
            .peek()
            .map(|slot| unsafe { slot.assume_init_ref() })
    }

    #[inline]
    pub fn peek_mut(&mut self) -> Option<&mut T> {
        self.parts
            .peek_mut()
            .map(|slot| unsafe { slot.assume_init_mut() })
    }
}

impl<'lease, 'core, T> Iterator for ReadHandle<'lease, 'core, T>
where
    'core: 'lease,
{
    type Item = ReadSlot<'lease, T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.parts.next().map(|slot| unsafe { ReadSlot::new(slot) })
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.parts.len();
        (remaining, Some(remaining))
    }
}

impl<T> ExactSizeIterator for ReadHandle<'_, '_, T> {
    #[inline]
    fn len(&self) -> usize {
        self.parts.len()
    }
}

impl<T> std::iter::FusedIterator for ReadHandle<'_, '_, T> {}

pub(crate) struct WriteLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    core: &'core ChannelCore<T, P, C>,
    range: LogicalRange,
    parts: RawParts<'core, T>,
}

impl<'core, T, P, C> WriteLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    pub(crate) fn new(
        core: &'core ChannelCore<T, P, C>,
        range: LogicalRange,
        parts: RawParts<'core, T>,
    ) -> Self {
        Self { core, range, parts }
    }

    #[inline]
    pub(crate) fn handle(&mut self) -> WriteHandle<'_, 'core, T> {
        WriteHandle {
            parts: &mut self.parts,
        }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.parts.len()
    }
}

impl<T, P, C> Drop for WriteLease<'_, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    fn drop(&mut self) {
        self.core.publish_range(self.range);
    }
}

impl<T, P, C> Debug for WriteLease<'_, T, P, C>
where
    C: ConsumerCursor,
    P: ProducerCursor,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WriteLease")
            .field("remaining", &self.remaining())
            .field("range", &self.range)
            .finish()
    }
}

pub(crate) struct ReadLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    core: &'core ChannelCore<T, P, C>,
    range: LogicalRange,
    parts: RawParts<'core, T>,
}

impl<'core, T, P, C> ReadLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    pub(crate) fn new(
        core: &'core ChannelCore<T, P, C>,
        range: LogicalRange,
        parts: RawParts<'core, T>,
    ) -> Self {
        Self { core, range, parts }
    }

    pub(crate) fn handle(&mut self) -> ReadHandle<'_, 'core, T> {
        ReadHandle {
            parts: &mut self.parts,
        }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.parts.len()
    }
}

impl<T, P, C> Debug for ReadLease<'_, T, P, C>
where
    C: ConsumerCursor,
    P: ProducerCursor,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ReadLease")
            .field("remaining", &self.remaining())
            .field("range", &self.range)
            .finish()
    }
}

impl<T, P, C> Drop for ReadLease<'_, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    #[inline]
    fn drop(&mut self) {
        for slot in self.parts.by_ref() {
            unsafe { slot.assume_init_drop() }
        }
        self.core.complete_range(self.range);
    }
}
