//! Defines the [`MiSyncHeap`] type and associated functionality.
//!
//! This type is present only on mimalloc v3.

use core::ptr::NonNull;

use sys::{self, mi_heap_t};

use crate::heap::{MiHeapAllocError, MiLocalHeap};

/// A first-class heap, owning a group of allocations.
///
/// In v3 heaps can be used to allocate efficiently from any thread
/// without needing a [`MiLocalHeap`].
pub struct MiSyncHeap {
    ptr: NonNull<mi_heap_t>,
}
impl MiSyncHeap {
    /// Create a new heap.
    #[inline]
    pub fn new() -> Result<Self, MiHeapAllocError> {
        // SAFETY: This function is safe to call
        let raw_heap = unsafe { crate::sys::mi_heap_new() };
        if raw_heap.is_null() {
            Err(MiHeapAllocError(()))
        } else {
            // SAFETY: We know newly allocated heap is valid
            unsafe { Ok(Self::from_owned_ptr(raw_heap)) }
        }
    }

    /// Convert an owned pointer to a heap into a [`MiSyncHeap`] wrapper.
    ///
    /// The heap will be [deleted] when [`Drop`] is called.
    ///
    /// [deleted]: crate::heap::MiOwnedHeap::delete
    ///
    /// # Safety
    /// The pointer must represent a valid heap
    /// that the caller has ownership of.
    #[inline]
    pub unsafe fn from_owned_ptr(ptr: *mut mi_heap_t) -> Self {
        MiSyncHeap {
            // SAFETY: Caller guarantees validity, meaning this is not null
            ptr: unsafe { NonNull::new_unchecked(ptr) },
        }
    }

    /// Using a borrowed pointer to the heap, execute the specified closure.
    ///
    /// # Safety
    /// The pointer must represent a valid heap,
    /// valid for the duration of the closure.
    #[inline]
    #[cfg(feature = "force-mimalloc-v3")]
    #[cfg_attr(feature = "nightly-doc", doc(cfg(feature = "force-mimalloc-v3")))]
    pub unsafe fn with_borrowed_ptr<R>(heap: *mut mi_heap_t, func: impl FnOnce(&MiSyncHeap) -> R) -> R {
        use core::mem::ManuallyDrop;
        // SAFETY: The caller guarantees the validity of the pointer.
        // The ManuallyDrop ensures that the destructor is not executed,
        // and the callback only receives a & reference so cannot do anything bad
        let heap = unsafe { ManuallyDrop::new(Self::from_owned_ptr(heap)) };
        func(&heap)
    }

    /// Get the [`MiLocalHeap`] for the current thread.
    #[inline]
    #[track_caller]
    pub fn local_heap(&self) -> MiLocalHeap<'_> {
        // SAFETY: We know our own pointer is valid
        let local_heap = unsafe { sys::mi_heap_theap(self.ptr.as_ptr()) };
        // Verify non-null with an unconditional runtime check (even in release-mode)
        // TODO: This should be safe to remove, as the docs now guarantee a non-null result (PR #1483),
        // It is okay to keep the check for now as it is relatively cheap in comparison to allocation
        assert!(!local_heap.is_null(), "result `mi_heap_theap` is null");
        // SAFETY: Trust the result of mi_heap_theap to valid
        unsafe { MiLocalHeap::from_borrowed_ptr(local_heap) }
    }

    super::common::common_code!(@visit_blocks {
        /// Like [`Self::visit_blocks`], but for pages that have been abandoned.
        ///
        /// # Safety
        /// Same requirements as [`Self::visit_blocks`].
        ///
        /// [`Self::visit_blocks`]: crate::heap::MiOwnedHeap::visit_blocks
        #[inline]
        pub unsafe fn visit_abandoned_blocks(...) => mi_heap_visit_abandoned_blocks
    });
}
// SAFETY: The underlying type is thread-safe
unsafe impl Sync for MiSyncHeap {}
// SAFETY: The underlying type is thread-safe
unsafe impl Send for MiSyncHeap {}

super::common::common_code!(impl MiSyncHeap {
    type Ptr = *mut mi_heap_t;
    type Owned = MiSyncHeap;
    ffi_mod = sys;
    ffi_prefix = mi_heap;
    owned_meta = {};
});
