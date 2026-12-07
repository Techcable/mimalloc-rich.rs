//! Tests for the high-level heap API.
//!
//! Tests for [`MiLocalHeap`] ownership only run on mimalloc v1/v2,
//! and tests for [`MiSyncHeap`] only run on mimalloc v3.

#![cfg(any(
    feature = "force-mimalloc-v1",
    feature = "force-mimalloc-v2",
    feature = "force-mimalloc-v3"
))]

use core::alloc::Layout;
use core::ffi::c_void;
use core::ops::ControlFlow;
use core::ptr::NonNull;

use mimalloc_rich::heap::{MiHeap, MiOwnedHeap};
use mimalloc_rich::sys;

/// Allocate a block of `len` bytes from the heap and fill it with `fill`.
fn alloc_filled<H: MiHeap>(heap: &H, len: usize, fill: u8) -> NonNull<u8> {
    let layout = Layout::from_size_align(len, 16).unwrap();
    let ptr = heap.malloc_aligned(layout).expect("allocation failed").cast::<u8>();
    assert_eq!(ptr.as_ptr().addr() % 16, 0, "misaligned");
    // SAFETY: Just allocated `len` bytes
    unsafe { ptr.as_ptr().write_bytes(fill, len) };
    ptr
}

/// Check that the block at `ptr` has `len` bytes equal to `fill`.
///
/// # Safety
/// The pointer must be valid for reads of `len` bytes.
unsafe fn assert_filled(ptr: NonNull<u8>, len: usize, fill: u8) {
    // SAFETY: Guaranteed by caller
    let bytes = unsafe { core::slice::from_raw_parts(ptr.as_ptr(), len) };
    assert!(bytes.iter().all(|&b| b == fill), "memory was corrupted: {bytes:?}");
}

/// Exercise all the allocation methods of [`MiHeap`].
fn check_alloc_methods<H: MiHeap>(heap: &H) {
    // malloc + realloc preserves contents & alignment
    let ptr = alloc_filled(heap, 32, 0xAB);
    let big = Layout::from_size_align(4096, 256).unwrap();
    // SAFETY: Pointer was allocated from this heap
    let ptr = unsafe { heap.realloc_aligned(ptr.as_ptr().cast(), big) }
        .expect("realloc failed")
        .cast::<u8>();
    assert_eq!(ptr.as_ptr().addr() % 256, 0, "misaligned");
    // SAFETY: First 32 bytes are preserved by realloc
    unsafe { assert_filled(ptr, 32, 0xAB) };
    // SAFETY: Allocated from mimalloc
    unsafe { heap.free(ptr.as_ptr().cast()) };

    // zalloc + rezalloc keeps everything zeroed
    let small = Layout::from_size_align(64, 32).unwrap();
    let ptr = heap.zalloc_aligned(small).expect("zalloc failed").cast::<u8>();
    assert_eq!(ptr.as_ptr().addr() % 32, 0, "misaligned");
    // SAFETY: Just allocated
    unsafe { assert_filled(ptr, 64, 0) };
    let bigger = Layout::from_size_align(8192, 32).unwrap();
    // SAFETY: Allocated from this heap with zero-initialization
    let ptr = unsafe { heap.rezalloc_aligned(ptr.as_ptr().cast(), bigger) }
        .expect("rezalloc failed")
        .cast::<u8>();
    // SAFETY: rezalloc zero-initializes the new bytes
    unsafe { assert_filled(ptr, 8192, 0) };
    // SAFETY: Allocated from mimalloc
    unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };

    heap.collect(false);
    heap.collect(true);
}

/// Allocate from a heap, delete it, then check the allocation is still usable.
fn check_delete_preserves_memory<H: MiOwnedHeap>(heap: H, delete: impl FnOnce(H)) {
    let ptr = alloc_filled(&heap, 1024, 0x5A);
    delete(heap);
    // On v1/v2, deleting a heap transfers its blocks to the backing heap,
    // while destroying it would free the pages.
    // Reading freed memory often still "works", so this catches a destroy reliably.
    // NOTE: Debug builds of v2 enable MI_GUARDED, where mi_heap_destroy behaves like
    // mi_heap_delete, so this only detects a destroy in release builds.
    #[cfg(any(mimalloc1, mimalloc2))]
    {
        use mimalloc_rich::sys;
        // SAFETY: Always safe to call
        let backing = unsafe { sys::mi_heap_get_backing() };
        // SAFETY: Backing heap is valid, block was allocated by mimalloc
        let owned = unsafe { sys::mi_heap_contains_block(backing, ptr.as_ptr().cast()) };
        assert!(owned, "block not transferred to backing heap (was the heap destroyed?)");
    }
    // SAFETY: Deleting a heap must preserve its allocations
    unsafe { assert_filled(ptr, 1024, 0x5A) };
    // SAFETY: Memory still allocated
    unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
}

