use crate::buffer::RawParts;
use crate::core::ChannelCore;
use crate::cursor::{ConsumerCursor, LogicalRange, ProducerCursor};
use core::fmt::{Debug, Formatter};
use std::mem::MaybeUninit;

pub type WriteResult<T> = Result<(), T>;
pub type CommitResult<L> = Result<(), L>;

pub trait WriteLease<T>: Sized + Debug {
    fn write(&mut self, value: T) -> WriteResult<T>;

    #[cfg(feature = "emplace")]
    unsafe fn slot(&mut self) -> Option<&mut MaybeUninit<T>>;

    fn commit(self) -> CommitResult<Self>;

    fn remaining(&self) -> usize;
}

pub trait ReadLease<T>: Sized + Debug {
    fn take(&mut self) -> Option<T>;

    #[cfg(feature = "emplace")]
    unsafe fn slot(&mut self) -> Option<&MaybeUninit<T>>;

    fn commit(self) -> CommitResult<Self>;

    fn remaining(&self) -> usize;
}

pub(crate) struct GenericWriteLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    core: &'core ChannelCore<T, P, C>,
    range: LogicalRange,
    parts: RawParts<'core, T>,
}

impl<'core, T, P, C> GenericWriteLease<'core, T, P, C>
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
}

impl<T, P, C> Debug for GenericWriteLease<'_, T, P, C>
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

impl<T, P, C> Debug for GenericReadLease<'_, T, P, C>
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

impl<T, P, C> WriteLease<T> for GenericWriteLease<'_, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    #[inline]
    fn write(&mut self, value: T) -> WriteResult<T> {
        let Some(slot) = self.parts.next() else {
            return WriteResult::Err(value);
        };

        slot.write(value);
        WriteResult::Ok(())
    }

    #[cfg(feature = "emplace")]
    #[inline]
    unsafe fn slot(&mut self) -> Option<&mut MaybeUninit<T>> {
        self.parts.next()
    }

    #[inline]
    fn commit(self) -> CommitResult<Self> {
        if self.remaining() == 0 {
            self.core.publish_range(self.range);
            return CommitResult::Ok(());
        }
        CommitResult::Err(self)
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.parts.len()
    }
}

pub(crate) struct GenericReadLease<'core, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    core: &'core ChannelCore<T, P, C>,
    range: LogicalRange,
    parts: RawParts<'core, T>,
}

impl<'core, T, P, C> GenericReadLease<'core, T, P, C>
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
}

impl<T, P, C> ReadLease<T> for GenericReadLease<'_, T, P, C>
where
    P: ProducerCursor,
    C: ConsumerCursor,
{
    #[inline]
    fn take(&mut self) -> Option<T> {
        self.parts
            .next()
            .map(|slot| unsafe { slot.assume_init_read() })
    }

    #[cfg(feature = "emplace")]
    #[inline]
    unsafe fn slot(&mut self) -> Option<&MaybeUninit<T>> {
        self.parts.next().map(|slot| &*slot)
    }

    #[inline]
    fn commit(self) -> CommitResult<Self> {
        if self.remaining() == 0 {
            self.core.complete_range(self.range);
            return CommitResult::Ok(());
        }
        CommitResult::Err(self)
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.parts.len()
    }
}
