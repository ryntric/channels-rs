use crate::sequence::LocalSequence;

pub(crate) trait Cache {
    fn value(&self) -> i64;

    fn set_value(&self, value: i64);
}

#[derive(Default)]
#[repr(transparent)]
pub(crate) struct LocalCache {
    inner: LocalSequence,
}

impl Clone for LocalCache {
    #[inline]
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Cache for LocalCache {
    #[inline]
    fn value(&self) -> i64 {
        self.inner.get()
    }

    #[inline]
    fn set_value(&self, value: i64) {
        self.inner.set(value)
    }
}
