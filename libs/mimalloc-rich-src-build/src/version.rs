//! Detects and verifies mimalloc versions.

use anyhow::{Context, ensure};

use crate::VendoredSource;

pub mod cmake;
pub mod header;
pub mod krate;

/// The environment variable that disables version cross-checks when set to a non-empty value.
pub const SKIP_VERIFY_ENV_VAR: &str = "MIMALLOC_RICH_SKIP_VERSION_VERIFY";

/// Whether to skip version cross-checks, for both vendored and system builds.
///
/// This allows opting out in case these version checks somehow fail in the future.
pub fn should_skip_verify() -> bool {
    std::env::var_os(SKIP_VERIFY_ENV_VAR).is_some_and(|x| !x.is_empty())
}

pub fn verify_version(vendored_source: &VendoredSource) -> anyhow::Result<()> {
    if should_skip_verify() {
        return Ok(());
    }
    // verify crate version matches library version
    {
        let version_from_crate_version = krate::determine_version(vendored_source)
            .context("Failed to determine mimalloc version from crate version")?;
        ensure!(
            version_from_crate_version == vendored_source.expected_version,
            "Expected {crate_desc} to use mimalloc {version_from_crate_version}, but got {expected_version} instead",
            crate_desc = vendored_source.crate_desc(),
            expected_version = vendored_source.expected_version,
        );
    }
    // verify cmake version matches
    let cmake_file = vendored_source.source_root.join("cmake").join(cmake::VERSION_FILE_NAME);
    let cmake_version = cmake::detect_version(&cmake_file).context("Failed to read version from cmake")?;
    let header_file = vendored_source.source_root.join("include/mimalloc.h");
    let header_version = header::detect_version(&header_file)?;
    ensure!(
        header_version.to_string() == cmake_version,
        "{} reports mimalloc {header_version}, but {} reports {cmake_version}",
        header_file.display(),
        cmake_file.display(),
    );
    ensure!(
        cmake_version == vendored_source.expected_version,
        "Version detected from cmake ({cmake_version}) doesn't match expected version {expected_version}",
        expected_version = vendored_source.expected_version,
    );
    // TODO: Optionally verify submodule tag with git CLI.
    Ok(())
}
