//! High-level bindings to the [mimalloc] allocator.
//!
//! **NOTE**: In most cases, you should use the [official bindings] in the `mimalloc` crate.
//! That crate used to be maintained in the by [@octavonce] in the [purpleprotocol/mimalloc_rust] repo,
//! but as of mimalloc v3.7.3, the crate is now maintained and directly by the upstream mimalloc project.
//! This obliviates most of the previous advantages of `mimalloc-rich`,
//! as the official `mimalloc` crate is now fully up to date and already has a "rich" API.
//! This means the main advantages of `mimalloc-rich` bindings to mimalloc v1/v2
//! and the option to use dynamic linking.
//! In most cases, you should be using mimalloc v3 and static linking anyways,
//! so make extra sure you have a good use case before using these bindings.
//!
//! [official bindings]: https://github.com/microsoft/mimalloc/tree/v3.7.2/contrib/rust
//! [@octavonce]: https://github.com/octavonce
//! [purpleprotocol/mimalloc_rust]: https://github.com/purpleprotocol/mimalloc_rust
//!
//! This crate supports mimalloc v1, v2, and v3.
//! In most cases, you should be using mimalloc v3 (the default).
//!
//! The crate includes raw bindings under the [`sys` module](sys),
//! which are dependent on the specific mimalloc version.
//!
//! ## Advanced Features
//! This crate offers a number of low-level features that are important for certain use cases.
//! These APIs are what makes this crate "rich" (though the `mimalloc` crate now offers many of these APIs as well).
//!
//! Almost all of this functionality is version specific, requiring a specific `force-mimalloc-v*` feature to be enabled.
//! Libraries built against this crate should prefer to use `force-mimalloc-v3` in almost all cases.
//! A future version of this crate will likely drop support for using advanced APIs with mimalloc v1/v2.
//!
//! [mimalloc]: https://github.com/microsoft/mimalloc
#![warn(missing_docs, future_incompatible)]
#![allow(clippy::inline_always, reason = "sometimes appropriate for low-level code")]
#![no_std]
#![cfg_attr(feature = "nightly-doc", feature(doc_cfg))]

use core::alloc::Layout;
use core::ffi::c_void;
use core::ptr::NonNull;

pub mod allocator;
#[cfg(any(
    feature = "force-mimalloc-v1",
    feature = "force-mimalloc-v2",
    feature = "force-mimalloc-v3",
))]
pub mod heap;
pub(crate) mod internal_alloc_api;
pub mod options;
pub mod subproc;

pub use self::allocator::MiMalloc;

/// Raw bindings to mimalloc.
pub extern crate mimalloc_rich_sys as sys;

/// Indicates that a memory allocation failed due to running out of memory.
///
/// This is more specific than a [`core::alloc::AllocError`],
/// which can also be caused by invalid input or internal allocator problems.
#[derive(Debug, Copy, Clone, thiserror::Error)]
#[error("Allocation Failed: Out of Memory")]
pub struct OutOfMemoryError;
impl OutOfMemoryError {
    #[inline(always)]
    pub(crate) fn if_null<T>(ptr: *mut T) -> Result<NonNull<T>, OutOfMemoryError> {
        match NonNull::new(ptr) {
            Some(ptr) => Ok(ptr),
            None => {
                #[cfg(has_hint_cold_path)]
                #[allow(clippy::incompatible_msrv, reason = "appropriately guarded")]
                core::hint::cold_path();
                Err(OutOfMemoryError)
            }
        }
    }
}

/// Allocate `size` bytes.
///
/// If called with size zero, this will return a new unique pointer.
/// Returns an [`OutOfMemoryError`] if out-of-memory.
///
/// ## Safety
/// This function is safe to call.
#[inline]
pub fn mi_malloc(size: usize) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Safe to invoke
    unsafe { OutOfMemoryError::if_null(sys::mi_malloc(size)) }
}

/// Allocate a block of memory with the specified size and alignment.
///
/// If called with size zero, this will return a unique pointer.
///
/// ## Safety
/// This function is always safe to call.
#[inline]
pub fn mi_malloc_aligned(layout: Layout) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Safe to invoke
    unsafe { OutOfMemoryError::if_null(sys::mi_malloc_aligned(layout.size(), layout.align())) }
}

/// Allocate a zero-initialized block of memory with the specified size and alignment.
///
/// If called with size zero, this will return a unique pointer.
///
/// ## Safety
/// This function is always safe to call.
#[inline]
pub fn mi_zalloc_aligned(layout: Layout) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Safe to invoke
    unsafe { OutOfMemoryError::if_null(sys::mi_zalloc_aligned(layout.size(), layout.align())) }
}

/// Re-allocate a block of memory with the specified size.
///
/// If the pointer `p` is null, this behaves the same as [`mi_malloc_aligned`].
/// If newsize is larger than the original size allocated for p,
/// the bytes after size are uninitialized.
///
/// Returns an [`OutOfMemoryError`] if out-of-memory.
/// If an error is returned, the original memory is not freed.
///
/// ## Safety
/// Pointer must be previously allocated memory or null.
#[inline]
pub unsafe fn mi_realloc(ptr: *mut c_void, new_size: usize) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Caller guarantees old pointer is valid
    unsafe { OutOfMemoryError::if_null(sys::mi_realloc(ptr, new_size)) }
}

/// Re-allocate a block of memory with the specified size and alignment.
///
/// If the pointer `p` is null, this behaves the same as [`mi_malloc_aligned`].
/// If newsize is larger than the original size allocated for p,
/// the bytes after size are uninitialized.
///
/// Returns an [`OutOfMemoryError`] if out-of-memory.
/// If an error is returned, the original memory is not freed.
///
/// ## Safety
/// Pointer must be previously allocated memory or null.
#[inline]
pub unsafe fn mi_realloc_aligned(ptr: *mut c_void, layout: Layout) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Caller guarantees old pointer is valid
    unsafe { OutOfMemoryError::if_null(sys::mi_realloc_aligned(ptr, layout.size(), layout.align())) }
}

