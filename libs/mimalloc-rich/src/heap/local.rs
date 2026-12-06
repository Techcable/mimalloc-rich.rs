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
            /// All heaps are thread-local,
            /// so an "owning heap" is not a meaningful concept.
            ///
            /// In this case, there is no need for PR#1477 in the first place
            #[derive(Copy, Clone)]
            pub struct MaybeOwningHeap;
            /// We just use the regular heap pointer for `theap_rezalloc_aligned`
            pub type RezallocAlignedHeapPtr = *mut sys::mi_heap_t;
        } else if #[cfg(all(mimalloc3, mimalloc_has_pr1477))] {
            pub use crate::sys::{
                mi_theap_realloc_aligned,
                mi_theap_rezalloc_aligned,
            };
            /// This version of mimalloc has accepted PR mimalloc#1477.
            ///
            /// This means `theap_rezalloc_aligned` is available and we don't need
            /// to carry along an extra owning heap.
            #[derive(Copy, Clone)]
            pub struct MaybeOwningHeap;
            impl MaybeOwningHeap {
                #[inline]
                pub fn from_ptr(_ptr: core::ptr::NonNull<sys::mi_heap_t>) -> Self {
                    MaybeOwningHeap
                }
            }
            /// Use a regular theap pointer for `theap_rezalloc_aligned`
            pub type RezallocAlignedHeapPtr = *mut sys::mi_theap_t;
        } else if #[cfg(all(mimalloc3, not(mimalloc_has_pr1477)))] {
            /// This version of mimalloc has accepted PR mimalloc#1477,
            /// meaning there is no  `theap_rezalloc_aligned` method.
            ///
            /// As a workaround, we carry along the owning heap of every theap
            #[derive(Copy, Clone)]
            pub struct MaybeOwningHeap(core::ptr::NonNull<sys::mi_heap_t>);
            impl MaybeOwningHeap {
                #[inline]
                pub fn from_ptr(ptr: core::ptr::NonNull<sys::mi_heap_t>) -> Self {
                    MaybeOwningHeap(ptr)
                }
                #[inline]
                pub fn as_ptr(self) -> *mut sys::mi_heap_t {
                    self.0.as_ptr()
                }
            }
            /// Need to pass the owning heap instead of the theap
            /// as we are emulating the missing functions.
            pub type RezallocAlignedHeapPtr = *mut sys::mi_heap_t;
            /// Emulate `mi_theap_realloc_aligned` with `mi_heap_realloc_aligned`
            pub use crate::sys::{
                mi_heap_realloc_aligned as mi_theap_realloc_aligned,
                mi_heap_rezalloc_aligned as mi_theap_rezalloc_aligned,
            };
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

/// A thread-local heap.
///
/// In mimalloc v2 this is owned and the lifetime always 'static.
/// In mimalloc v3 this is bound to a particular [`crate::heap::MiSyncHeap`].
///
/// # Thread Safety
/// The heap is not thread safe to allocate from another thread, so is `!Sync`.
/// Memory allocated from a heap can be freed from any thread using [`crate::mi_free`].
/// It is unclear if the destructor can be called from another thread, so the type is `!Send`.
pub struct MiLocalHeap<'a> {
    marker: PhantomData<&'a ()>,
    ptr: NonNull<mi_theap_t>,
    /// Workaround for versions of mimalloc v3 without mimalloc#1477.
    ///
    /// On mimalloc versions before 3.0 or since 3.7, it is `()`.
    /// Otherwise, it is a `sys::mi_heap_t` pointer.
    #[allow(unused)]
    owning_heap: theap::MaybeOwningHeap,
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
            owning_heap: self.owning_heap,
        }
    }
}
impl MiLocalHeap<'_> {
    #[inline]
    #[cfg(feature = "force-mimalloc-v3")]
    pub(crate) unsafe fn from_raw_parts(theap: NonNull<mi_theap_t>, heap: NonNull<sys::mi_heap_t>) -> Self {
        MiLocalHeap {
            marker: PhantomData,
            ptr: theap,
            owning_heap: theap::MaybeOwningHeap::from_ptr(heap),
        }
    }

    // TODO: Add this once v3 stops needing the PR mimalloc#1477 workaround
    #[cfg(any())]
    pub fn from_borrowed_ptr(theap: *mut mi_theap_t) -> Self {
        todo!()
    }

    /// Get the pointer passed to `mi_theap_rezalloc_aligned`.
    ///
    /// Needed to workaround absence of mimalloc#1477 on old versions.
    #[inline]
    fn as_rezalloc_aligned_ptr(&self) -> theap::RezallocAlignedHeapPtr {
        cfg_if::cfg_if! {
            if #[cfg(any(mimalloc1, mimalloc2))] {
                use crate::heap::MiHeap;
                // in v1 & v2, heap = theap
                self.as_ptr()
            } else if #[cfg(all(mimalloc3, mimalloc_has_pr1477))] {
                self.ptr.as_ptr()
            } else if #[cfg(all(mimalloc3, not(mimalloc_has_pr1477)))] {
                self.owning_heap.as_ptr()
            } else {
                compile_error!("unknown version")
            }
        }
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
            owning_heap: theap::MaybeOwningHeap,
        }
    }

    /// Using a borrowed pointer to the heap, execute the specified closure.
    ///
    /// This function is not currently available on v3 due to implementation limitations.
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
    realloc_aligned_ptr_method = as_rezalloc_aligned_ptr;
    owned_meta = {
        #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
        #[cfg_attr(feature = "nightly-doc", doc(cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))))]
    };
});
static_assertions::assert_not_impl_any!(MiLocalHeap<'static>: Send, Sync);
