//! Defines the [`MiLocalHeap`] type and associated functionality.
//!
//! This type is present on all mimalloc versions (v1, v2, and v3).

use core::marker::PhantomData;
use core::ptr::NonNull;

#[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
mod legacy;

#[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
pub use self::legacy::*;

/// Depending on the version, delegates to either `mi_theap_x` or `mi_heap_x`
#[allow(non_camel_case_types)]
mod theap {
    macro_rules! fallback_dispatch {
        ($($name:ident),+ $(,)?) => {
            cfg_if::cfg_if! {
                if #[cfg(any(mimalloc1, mimalloc2))] {
                    pastey::paste! {
                        $(pub use crate::sys::[<mi_heap_ $name>] as [<mi_theap_ $name>];)*
                    }
                } else if #[cfg(mimalloc3)] {
                    pastey::paste! {
                        $(pub use crate::sys::[<mi_theap_ $name>];)*
                    }
                } else {
                    compile_error!("Unknown mimalloc version");
                }
            }
        };
    }
    fallback_dispatch!(malloc_aligned, zalloc_aligned, collect);
    cfg_if::cfg_if! {
        if #[cfg(any(mimalloc1, mimalloc2))] {
            pub use sys::mi_heap_t as mi_theap_t;
        } else if #[cfg(mimalloc3)] {
            pub use sys::mi_theap_t;
            #[cfg(mimalloc_has_rezalloc_sized)]
            pub use sys::mi_theap_rezalloc_aligned_sized;
        } else {
            compile_error!("Unknown version");
        }
    }

    cfg_if::cfg_if! {
        if #[cfg(any(mimalloc1, mimalloc2))] {
            pub use crate::sys::{
                mi_heap_realloc_aligned as mi_theap_realloc_aligned,
                mi_heap_rezalloc_aligned as mi_theap_rezalloc_aligned,
            };
        } else if #[cfg(all(mimalloc3, mimalloc_has_pr1477))] {
            // This version of mimalloc has accepted PR mimalloc#1477.
            //
            // This means `theap_rezalloc_aligned` is available and we don't need
            // any sort of workaround
            pub use crate::sys::{
                mi_theap_realloc_aligned,
                mi_theap_rezalloc_aligned,
            };
        } else if #[cfg(all(mimalloc3, not(mimalloc_has_pr1477)))] {
            /// Perform a heap-local aligned reallocation.
            ///
            /// # Safety
            /// Same requirements as [`sys::mi_heap_realloc_aligned`],
            /// but with a thread-local heap instead of a first-class heap.
            ///
            /// ## Fallback
            /// This version of mimalloc has not accepted PR mimalloc#1477,
            /// meaning there is no native `mi_theap_realloc_aligned` method.
            ///
            /// This function emulates that functionality by always copying + freeing when the size needs to grow.
            ///
            /// While [`sys::mi_heap_of`] could be a nice replacement,
            /// we cannot use it as it is unclear if mixing heaps is allowed (issue [mimalloc#1537]).
            /// The use of [`sys::mi_usable_size`] should work well enough here.
            ///
            /// Previously we stored the owning heap and called `mi_heap_realloc_aligned.
            /// This was changed in change yomrppsr to simplify the implementation
            /// and allow exposing the [`super::MiLocalHeap::from_borrowed_ptr`] function.
            ///
            /// [mimalloc#1537]: https://github.com/microsoft/mimalloc/issues/1537
            pub unsafe fn mi_theap_realloc_aligned(
                theap: *mut mi_theap_t,
                p: *mut core::ffi::c_void,
                newsize: usize,
                alignment: usize,
            ) -> *mut core::ffi::c_void {
                // SAFETY: Caller guarantees that theap is valid
                unsafe {
                    mi_theap_realloc_fallback(
                        sys::mi_theap_malloc_aligned,
                        theap,
                        p,
                        newsize,
                        alignment
                    )
                }
            }
            /// Same as [`mi_theap_realloc_aligned`], but for zero-initialization.
            pub unsafe fn mi_theap_rezalloc_aligned(
                theap: *mut mi_theap_t,
                p: *mut core::ffi::c_void,
                newsize: usize,
                alignment: usize,
            ) -> *mut core::ffi::c_void
            {
                // SAFETY: Caller guarantees that theap is valid
                unsafe {
                    mi_theap_realloc_fallback(
                        sys::mi_theap_zalloc_aligned,
                        theap,
                        p,
                        newsize,
                        alignment
                    )
                }
            }
            /// Implementation of [`mi_theap_realloc_aligned`].
            ///
            /// # Safety
            /// The theap must be valid and the allocation function should behave as expected.
            #[inline(always)]
            unsafe fn mi_theap_realloc_fallback(
                alloc_func: unsafe extern "C" fn(*mut mi_theap_t, newsize: usize, alignment: usize) -> *mut core::ffi::c_void,
                theap: *mut mi_theap_t,
                p: *mut core::ffi::c_void,
                newsize: usize,
                alignment: usize,
            ) -> *mut core::ffi::c_void {
                if p.is_null() {
                    // SAFETY: Caller guarantees that the heap is valid
                    unsafe {
                        return alloc_func(theap, newsize, alignment);
                    }
                }
                // SAFETY: We know pointer is allocated from mimalloc,
                // so we can call usable_size on it
                let original_usable_size = unsafe { sys::mi_usable_size(p) };
                if newsize < (original_usable_size / 2) || newsize > original_usable_size || p.addr() % alignment != 0 {
                    // want to/need to reallocate
                    // SAFETY: Know the theap pointer is valid
                    let new_memory = unsafe { alloc_func(theap, newsize, alignment) };
                    if new_memory.is_null() {
                        // docs say we don't free in this case
                        return core::ptr::null_mut();
                    }
                    // SAFETY: we trust usable_size, and it's fine to copy uninitialized memory
                    unsafe {
                        new_memory.copy_from_nonoverlapping(
                            p,
                            original_usable_size.min(newsize)
                        );
                    }
                    // SAFETY: Caller guarantees pointer is valid
                    unsafe { crate::mi_free(p) }

                    new_memory
                } else {
                    // original allocation is fine, so return it
                    p
                }
            }
        } else {
            compile_error!("Unknown version");
        }
    }
}