/// Visit the blocks of a heap, checking that every block allocated by `alloc` is found.
///
/// Also checks that returning [`ControlFlow::Break`] stops visiting early.
fn check_visit_blocks<H: MiOwnedHeap>(heap: &H, mut alloc: impl FnMut(usize, u8) -> NonNull<u8>) {
    const COUNT: usize = 5;
    const SIZE: usize = 48;
    let ptrs: [NonNull<u8>; COUNT] = core::array::from_fn(|i| alloc(SIZE, u8::try_from(i).unwrap()));
    let mut found = 0usize;
    let mut areas = 0usize;
    // SAFETY: Does not mutate the heap or its memory
    let res = unsafe {
        heap.visit_blocks(true, &mut |_heap, _area, block: *mut c_void, size| {
            if block.is_null() {
                areas += 1;
            } else if ptrs.iter().any(|p| p.as_ptr().cast() == block) {
                assert!(size >= SIZE);
                found += 1;
            }
            ControlFlow::Continue(())
        })
    };
    assert_eq!(res, ControlFlow::Continue(()));
    assert_eq!(found, COUNT);
    assert!(areas > 0, "never visited an area");

    // Without visit_all_blocks, only areas are visited
    // SAFETY: Does not mutate the heap or its memory
    let res = unsafe {
        heap.visit_blocks(false, &mut |_heap, _area, block: *mut c_void, _size| {
            assert!(block.is_null(), "visited a block with visit_all_blocks=false");
            ControlFlow::Continue(())
        })
    };
    assert_eq!(res, ControlFlow::Continue(()));

    // Breaking stops early
    let mut calls = 0usize;
    // SAFETY: Does not mutate the heap or its memory
    let res = unsafe {
        heap.visit_blocks(true, &mut |_heap: *const sys::mi_heap_t, _area, _block, _size| {
            calls += 1;
            ControlFlow::Break(())
        })
    };
    assert_eq!(res, ControlFlow::Break(()));
    assert_eq!(calls, 1);

    for ptr in ptrs {
        // SAFETY: Allocated from mimalloc and still valid
        unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
    }
}

#[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
mod local {
    use mimalloc_rich::heap::local::HeapTag;
    use mimalloc_rich::heap::{MiLocalHeap, MiOwnedHeap};

    use super::*;

    #[test]
    fn alloc_methods() {
        let heap = MiLocalHeap::new().unwrap();
        check_alloc_methods(&heap);
    }

    #[test]
    fn drop_preserves_memory() {
        check_delete_preserves_memory(MiLocalHeap::new().unwrap(), drop);
    }

    #[test]
    fn delete_preserves_memory() {
        check_delete_preserves_memory(MiLocalHeap::new().unwrap(), MiOwnedHeap::delete);
    }

    #[test]
    fn builder_destroy() {
        let heap = MiLocalHeap::builder()
            .allow_destroy(true)
            // NOTE: Non-default tags abort on mimalloc v2 debug builds
            // when the heap is dropped/destroyed with live allocations:
            // "page with tag 1 cannot be reclaimed by a heap with the same tag"
            .heap_tag(HeapTag::DEFAULT)
            .build()
            .unwrap();
        let _ = alloc_filled(&heap, 128, 1);
        let _ = alloc_filled(&heap, 128, 2);
        // SAFETY: Allocations are never used again
        unsafe { heap.destroy() };
    }

    #[test]
    fn visit_blocks() {
        let heap = MiLocalHeap::new().unwrap();
        check_visit_blocks(&heap, |size, fill| alloc_filled(&heap, size, fill));
    }
}

#[cfg(feature = "force-mimalloc-v3")]
mod sync {
    use mimalloc_rich::heap::{MiOwnedHeap, MiSyncHeap};

    use super::*;

    #[test]
    fn alloc_methods() {
        let heap = MiSyncHeap::new().unwrap();
        check_alloc_methods(&heap);
    }

