use crate::cursor::LogicalRange;
use crate::slot::ReadSlot;
use alloc::alloc::{alloc, dealloc, handle_alloc_error};
use core::alloc::Layout;
use core::any::type_name;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

#[derive(Copy, Clone, Debug)]
struct SliceRange {
    pub start: usize,
    pub first_len: usize,
    pub second_len: usize,
}

pub(crate) struct SlicePtr<'a, T> {
    ptr: *mut MaybeUninit<T>,
    len: usize,
    phantom: PhantomData<&'a mut MaybeUninit<T>>,
}

impl<T> SlicePtr<'_, T> {
    #[inline]
    pub fn peek(&self) -> Option<&MaybeUninit<T>> {
        if self.len == 0 {
            return None;
        }

        Some(unsafe { &*self.ptr })
    }

    #[inline]
    pub fn peek_mut(&mut self) -> Option<&mut MaybeUninit<T>> {
        if self.len == 0 {
            return None;
        }

        Some(unsafe { &mut *self.ptr })
    }
}

impl<'a, T> Iterator for SlicePtr<'a, T> {
    type Item = &'a mut MaybeUninit<T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.len == 0 {
            return None;
        }

        let ptr = self.ptr;

        self.ptr = unsafe { ptr.add(1) };
        self.len -= 1;

        Some(unsafe { &mut *ptr })
    }
}

pub struct RawParts<'a, T> {
    first: SlicePtr<'a, T>,
    second: SlicePtr<'a, T>,
}

impl<T> RawParts<'_, T> {
    #[inline]
    pub fn len(&self) -> usize {
        self.first.len + self.second.len
    }

    #[inline]
    pub fn peek(&self) -> Option<&MaybeUninit<T>> {
        self.first.peek().or_else(|| self.second.peek())
    }

    #[inline]
    pub fn peek_mut(&mut self) -> Option<&mut MaybeUninit<T>> {
        self.first.peek_mut().or_else(|| self.second.peek_mut())
    }
}

impl<'a, T> Iterator for RawParts<'a, T> {
    type Item = &'a mut MaybeUninit<T>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.first.len != 0 {
            return self.first.next();
        }
        self.second.next()
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.first.len + self.second.len;
        (len, Some(len))
    }
}

impl<T> ExactSizeIterator for RawParts<'_, T> {}

impl<T> core::iter::FusedIterator for RawParts<'_, T> {}

pub(crate) struct Buffer<T> {
    ptr: NonNull<MaybeUninit<T>>,
    layout: Layout,
    mask: i64,
    capacity: i64,
    phantom: PhantomData<T>,
}

impl<T> Buffer<T> {
    fn check_capacity(capacity: usize) {
        assert!(
            capacity.is_power_of_two(),
            "Buffer capacity must be greater than 0 and must be power of 2"
        );
        assert!(
            i64::try_from(capacity).is_ok(),
            "Buffer max capacity is {}",
            i64::MAX
        );
    }

    pub fn new(capacity: usize) -> Self {
        Self::check_capacity(capacity);

        let layout = Layout::array::<MaybeUninit<T>>(capacity).unwrap_or_else(|_| {
            panic!(
                "Couldn't create layout for {}",
                type_name::<MaybeUninit<T>>()
            )
        });
        let ptr = if layout.size() == 0 {
            NonNull::dangling()
        } else {
            NonNull::new(unsafe { alloc(layout).cast::<MaybeUninit<T>>() })
                .unwrap_or_else(|| handle_alloc_error(layout))
        };

        let capacity = capacity as i64;
        let mask = capacity - 1;
        let phantom = PhantomData;

        Self {
            ptr,
            layout,
            mask,
            capacity,
            phantom,
        }
    }

    #[inline]
    pub const fn capacity(&self) -> i64 {
        self.capacity
    }

    #[inline]
    const fn wrap_sequence(&self, sequence: i64) -> usize {
        (sequence & self.mask) as usize
    }

    #[inline]
    pub unsafe fn write(&self, sequence: i64, value: T) {
        let index = self.wrap_sequence(sequence);
        unsafe { (*self.ptr.as_ptr().add(index)).write(value) };
    }

    #[inline]
    pub unsafe fn take(&self, sequence: i64) -> ReadSlot<'_, T> {
        let index = self.wrap_sequence(sequence);

        unsafe {
            let slot = &mut *self.ptr.as_ptr().add(index);
            ReadSlot::new(slot)
        }
    }

    #[inline]
    pub unsafe fn get_ref(&self, sequence: i64) -> &T {
        let index = self.wrap_sequence(sequence);
        unsafe { (*self.ptr.as_ptr().add(index)).assume_init_ref() }
    }

    #[cfg(feature = "emplace")]
    #[inline]
    pub unsafe fn get_ptr(&self, sequence: i64) -> *mut MaybeUninit<T> {
        let index = self.wrap_sequence(sequence);
        unsafe { self.ptr.as_ptr().add(index) }
    }

    #[inline]
    fn slice_range(&self, range: &LogicalRange) -> SliceRange {
        let start = self.wrap_sequence(range.low());
        let capacity = self.capacity as usize;
        let length = range.len();

        let first_len = length.min(capacity - start);
        let second_len = length - first_len;

        SliceRange {
            start,
            first_len,
            second_len,
        }
    }

    #[inline]
    pub unsafe fn raw_parts(&self, range: &LogicalRange) -> RawParts<'_, T> {
        let slice_range = self.slice_range(range);
        let ptr = self.ptr.as_ptr();
        let first = SlicePtr {
            ptr: unsafe { ptr.add(slice_range.start) },
            len: slice_range.first_len,
            phantom: Default::default(),
        };

        let second = SlicePtr {
            ptr,
            len: slice_range.second_len,
            phantom: Default::default(),
        };

        RawParts { first, second }
    }

    pub unsafe fn free(self, range: LogicalRange) {
        if core::mem::needs_drop::<T>() {
            let parts = unsafe { self.raw_parts(&range) };

            for slot in parts {
                unsafe { slot.assume_init_drop() };
            }
        }
    }
}

impl<T> Drop for Buffer<T> {
    fn drop(&mut self) {
        if self.layout.size() != 0 {
            unsafe { dealloc(self.ptr.as_ptr().cast::<u8>(), self.layout) }
        }
    }
}

// SAFETY:
// Slot ownership and synchronization are managed by the sequencer.
// Concurrent non-atomic access to the same slot is forbidden.
unsafe impl<T: Send> Sync for Buffer<T> {}

// SAFETY:
// Slot ownership and synchronization are managed by the sequencer.
// Concurrent non-atomic access to the same slot is forbidden.
unsafe impl<T: Send> Send for Buffer<T> {}