/// The native type of thread-local heaps.
///
/// On v2 this is an alias for [`sys::mi_heap_t`].
/// On v3, it is an alias for [`sys::mi_theap_t`].
#[expect(non_camel_case_types, reason = "mirrors C naming")]
pub type mi_theap_t = self::theap::mi_theap_t;

/// A thread-local heap (or "theap" in mimalloc v3 terminology).
///
/// In mimalloc v2 this is owned and the lifetime always 'static.
/// In mimalloc v3 this is bound to a particular [`crate::heap::MiSyncHeap`].
///
/// In mimalloc v3, there is a special "empty theap" in which allocation always fails.
/// In the future we may decide that this is not a valid [`MiLocalHeap`],
/// but for now it is a possibility.
///
/// # Thread Safety
/// The heap is not thread safe to allocate from another thread, so is `!Sync`.
/// Memory allocated from a heap can be freed from any thread using [`crate::mi_free`].
/// It is unclear if the destructor can be called from another thread, so the type is `!Send`.
pub struct MiLocalHeap<'a> {
    marker: PhantomData<&'a ()>,
    ptr: NonNull<mi_theap_t>,
}
/// On mimalloc v3 this is a borrowed reference,
/// meaning it can be freely and cheaply duplicated.
///
/// The [`Copy`] trait is not implemented for better compatibility with v1/v2,
/// where the heap is [owned](crate::heap::MiOwnedHeap)
/// and duplication is not possible.
#[cfg(feature = "force-mimalloc-v3")]
impl Clone for MiLocalHeap<'_> {
    #[inline]
    fn clone(&self) -> Self {
        MiLocalHeap {
            marker: self.marker,
            ptr: self.ptr,
        }
    }
}
impl MiLocalHeap<'_> {
    /// Create a [`MiLocalHeap`] from a borrowed pointer to a thread-local heap.
    ///
    /// On mimalloc v3, thread-local heaps are not owned,
    /// so there is never any destructor to run.
    ///
    /// # Safety
    /// The pointer must point to a valid thread-local heap.
    ///
    /// The resulting heap must not outlive the owning [`crate::heap::MiSyncHeap`],
    /// so the lifetime must be correctly bounded.
    /// This type must be restricted to the corresponding thread (it is `!Send`).
    #[inline]
    #[cfg(feature = "force-mimalloc-v3")]
    pub unsafe fn from_borrowed_ptr(theap: *mut mi_theap_t) -> Self {
        MiLocalHeap {
            marker: PhantomData,
            // SAFETY: Caller guarantees pointer is valid and non-null
            ptr: unsafe { NonNull::new_unchecked(theap) },
        }
    }

    /// Get a temporary reference to the [`MiSyncHeap`] heap that owns this heap.
    ///
    /// Since this doesn't acquire ownership of the heap,
    /// it must be executed inside a closure.
    ///
    /// Requires mimalloc v3.7.2 or newer.
    ///
    /// # Panics
    /// This will panic if the owning heap is null.
    /// The mimalloc docs say this can happen if this is the special empty theap.
    /// As a result, the null-check is enabled even in release mode.
    ///
    /// [`MiSyncHeap`]: crate::heap::MiSyncHeap
    #[cfg(all(feature = "force-mimalloc-v3", mimalloc_has_theap_get_heap))]
    #[cfg_attr(
        feature = "nightly-doc",
        doc(cfg(all(feature = "force-mimalloc-v3", mimalloc_has_theap_get_heap)))
    )]
    #[inline]
    #[track_caller]
    pub fn with_owning_heap<R>(&self, func: impl FnOnce(&crate::heap::MiSyncHeap) -> R) -> R {
        use crate::heap::MiHeap;
        let theap = self.as_ptr();
        // SAFETY: We know this theap is valid
        let owning_heap = unsafe { crate::sys::mi_theap_get_heap(theap) };
        // The docs say this can happen
        // The check should be relatively cheap in comparison to an allocation
        assert!(!owning_heap.is_null(), "result of `mi_theap_get_heap` is null");
        // SAFETY: We trust the result of mi_theap_get_heap
        unsafe { crate::heap::MiSyncHeap::with_borrowed_ptr(owning_heap, func) }
    }
}
impl MiLocalHeap<'static> {
    /// Convert an owned pointer to a heap into a [`MiLocalHeap`] wrapper.
    ///
    /// The heap will be [deleted](Self::delete) when [`Drop`] is called.
    ///
    /// This function is not available on v3,
    /// as heaps on that version are never owned.
    ///
    /// # Safety
    /// The pointer must represent a valid heap
    /// that the caller has ownership of
    /// and the heap must be valid for use on this thread.
    #[inline]
    #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
    #[cfg_attr(
        feature = "nightly-doc",
        doc(cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2")))
    )]
    pub unsafe fn from_owned_ptr(theap: *mut mi_theap_t) -> Self {
        MiLocalHeap {
            marker: PhantomData,
            // SAFETY: Caller guarantees pointer is valid and not null
            ptr: unsafe { NonNull::new_unchecked(theap) },
        }
    }

    /// Using a borrowed pointer to the heap, execute the specified closure.
    ///
    /// This function is not available on mimalloc v3.
    /// Instead, use the `from_borrowed_ptr` method.
    ///
    /// # Safety
    /// The pointer must represent a valid heap,
    /// valid for the duration of the closure.
    #[inline]
    #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
    pub unsafe fn with_borrowed_ptr<R>(theap: *mut mi_theap_t, func: impl FnOnce(&MiLocalHeap) -> R) -> R {
        use core::mem::ManuallyDrop;
        // SAFETY: The caller guarantees the validity of the pointer.
        // The ManuallyDrop ensures that the destructor is not executed,
        // and the callback only receives a & reference so cannot do anything bad
        let heap = unsafe { ManuallyDrop::new(Self::from_owned_ptr(theap)) };
        func(&heap)
    }
}
super::common::common_code!(impl MiLocalHeap<'_> {
    type Ptr = *mut mi_theap_t;
    type Owned = MiLocalHeap<'static>;
    ffi_mod = theap;
    ffi_prefix = mi_theap;
    owned_meta = {
        #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
        #[cfg_attr(feature = "nightly-doc", doc(cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))))]
    };
});
static_assertions::assert_not_impl_any!(MiLocalHeap<'static>: Send, Sync);