/// Return the available bytes in a memory block.
///
/// Returns 0 if the pointer is null.
///
/// ## Safety
/// Pointer must be previously allocated memory or null.
#[inline]
pub unsafe fn mi_usable_size(ptr: *mut c_void) -> usize {
    // SAFETY: Caller guarantees pointer is valid.
    unsafe { sys::mi_usable_size(ptr) }
}

/// An error that occurs calling [`mi_expand`].
///
/// Triggered by failing to expand in-place,
/// which might happen even if there is otherwise sufficient memory to satisfy the request.
#[derive(Debug, thiserror::Error)]
#[error("Failed to expand allocation in-place")]
#[non_exhaustive]
pub struct ExpandError;

/// Try to re-allocate memory to `new_size` bytes in-place.
///
/// This supports expanding and shrinking memory.
///
/// Returns a pointer to the re-allocated memory of `new_size` bytes (always equal to `ptr`),
/// or [`ExpandError`] if either out of memory or if the memory could not be expanded in place.
///
/// If an error is returned, the pointer p is not freed.
/// Otherwise, the original pointer is returned as the reallocated result.
///
/// If `new_size` is larger than the original size allocated for p,
/// the bytes after the original size are uninitialized.
///
/// Since the original pointer is never moved,
/// this necessarily preserves the original alignment.
///
/// ## Safety
/// Pointer must be previously allocated memory or null.
#[inline]
pub unsafe fn mi_expand(ptr: *mut c_void, new_size: usize) -> Result<NonNull<c_void>, ExpandError> {
    // SAFETY: Caller guarantees validity
    NonNull::new(unsafe { sys::mi_expand(ptr, new_size) }).ok_or(ExpandError)
}

/// Re-allocate a zero-initialized block of memory with the specified size and alignment.
///
/// If the pointer `p` is null, this behaves the same as [`mi_zalloc_aligned`].
/// If an error is returned, the original memory is not freed.
///
/// *WARNING*: A zero-initialized re-allocations is only valid on memory
/// that was originally allocated with zero initialization too.
/// This means this function can not be used to implement [`core::alloc::Allocator::grow_zeroed`],
/// because that is well-defined to call even if the original memory was not zero-initialized.
/// Use the function [`mi_rezalloc_aligned_sized`] if that is desired (although that function is not
/// available on older versions of mimalloc).
///
/// ## Safety
/// The original pointer must be correctly allocated,
/// fulfilling the same requirements as [`mi_free`].
///
/// The documentation is unclear on the behavior when the original memory is not zero-initialized.
/// It might be undefined behavior.
#[inline]
pub unsafe fn mi_rezalloc_aligned(ptr: *mut c_void, layout: Layout) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Caller guarantees old pointer is valid and was originally zero-initialized
    unsafe { OutOfMemoryError::if_null(sys::mi_rezalloc_aligned(ptr, layout.size(), layout.align())) }
}

/// Re-allocate a zero-initialized block of memory with a fixed alignment,
/// changing the specified size from `old_size` to `new_layout.size()`.
///
/// Behaves very similarly to [`mi_rezalloc_aligned`],
/// but is well-defined even if the original memory was not zero-initialized.
/// This means it can be used to implement [`core::alloc::Allocator::grow_zeroed`].
///
/// Only present on mimalloc version v3.7.2 or newer.
///
/// ## Safety
/// The original pointer must be correctly allocated,
/// fulfilling the same requirements as [`mi_free`].
///
/// The `old_size` must be correct for zero-initialization to occur as expected.
#[inline]
#[cfg(mimalloc_has_rezalloc_sized)]
#[cfg_attr(feature = "nightly-doc", doc(cfg(mimalloc_has_rezalloc_sized)))]
pub unsafe fn mi_rezalloc_aligned_sized(
    ptr: *mut c_void,
    old_size: usize,
    new_layout: Layout,
) -> Result<NonNull<c_void>, OutOfMemoryError> {
    // SAFETY: Caller guarantees old pointer is valid and `old_size` is accurate
    unsafe {
        OutOfMemoryError::if_null(sys::mi_rezalloc_aligned_sized(
            ptr,
            old_size,
            new_layout.size(),
            new_layout.align(),
        ))
    }
}

/// Free the specified pointer, calling [`sys::mi_free`].
///
/// Does nothing if the pointer is NULL.
/// This can be used to free memory from any heap (`MiHeap`).
///
/// ## Safety
/// If non-null, the pointer must have been previously allocated through mimalloc.
/// Undefined behavior on double free.
#[inline(always)]
pub unsafe fn mi_free(ptr: *mut c_void) {
    // SAFETY: Guaranteed by the caller
    unsafe {
        sys::mi_free(ptr);
    }
}

/// Eagerly free memory.
///
/// Regular code should not have to call this function.
/// It can be beneficial in very narrow circumstances; in particular,
/// when a long running thread allocates a lot of blocks that are freed by other threads
/// it may improve resource usage by calling this every once in a while.
///
/// If force is true, this will aggressively return memory to the OS (can be expensive!)
///
/// ## Safety
/// This function is always safe to call.
#[inline]
pub fn mi_collect(force: bool) {
    // SAFETY: Safe to call
    unsafe { sys::mi_collect(force) }
}

/// Minor dependencies that are used only with specific feature flags.
///
/// Easier to make them unconditional than to configure them out.
mod _used_deps {
    extern crate cfg_if;
    extern crate pastey;
    extern crate static_assertions;
}