    #[test]
    fn local_alloc_methods() {
        let heap = MiSyncHeap::new().unwrap();
        check_alloc_methods(&heap.local_heap());
        let local = heap.local_heap();
        check_alloc_methods(&local.clone());
    }

    #[test]
    fn drop_preserves_memory() {
        check_delete_preserves_memory(MiSyncHeap::new().unwrap(), drop);
    }

    #[test]
    fn delete_preserves_memory() {
        check_delete_preserves_memory(MiSyncHeap::new().unwrap(), MiOwnedHeap::delete);
    }

    #[test]
    fn local_alloc_survives_delete() {
        let heap = MiSyncHeap::new().unwrap();
        let ptr = alloc_filled(&heap.local_heap(), 256, 0x77);
        heap.delete();
        // SAFETY: Deleting a heap must preserve its allocations
        unsafe { assert_filled(ptr, 256, 0x77) };
        // SAFETY: Memory still allocated
        unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
    }

    #[test]
    fn destroy() {
        let heap = MiSyncHeap::new().unwrap();
        let _ = alloc_filled(&heap, 128, 1);
        let _ = alloc_filled(&heap.local_heap(), 128, 2);
        // SAFETY: Allocations are never used again
        unsafe { heap.destroy() };
    }

    #[test]
    fn multithreaded() {
        const THREADS: usize = 4;
        let heap = MiSyncHeap::new().unwrap();
        let ptrs = std::thread::scope(|s| {
            let handles: Vec<_> = (0..THREADS)
                .map(|i| {
                    let heap = &heap;
                    s.spawn(move || {
                        let a = alloc_filled(heap, 512, u8::try_from(i).unwrap());
                        let b = alloc_filled(&heap.local_heap(), 512, u8::try_from(i).unwrap());
                        // raw pointers are not Send
                        [a.as_ptr() as usize, b.as_ptr() as usize]
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
        });
        drop(heap);
        for (i, pair) in ptrs.into_iter().enumerate() {
            for addr in pair {
                let ptr = NonNull::new(addr as *mut u8).unwrap();
                // SAFETY: Allocated above and preserved by delete
                unsafe { assert_filled(ptr, 512, u8::try_from(i).unwrap()) };
                // SAFETY: Free from a different thread is allowed
                unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
            }
        }
    }

    #[test]
    fn visit_blocks() {
        let heap = MiSyncHeap::new().unwrap();
        check_visit_blocks(&heap, |size, fill| alloc_filled(&heap, size, fill));
    }

    #[test]
    fn visit_blocks_local() {
        let heap = MiSyncHeap::new().unwrap();
        check_visit_blocks(&heap, |size, fill| alloc_filled(&heap.local_heap(), size, fill));
    }

    /// Blocks owned by a live thread are not abandoned.
    #[test]
    fn visit_abandoned_blocks_skips_live() {
        let heap = MiSyncHeap::new().unwrap();
        let ptr = alloc_filled(&heap.local_heap(), 64, 0x33);
        let mut found = false;
        // SAFETY: Does not mutate the heap or its memory
        let res = unsafe {
            heap.visit_abandoned_blocks(true, &mut |_heap, _area, block: *mut c_void, _size| {
                found |= block == ptr.as_ptr().cast();
                ControlFlow::Continue(())
            })
        };
        assert_eq!(res, ControlFlow::Continue(()));
        assert!(!found, "live block visited as abandoned");
        // SAFETY: Allocated from mimalloc
        unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
    }

    /// Blocks allocated by a thread that has exited are abandoned,
    /// and should be found by both visit functions.
    #[test]
    fn visit_abandoned_blocks() {
        const COUNT: usize = 5;
        const SIZE: usize = 64;
        let heap = MiSyncHeap::new().unwrap();
        let addrs: Vec<usize> = std::thread::scope(|s| {
            s.spawn(|| {
                (0..COUNT)
                    .map(|i| alloc_filled(&heap.local_heap(), SIZE, u8::try_from(i).unwrap()).as_ptr() as usize)
                    .collect()
            })
            .join()
            .unwrap()
        });

        let check = |abandoned: bool| {
            let mut found = 0usize;
            let mut visitor = |_heap, _area: &sys::mi_heap_area_t, block: *mut c_void, size| {
                if addrs.contains(&(block as usize)) {
                    assert!(size >= SIZE);
                    found += 1;
                }
                ControlFlow::Continue(())
            };
            let res = if abandoned {
                // SAFETY: Does not mutate the heap or its memory,
                // and no other threads are using the heap
                unsafe { heap.visit_abandoned_blocks(true, &mut visitor) }
            } else {
                // SAFETY: Same as above
                unsafe { heap.visit_blocks(true, &mut visitor) }
            };
            assert_eq!(res, ControlFlow::Continue(()));
            assert_eq!(found, COUNT, "abandoned={abandoned}");
        };
        check(true);
        check(false);

        for (i, addr) in addrs.into_iter().enumerate() {
            let ptr = NonNull::new(addr as *mut u8).unwrap();
            // SAFETY: Allocated above and still valid
            unsafe { assert_filled(ptr, SIZE, u8::try_from(i).unwrap()) };
            // SAFETY: Allocated from mimalloc
            unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
        }
    }
}

/// Edge cases of [`MiHeap::realloc_aligned`] and [`MiHeap::rezalloc_aligned`]
/// on a [`MiLocalHeap`](mimalloc_rich::heap::MiLocalHeap).
///
/// These tests were written by an LLM and might be slop.
///
/// On mimalloc v3 before 3.7 (without PR mimalloc#1477),
/// these exercise the emulated `mi_theap_realloc_aligned` fallback.
/// Every other version calls into mimalloc directly,
/// and the tests should pass there too,
/// so the fallback is checked against mimalloc's own behavior.
///
/// Whether a block is reused in place is an implementation detail
/// that differs between mimalloc versions,
/// so it is only asserted when the contract forces a move
/// (growing past the usable size, or increasing the alignment of a misaligned block).
/// Whenever the block moves, the old one must be freed.
mod realloc_slop {
    use mimalloc_rich::heap::{MiLocalHeap, MiOwnedHeap};

    use super::*;

    /// The heap that owns the [`MiLocalHeap`] under test.
    #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
    type OwnerHeap = MiLocalHeap<'static>;
    /// The heap that owns the [`MiLocalHeap`] under test.
    #[cfg(feature = "force-mimalloc-v3")]
    type OwnerHeap = mimalloc_rich::heap::MiSyncHeap;

    /// Run `func` with a fresh local heap and the heap that owns it.
    ///
    /// On v1/v2 these are the same heap.
    fn with_local_heap(func: impl FnOnce(&OwnerHeap, &MiLocalHeap<'_>)) {
        let owner = OwnerHeap::new().unwrap();
        #[cfg(any(feature = "force-mimalloc-v1", feature = "force-mimalloc-v2"))]
        func(&owner, &owner);
        #[cfg(feature = "force-mimalloc-v3")]
        func(&owner, &owner.local_heap());
    }

    /// Check whether `ptr` is a live block of `owner`.
    fn is_live_block(owner: &OwnerHeap, ptr: NonNull<u8>) -> bool {
        let mut found = false;
        // SAFETY: Does not mutate the heap or its memory
        let res = unsafe {
            owner.visit_blocks(true, &mut |_heap, _area, block: *mut c_void, _size| {
                found |= block == ptr.as_ptr().cast();
                ControlFlow::Continue(())
            })
        };
        assert_eq!(res, ControlFlow::Continue(()));
        found
    }

    /// If the reallocation moved the block, check that the old one was freed.
    fn assert_old_freed(owner: &OwnerHeap, old: NonNull<u8>, new: NonNull<u8>) {
        if old != new {
            assert!(!is_live_block(owner, old), "old block leaked");
        }
    }

    /// Check that the `len` bytes at `offset` into the block are equal to `fill`.
    ///
    /// # Safety
    /// The pointer must be valid for reads of `offset + len` bytes.
    unsafe fn assert_filled_at(ptr: NonNull<u8>, offset: usize, len: usize, fill: u8) {
        // SAFETY: Guaranteed by caller
        let ptr = unsafe { ptr.add(offset) };
        // SAFETY: Guaranteed by caller
        unsafe { assert_filled(ptr, len, fill) }
    }

    fn usable_size(ptr: NonNull<u8>) -> usize {
        // SAFETY: Only called on live blocks allocated by mimalloc
        unsafe { mimalloc_rich::mi_usable_size(ptr.as_ptr().cast()) }
    }

    fn layout(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    /// Reallocate `ptr`, checking the alignment of the result.
    ///
    /// # Safety
    /// Same as [`MiHeap::realloc_aligned`] (or [`MiHeap::rezalloc_aligned`] if `zero` is set).
    unsafe fn realloc(heap: &MiLocalHeap<'_>, ptr: *mut u8, layout: Layout, zero: bool) -> NonNull<u8> {
        let res = if zero {
            // SAFETY: Guaranteed by caller
            unsafe { heap.rezalloc_aligned(ptr.cast(), layout) }
        } else {
            // SAFETY: Guaranteed by caller
            unsafe { heap.realloc_aligned(ptr.cast(), layout) }
        };
        let new_ptr = res.expect("realloc failed").cast::<u8>();
        assert_eq!(new_ptr.as_ptr().addr() % layout.align(), 0, "misaligned");
        assert!(usable_size(new_ptr) >= layout.size(), "block too small");
        new_ptr
    }

    /// Allocate a zeroed block of `len` bytes and fill its first `fill_len` bytes with `fill`.
    fn zalloc_filled(heap: &MiLocalHeap<'_>, len: usize, fill_len: usize, fill: u8) -> NonNull<u8> {
        assert!(fill_len <= len);
        let ptr = heap
            .zalloc_aligned(layout(len, 16))
            .expect("zalloc failed")
            .cast::<u8>();
        // SAFETY: zalloc zeroes the whole usable size
        unsafe { assert_filled(ptr, usable_size(ptr), 0) };
        // SAFETY: Just allocated `len >= fill_len` bytes
        unsafe { ptr.as_ptr().write_bytes(fill, fill_len) };
        ptr
    }

    /// Allocate a block with `alloc` that is *not* aligned to `align`,
    /// so a reallocation with that alignment cannot be done in place.
    fn alloc_misaligned(align: usize, mut alloc: impl FnMut() -> NonNull<u8>) -> NonNull<u8> {
        let mut rejected = Vec::new();
        let ptr = loop {
            let ptr = alloc();
            if ptr.as_ptr().addr() % align != 0 {
                break ptr;
            }
            rejected.push(ptr);
        };
        for p in rejected {
            // SAFETY: Allocated from mimalloc and never used again
            unsafe { mimalloc_rich::mi_free(p.as_ptr().cast()) };
        }
        ptr
    }

    fn free(ptr: NonNull<u8>) {
        // SAFETY: Only called on live blocks allocated by mimalloc
        unsafe { mimalloc_rich::mi_free(ptr.as_ptr().cast()) };
    }

    #[test]
    fn realloc_null_allocates() {
        with_local_heap(|_owner, heap| {
            // SAFETY: Null is always allowed
            let ptr = unsafe { realloc(heap, core::ptr::null_mut(), layout(100, 64), false) };
            // SAFETY: Allocated with at least 100 bytes
            unsafe { ptr.as_ptr().write_bytes(0xEE, 100) };
            // SAFETY: Just initialized 100 bytes
            unsafe { assert_filled(ptr, 100, 0xEE) };
            free(ptr);
        });
    }

    #[test]
    fn rezalloc_null_allocates_zeroed() {
        with_local_heap(|_owner, heap| {
            // SAFETY: Null is always allowed
            let ptr = unsafe { realloc(heap, core::ptr::null_mut(), layout(100, 64), true) };
            // SAFETY: Allocated with at least 100 bytes
            unsafe { assert_filled(ptr, 100, 0) };
            free(ptr);
        });
    }

    /// Growing past the usable size copies to a new block and frees the old one.
    #[test]
    fn grow_copies_and_frees() {
        with_local_heap(|owner, heap| {
            let ptr = alloc_filled(heap, 64, 0x11);
            assert!(is_live_block(owner, ptr));
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(64 * 1024, 16), false) };
            assert_ne!(new_ptr, ptr, "grew in place past the usable size");
            // SAFETY: First 64 bytes are preserved
            unsafe { assert_filled(new_ptr, 64, 0x11) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Growing within the usable size (the fallback reuses the block).
    #[test]
    fn grow_within_usable_size() {
        with_local_heap(|owner, heap| {
            let ptr = alloc_filled(heap, 100, 0x22);
            let usable = usable_size(ptr);
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(usable, 16), false) };
            // SAFETY: First 100 bytes are preserved
            unsafe { assert_filled(new_ptr, 100, 0x22) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Shrinking by less than half (the fallback reuses the block).
    #[test]
    fn shrink_slightly() {
        with_local_heap(|owner, heap| {
            let ptr = alloc_filled(heap, 1000, 0x33);
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(900, 16), false) };
            // SAFETY: First 900 bytes are preserved
            unsafe { assert_filled(new_ptr, 900, 0x33) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Shrinking below half the usable size (the fallback moves to a smaller block).
    #[test]
    fn shrink_below_half() {
        with_local_heap(|owner, heap| {
            let ptr = alloc_filled(heap, 4096, 0x44);
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(100, 16), false) };
            // SAFETY: First 100 bytes are preserved
            unsafe { assert_filled(new_ptr, 100, 0x44) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Shrinking a block that already satisfies a large alignment
    /// (the fallback reuses the block).
    #[test]
    fn shrink_with_sufficient_alignment() {
        with_local_heap(|owner, heap| {
            let ptr = heap.malloc_aligned(layout(1000, 256)).unwrap().cast::<u8>();
            // SAFETY: Just allocated 1000 bytes
            unsafe { ptr.as_ptr().write_bytes(0x55, 1000) };
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(900, 256), false) };
            // SAFETY: First 900 bytes are preserved
            unsafe { assert_filled(new_ptr, 900, 0x55) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Increasing the alignment without changing the size must move a misaligned block.
    #[test]
    fn increase_alignment_moves_block() {
        const ALIGN: usize = 4096;
        with_local_heap(|owner, heap| {
            let ptr = alloc_misaligned(ALIGN, || alloc_filled(heap, 64, 0x66));
            // SAFETY: Allocated from this heap
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(64, ALIGN), false) };
            assert_ne!(new_ptr, ptr, "misaligned block reused");
            // SAFETY: First 64 bytes are preserved
            unsafe { assert_filled(new_ptr, 64, 0x66) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Growing a zeroed block preserves its contents and zeroes the new bytes.
    #[test]
    fn rezalloc_grow_zeroes_new_bytes() {
        const LEN: usize = 8192;
        with_local_heap(|owner, heap| {
            let ptr = zalloc_filled(heap, 100, 100, 0x77);
            // SAFETY: Allocated from this heap with zero-initialization
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(LEN, 16), true) };
            assert_ne!(new_ptr, ptr, "grew in place past the usable size");
            // SAFETY: Allocated with LEN bytes
            unsafe { assert_filled(new_ptr, 100, 0x77) };
            // SAFETY: Allocated with LEN bytes
            unsafe { assert_filled_at(new_ptr, 100, LEN - 100, 0) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Growing a zeroed block within its usable size keeps the tail zeroed.
    #[test]
    fn rezalloc_grow_within_usable_size() {
        with_local_heap(|owner, heap| {
            let ptr = zalloc_filled(heap, 100, 100, 0x88);
            let usable = usable_size(ptr);
            // SAFETY: Allocated from this heap with zero-initialization
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(usable, 16), true) };
            // SAFETY: Allocated with `usable` bytes
            unsafe { assert_filled(new_ptr, 100, 0x88) };
            // SAFETY: Allocated with `usable` bytes
            unsafe { assert_filled_at(new_ptr, 100, usable - 100, 0) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Shrinking a zeroed block below half preserves its contents and leaves the rest zeroed.
    #[test]
    fn rezalloc_shrink_below_half() {
        with_local_heap(|owner, heap| {
            let ptr = zalloc_filled(heap, 4096, 64, 0x99);
            // SAFETY: Allocated from this heap with zero-initialization
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(100, 16), true) };
            // SAFETY: Allocated with 100 bytes
            unsafe { assert_filled(new_ptr, 64, 0x99) };
            // SAFETY: Allocated with 100 bytes
            unsafe { assert_filled_at(new_ptr, 64, 100 - 64, 0) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }

    /// Increasing the alignment of a zeroed block keeps it zeroed.
    #[test]
    fn rezalloc_increase_alignment() {
        const ALIGN: usize = 4096;
        with_local_heap(|owner, heap| {
            let ptr = alloc_misaligned(ALIGN, || zalloc_filled(heap, 64, 32, 0xAA));
            // SAFETY: Allocated from this heap with zero-initialization
            let new_ptr = unsafe { realloc(heap, ptr.as_ptr(), layout(64, ALIGN), true) };
            assert_ne!(new_ptr, ptr, "misaligned block reused");
            // SAFETY: Allocated with 64 bytes
            unsafe { assert_filled(new_ptr, 32, 0xAA) };
            // SAFETY: Allocated with 64 bytes
            unsafe { assert_filled_at(new_ptr, 32, 32, 0) };
            assert_old_freed(owner, ptr, new_ptr);
            free(new_ptr);
        });
    }
}
