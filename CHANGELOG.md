# Changelog

Notable changes to this project should be documented in this file.
Make sure it is up to date before performing a release.

This project follows the [Keep a Changelog](https://keepachangelog.com/en/2.0.0/) format wherever that is reasonable.

The "title" of each release should be its first line.
A title is required for publishing a github release, so all versions should have one.

Most changes include the relevant [jj](https://jj-vcs.dev) change ids in parens. An example of a change id is wuoxvnsw.

## Unreleased

## v0.1.5 - 2026-12-28
Recommend using the official crate in most cases.

### Documented
- Recommend using the official crate in most cases (qxwvyton)
  - There are still some valid use cases for this crate, as documented in the note

### Changes
- Bump vendored sources to v3.7.3, v2.5.6, v1.15.6 (lskmsxws)

## v0.1.4 - 2026-12-07
Expose `MiLocalHeap::with_owning_heap` binding to `mi_theap_get_heap`

The `mimalloc-rich-sys` build script now verifies the version in `mimalloc.h` header
matches the version declared in the cmake version file.
The build script also uses `mimalloc.h` to do more accurate version detection for system libraries.

### Added
- Expose `MiSyncHeap::with_borrowed_ptr` on mimalloc v3 (lmzlxswr)
- Expose `MiLocalHeap::with_owning_heap` binding to `mi_theap_get_heap` (slpquksu)
  - This function panics if the underlying function returns null,
    which can heck happen when called on the special empty theap.

### Changes
- Add `#[track_caller]` to null-check in `MiSyncHeap::local_heap` (zzullxvn)
  - Null check is present to guard against unexpected thread death.
    As of v3.7.0, this is [documented not to happen][heap_theap-non-null],
    but if it does the caller location would be much more helpful than the helper method location.
- When building against system mimalloc, do version detection from `mimalloc.h` rather than `pkg-config` (spzkvyqn)
  - Gives more accurate results including the patch version.
- Verify vendored source version against `mimalloc.h` in addition to cmake files (vuupqtoy)

[heap_theap-non-null]: https://github.com/microsoft/mimalloc/blob/v3.7.0/doc/mimalloc-doc.h#L1787-L1789

### Documented
- Acknowledge the existence of the "empty theap" (rmmzszms)

## v0.1.3 - 2026-12-06
Use `mi_rezalloc_aligned_sized` to implement `Allocator::grow_zeroed`.

This new function (added in mimalloc v3.7.2) enables a more efficient implementation
than the default implementation of `Allocator::grow_zeroed` inherited by the trait.

### Added
- Expose new `mi_rezalloc_aligned_sized` API added in mimalloc v3.7.2 (umrotukw)
  - Missing on older versions of mimalloc
  - Rationale for addition is discussed in [mimalloc#1503]

### Changes
- When possible, implement `Allocator::grow_zeroed` in terms of `mi_rezalloc_aligned_sized` (umrotukw)
  - Should be more efficient than default implementation
- Better describe safety issues with thread-local heaps in documentation of `MiHeap` (xozlmkyw)

### Fixed
- Do proper semver check for `cfg(mimalloc_has_pr1477)` (ptuvnzsx)

[mimalloc#1503]: https://github.com/microsoft/mimalloc/issues/1503

## v0.1.2 - 2026-12-06
Expose `MiLocalHeap::from_borrowed_ptr` function

### Added
- In mimalloc v3, expose `MiLocalHeap::from_borrowed_ptr` function (yomrppsr)

### Changes
- Never store owning heap in `LocalHeap` (yomrppsr)
  - Emulate `mi_theap_realloc_aligned` using `mi_usable_size` and fallback copying
  - Cannot use `mi_heap_of` right now in case the user mixes heaps.
    Right now it is unclear if this heap mixing is allowed (issue [mimalloc#1537])

[mimalloc#1537]: https://github.com/microsoft/mimalloc/issues/1537

## v0.1.1 - 2026-12-06
Use native `mi_theap_realloc_aligned` on versions where available.

This means that on mimalloc v3.7.0 or newer,
`MiLocalHeap` needs only one pointer instead of two.
Mimalloc v1 and v2 are not affected by the underlying problem
so `MiLocalHeap` is always one pointer on those versions.

### Changed
- Use native `mi_theap_realloc_aligned` on mimalloc v3.7.0 or newer (tpuslvmz)
  - This function and its `rezalloc` counterpart was added in mimalloc v3.7.0 (PR [mimalloc#1477])
  - On older versions, we had to workaround these missing functions by storing the owning heap.
    This meant that `MiLocalHeap` needed to store two pointers instead of one.
  - mimalloc v1 and v2 are unaffected as they only ever have thread-local heaps

[mimalloc#1477]: https://github.com/microsoft/mimalloc/pull/1477

## v0.1.0 - 2026-12-05
Hide advanced functionality behind version-specific feature flags.

Almost all advanced functionality (including the entire heap API) is conservatively considered version specific.
Accessing it requires enabling the `force-mimalloc-v*` flags that have been added to `mimalloc-rich`.

The `mimalloc-rich-sys` crate now supports building against the system library as well as vendored source.
Using the system library requires the "system" feature to be enabled
as it can cause unexpected behavior (like overriding `malloc` without the `override-libc-malloc` flag enabled).

### Added
- Add `force-mimalloc-v*` feature flags to `mimalloc-rich` (yrztnkxr)
- Add support for building against system library in addition to building vendored sources (srrywuuk)
  - System library is detected using the `pkg-config` crate
  - To avoid compatibility problems, linking with the system library requires enabling the "system" feature (kozwwkro)

### Changed
- Do not expose any version-specific features unless the corresponding `force-mimalloc-v*` feature-flag is enabled (tovxywrv)
  - This is important due to the new support for building against a system library.
    At build-time it is possible that system library may not match the version you develop against,
    unexpectedly breaking code when the build script selects the system library.
- Hide even version-independent portions of the heap API unless one of the `force-mimalloc-v*` flags are enabled (zvkxzzqn)

## v0.1.0-beta.3 - 2026-12-05
Add support for mimalloc v1

### Added
- Add support for mimalloc v1 (wsxxnmkk)
  - Add vendored source v1.15.5

### Changes
- Bump vendored sources to v3.7.2 and v2.5.5 (pqtozqut)
  - Intermediate source bump to v3.7.1 and v2.5.4 (mukoxstu)

### Removed
- Remove unused `unstable-verify-version-git` feature from `mimalloc-rich-src-v{2,3}` (zzzvkooo)
  - Not a breaking change since it was marked "unstable"

### Associated Versions
- `mimalloc@3.7.2`
- `mimalloc@2.5.5`
- `mimalloc@1.15.5`
- `mimalloc-rich-src-v3@1.7.200`
- `mimalloc-rich-src-v2@1.5.500`
- `mimalloc-rich-src-v1@1.15.500`

## v0.1.0-beta.2 - 2026-11-22
Support heap visiting on all versions.

Done through new `MiOwnedHeap::visit_blocks` trait method.
Moving to the trait method will break old v2 code that uses the inherent method.

### Added
- Add `MiOwnedHeap::visit_blocks` method, allowing heap visiting on all versions (smznqtyo)
  - Add `MiSyncHeap::visit_abandoned_blocks` method for v3

### Changes
- Bump vendored sources to v3.7.0 and v2.5.3 (rqtnmzpw)
- On v1/v2, move existing `MiLocalHeap::visit_blocks` function to `MiOwnedHeap` trait (smznqtyo)

### Associated Versions
- `mimalloc@3.7.0`
- `mimalloc@2.5.3`
- `mimalloc-rich-src-v3@1.7.0`
- `mimalloc-rich-src-v2@1.5.300`

## v0.1.0-beta.1 - 2026-11-22
Support mimalloc v3 and rewrite the heap API.

Issues #2 and #3 should be resolved before a full release.

### Added
- Have mimalloc-rich-src emit version & include build metadata (sykvonmx)
- Implement `Copy` and `Debug` for `MiMalloc` (ullxnsor)

### Changes
- Add support for mimalloc v3 and make it the default version (vklkptmv)
  - Almost completely rewrites the heap API
- Update mimalloc v3 to v3.6.1 (vwvxvtts)
- Add `links = "mimalloc"` to mimalloc-rich-sys (tuplmswo)
- Automatically enable allocator API on Rust 1.100, removing `nightly-allocator-api` feature (zzqowmvy)
  - This means we no longer support very old 1.100 nightlies,
    which is fine since 1.100 is already in beta and will soon be stable.
- Mark `declare-global-allocator` feature with `discouraged` prefix (qlpzksly)
  - This is not idiomatic, as the top-level binary or library should do the declaration itself.
  - Not clear if there are any good use cases at all.
- Mark heap visitation functions as `unsafe` (tyslvulr)
  - Not safe to mutate a heap, allocate memory from it, or free its memory while visitation is in progress
  - These limitations are documented in v3, but also true for v1/v2.
- Pass raw heap pointer to `HeapVisitorFunc` rather than a `&MiLocalHeap` (mtxxwkmw)
  - On v1/v2, this fixes undefined behavior since `mi_abandoned_visit_blocks` always passes a `NULL` heap to callback
  - Helps indicate that not all heap operations are permitted
- Have mimalloc-rich-src-v2/v3 expose only plain data (source path & versions) instead of a `build` function (qylsmxlx)
  - mimalloc-rich-sys now calls mimalloc-rich-src-build directly,
    so changes to the build code are never a breaking change for the vendored source crates
  - The new src releases (`mimalloc-rich-src-v2@1.5.201`, `mimalloc-rich-src-v3@1.6.102`) are incompatible with the alpha versions of mimalloc-rich-sys
- Stop building mimalloc's own test programs when building the vendored library by setting `MI_BUILD_TESTS=OFF` (ntwyqwsl)
  - Speeds up builds and avoids failures from test programs that are never run
- Exclude `/contrib` from vendored sources (ssuqkypu)

### Fixed
- On Rust 1.93 or later, precisely detect `cfg!(debug_assertions)` for the `debug-if-debug` feature (ozpzrkur)
  - Before [cargo#16160], build-script detection was imperfect as cargo didn't set the appropriate environment variables
- Run `mi_heap_delete` on drop (as documented) rather than `mi_heap_destroy` (xwzsmntp)
  - This would have been a serious bug, freeing all allocated memory while documentation said otherwise.
- Ensure `<MiMalloc as GlobalAlloc>::realloc` respects alignment by using `mi_realloc_aligned` rather than plain `mi_realloc` (turxpuuu)
- Treat any non-zero value of a flag option as enabled in `mi_option_get`, matching mimalloc (qknyznpz)
  - Previously values other than `0` and `1` returned an `InvalidOptionGetError`

[cargo#16160]: https://github.com/rust-lang/cargo/pull/16160

### Associated Versions
- `mimalloc@3.6.1`
- `mimalloc@2.5.2`
- `mimalloc-rich-src-v3@1.6.102`
- `mimalloc-rich-src-v2@1.5.201`

## 0.1.0-alpha.1 - 2026-09-30
Split vendored sources into their own crate.

### Added
- Support building mimalloc v3 (lnslyosl)
  - Using this version breaks most of the high-level bindings in `mimalloc-rich`
- Support allocator-api v0.2, v0.3, and v0.4, all at once (ynxstnuk)
  - Enabled by default with `mimalloc-rich/allocator-api2-all` feature.

### Changes
- Deprecate the MiHeap API, as it will need to be rewritten when mimalloc v3 support is added (mztqvrpx)
- Rename `mimalloc-rich-sys/override` feature to `mimalloc-rich-sys/override-libc-malloc` (zzxlwnyv)
- Split vendored sources into own crate (pvvpzosl)
  - Will reduce download time when there are multiple mimalloc versions.
  - Will reduces download time when building against a system library (not currently supported)
- Rename `mimalloc-rich-sys/vendored-mimalloc` to `mimalloc-rich-sys/vendored` (nqpsmsnn)

### Associated Versions
- `mimalloc@2.5.2`
- `mimalloc@3.5.3`
- `mimalloc-rich-src-v2@1.5.200`
- `mimalloc-rich-src-v3@1.5.300`

## 0.1.0-alpha.0 - 2026-09-28
Initial release.

Code largely taken from [DuckLogic](https://ducklogic.org), but cleaned up for public release.

Uses mimalloc v2.5.2, as v3 wasn't stable when this code was originally written.

Uses allocator-api2 v0.2.* as that is what hashbrown v0.17 and bumpalo v3 both use.
