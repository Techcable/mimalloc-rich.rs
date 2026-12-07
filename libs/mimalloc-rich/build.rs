#![expect(missing_docs, reason = "fine for build scripts")]

use anyhow::{Context, ensure};

pub fn main() -> anyhow::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(has_hint_cold_path)");
    println!("cargo::rustc-check-cfg=cfg(has_allocator_api)");
    if rustversion::cfg!(since(1.95)) {
        println!("cargo::rustc-cfg=has_hint_cold_path");
    }
    if rustversion::cfg!(since(1.100)) {
        println!("cargo::rustc-cfg=has_allocator_api");
    }

    let mimalloc_version = env_var("DEP_MIMALLOC_MIMALLOC_VERSION")?;
    let mimalloc_version = mimalloc_version
        .parse::<semver::Version>()
        .with_context(|| format!("Failed to parse version {mimalloc_version:?}"))?;

    // add mimalloc1, mimalloc2, mimalloc3 version configs
    for x in 1..=3 {
        println!("cargo::rustc-check-cfg=cfg(mimalloc{x})");
    }
    {
        let major_version = mimalloc_version.major;
        assert_eq!(
            env_var("DEP_MIMALLOC_MIMALLOC_MAJOR_VERSION")?,
            major_version.to_string(),
            "Mismatched major version for {mimalloc_version}"
        );
        ensure!(
            matches!(major_version, 1..=3),
            "Unsupported mimalloc major version: v{major_version}",
        );
        println!("cargo::rustc-cfg=mimalloc{major_version}");
    }

    println!("cargo::rustc-check-cfg=cfg(mimalloc_has_pr1477)");
    if mimalloc_version >= semver::Version::new(3, 7, 0) {
        println!("cargo::rustc-cfg=mimalloc_has_pr1477");
    }
    println!("cargo::rustc-check-cfg=cfg(mimalloc_has_rezalloc_sized)");
    println!("cargo::rustc-check-cfg=cfg(mimalloc_has_theap_get_heap)");
    if mimalloc_version >= semver::Version::new(3, 7, 2) {
        println!("cargo::rustc-cfg=mimalloc_has_rezalloc_sized");
        println!("cargo::rustc-cfg=mimalloc_has_theap_get_heap");
    }
    Ok(())
}

#[track_caller]
fn env_var(var_name: &str) -> anyhow::Result<String> {
    std::env::var(var_name).with_context(|| format!("Failed to read environment variable {var_name}"))
}
