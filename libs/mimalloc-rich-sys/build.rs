#![expect(missing_docs, reason = "build script doesn't need docs")]
#![allow(
    clippy::std_instead_of_alloc,
    clippy::std_instead_of_core,
    reason = "build scripts can freely use stdlib"
)]

use std::fmt::Display;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail, ensure};
use mimalloc_rich_src_build::build::BuiltLibrary;
use mimalloc_rich_src_build::context::CompilationContext;
use mimalloc_rich_src_build::options::{DebugCondition, Options, OptionsBuilder};
use mimalloc_rich_src_build::version::cmake;

pub fn main() -> anyhow::Result<()> {
    // we explicitly declare our dependencies
    println!("cargo::rerun-if-changed=build.rs");
    println!(
        "cargo::rerun-if-env-changed={}",
        mimalloc_rich_src_build::version::SKIP_VERIFY_ENV_VAR
    );
    // set whenever vendored sources are built, even when only as a fallback
    println!("cargo::rustc-check-cfg=cfg(mimalloc_vendored)");

    //
    // build project
    //
    let ctx = CompilationContext::cargo_build_script();

    let forced_version = MajorVersion::detect_forced()?;

    let (options, options_require_source_build) = {
        let mut builder = OptionsBuilder::new();
        builder.debug(if has_feature("debug") {
            DebugCondition::Always
        } else if has_feature("debug-if-debug") {
            DebugCondition::IfRustDebug
        } else {
            DebugCondition::Never
        });
        builder.secure(has_feature("secure"));
        builder.override_malloc(has_feature("override-libc-malloc"));
        builder.debug_full(has_feature("debug-full"));
        builder.visit_abandoned(has_feature("unstable-enable-visit-abandoned"));
        builder.enable_address_sanitizer(has_feature("sanitize-address"));
        builder.enable_valgrind(has_feature("valgrind"));
        (
            builder
                .build(&ctx)
                .context("Failed to configure mimalloc build options")?,
            builder.check_requires_source_build(),
        )
    };
    if !has_feature("vendored-fallback") && !has_feature("system") {
        bail!("Must have either `system` feature or `vendored-fallback` feature enabled");
    }

    let should_build_vendored_source = match options_require_source_build {
        Err(requires_source) if !has_feature("vendored-fallback") => {
            bail!(
                "Configured options require building from source, but `vendored-fallback` is disabled: {}",
                requires_source.describe_options()
            )
        }
        Err(requires_source) => {
            eprintln!(
                "Building from source, since configured options require that: {}",
                requires_source.describe_options()
            );
            true
        }
        Ok(()) => has_feature("vendored") || !has_feature("system"),
    };
    let library = build(&BuildOptions {
        options: &options,
        compilation_context: &ctx,
        should_build_vendored_source,
        forced_version,
    })?;
    finish_build(&library)
}

struct BuildOptions<'a> {
    compilation_context: &'a CompilationContext,
    forced_version: Option<MajorVersion>,
    should_build_vendored_source: bool,
    options: &'a Options,
}

fn build(ctx: &BuildOptions) -> anyhow::Result<MimallocLibrary> {
    if !ctx.should_build_vendored_source {
        assert!(!has_feature("vendored"));
        match SystemLibrary::lookup(ctx) {
            Ok(res) => return Ok(MimallocLibrary::FoundSystem(Box::new(res))),
            Err(system_lookup_error) if !has_feature("vendored-fallback") => {
                return Err(system_lookup_error
                    .context("Failed to find a compatible system mimalloc, and `vendored-fallback` is disabled"));
            }
            Err(system_lookup_error) => {
                println!("cargo::warning=Failed to find a compatible system mimalloc, falling back to vendored source");
                // print full error info to stderr
                eprintln!(
                    "{:?}",
                    system_lookup_error.context("Failed to find system compatible system mimalloc")
                );
                // fallthrough to build vendored source
            }
        }
    }
    assert!(
        has_feature("vendored-fallback"),
        "should not get here without `vendored-fallback`"
    );
    // fallthrough to build vendored source
    ctx.forced_version
        .unwrap_or_default()
        .build_vendored(ctx.options, ctx.compilation_context)
        .map(MimallocLibrary::BuiltVendored)
}

struct SystemLibrary {
    pkg_config: pkg_config::Library,
    version: semver::Version,
    main_library_name: String,
    main_include_dir: PathBuf,
    main_header_file: PathBuf,
    secondary_libraries: Vec<String>,
}
impl SystemLibrary {
    fn lookup(ctx: &BuildOptions) -> anyhow::Result<Self> {
        let library = pkg_config::Config::new()
            .statik(has_feature("static"))
            .cargo_metadata(false)
            .env_metadata(true)
            .probe("mimalloc")
            .context("Failed to find `mimalloc` with `pkg-config`")?;
        let library = Self::from_pkg_config(library).context("Failed to parse detected pkg-config data")?;
        // check version
        if let Some(forced_version) = ctx.forced_version {
            ensure!(
                library.version.major == forced_version.to_int(),
                "Required mimalloc version {forced_version}, but got {actual_version}",
                actual_version = library.version,
            );
        } else {
            ensure!(
                MajorVersion::from_int(library.version.major).is_some(),
                "Unsupported mimalloc major version: {}",
                library.version.major,
            );
        }
        Ok(library)
    }
    fn from_pkg_config(lib: pkg_config::Library) -> anyhow::Result<Self> {
        let mut main_library_name = None;
        let mut secondary_libraries = Vec::new();
        for x in &lib.libs {
            if x.starts_with("mimalloc") {
                if let Some(conflict) = main_library_name {
                    bail!("Conflicting mimalloc library names {x:?} and {conflict:?}")
                } else {
                    main_library_name = Some(x.clone());
                }
            } else {
                secondary_libraries.push(x.clone());
            }
        }
        let mut main_include_dir: Option<PathBuf> = None;
        for include_dir in &lib.include_paths {
            let primary_header = include_dir.join("mimalloc.h");
            if primary_header.is_file() {
                if let Some(existing) = main_include_dir {
                    bail!(
                        "Conflicting primary include dirs `{}` and `{}`",
                        existing.display(),
                        include_dir.display()
                    )
                } else {
                    main_include_dir = Some(include_dir.clone());
                }
            }
        }
        let main_include_dir =
            main_include_dir.ok_or_else(|| anyhow!("Failed to detect primary mimalloc include dir"))?;
        let main_header_file = main_include_dir.join("mimalloc.h");
        println!("cargo::rerun-if-changed={}", main_header_file.display());
        let version = mimalloc_rich_src_build::version::header::detect_version(&main_header_file)?;
        if !mimalloc_rich_src_build::version::should_skip_verify() {
            verify_system_version(&lib, &main_include_dir, &version)?;
        }
        Ok(SystemLibrary {
            version,
            main_library_name: main_library_name.ok_or_else(|| anyhow!("Could not determine mimalloc library name"))?,
            main_header_file,
            main_include_dir,
            pkg_config: lib,
            secondary_libraries,
        })
    }
}

/// Check the header version against pkg-config and the installed `mimalloc-config-version.cmake`.
fn verify_system_version(
    lib: &pkg_config::Library,
    main_include_dir: &Path,
    version: &semver::Version,
) -> anyhow::Result<()> {
    let main_header_file = main_include_dir.join("mimalloc.h");
    // pkg-config can omit the patch. Compare whole dot-separated components.
    ensure!(
        format!("{version}.").starts_with(&format!("{}.", lib.version)),
        "pkg-config reports mimalloc {}, but {} reports {version}",
        lib.version,
        main_header_file.display(),
    );
    let libdirs = system_libdirs(lib, main_include_dir);
    let Some((cmake_file, cmake_version)) = detect_system_cmake_version(&libdirs, main_include_dir, version)? else {
        // Not every install ships a CMake package (for example meson or vcpkg builds).
        println!(
            "cargo::warning=Could not find {} for {} in {libdirs:?}, so its version was not checked",
            cmake::VERSION_FILE_NAME,
            main_header_file.display(),
        );
        return Ok(());
    };
    // The CMake package omits mi_version_patch in mimalloc v1.6.0 through v1.7.3 and v2.0.0 through v2.0.3.
    // Rejecting those installs is intentional: only the full patch version is compared.
    ensure!(
        version.to_string() == cmake_version,
        "Mismatched mimalloc versions: {} reports {version}, but {} reports {cmake_version}",
        main_header_file.display(),
        cmake_file.display()
    );
    Ok(())
}

/// The library directories whose `cmake/` subdirectory may hold the installed package.
///
/// pkg-config omits `-L` flags for default system library directories,
/// so `link_paths` is often empty for installs under `/usr`.
fn system_libdirs(lib: &pkg_config::Library, include_dir: &Path) -> Vec<PathBuf> {
    let mut libdirs = lib.link_paths.clone();
    if let Ok(libdir) = pkg_config::get_variable("mimalloc", "libdir") {
        libdirs.push(PathBuf::from(libdir));
    }
    // Headers can be installed in include/mimalloc-M.m.
    let include_root = include_dir
        .ancestors()
        .find(|dir| dir.ends_with("include"))
        .unwrap_or(include_dir);
    if let Some(prefix) = include_root.parent() {
        libdirs.push(prefix.join("lib"));
    }
    let mut seen = std::collections::HashSet::new();
    libdirs.retain(|dir| seen.insert(dir.clone()));
    libdirs
}

/// Find the installed `mimalloc-config-version.cmake` and read its version.
///
/// Returns `None` when no package is installed at all.
/// A package for another major or minor version is still an error.
fn detect_system_cmake_version(
    libdirs: &[PathBuf],
    include_dir: &Path,
    version: &semver::Version,
) -> anyhow::Result<Option<(PathBuf, String)>> {
    let versioned_dir = format!("mimalloc-{}.{}", version.major, version.minor);
    let cmake_dirs = libdirs
        .iter()
        .map(|libdir| {
            // Static-only installs can put the library itself in lib/mimalloc-M.m.
            let versioned_libdir = libdir.ends_with(&versioned_dir);
            let cmake_dir = if versioned_libdir {
                libdir.parent().unwrap()
            } else {
                libdir
            }
            .join("cmake");
            (cmake_dir, versioned_libdir)
        })
        .collect::<Vec<_>>();
    let cmake_file = cmake_dirs
        .iter()
        .flat_map(|(cmake_dir, versioned_libdir)| {
            let packages = if include_dir.ends_with(&versioned_dir) || *versioned_libdir {
                [versioned_dir.as_str(), "mimalloc"]
            } else {
                ["mimalloc", versioned_dir.as_str()]
            };
            packages.map(|package| cmake_dir.join(package).join(cmake::VERSION_FILE_NAME))
        })
        .find(|path| path.is_file());
    let Some(cmake_file) = cmake_file else {
        let header = include_dir.join("mimalloc.h");
        // A package for another major/minor version sits in a differently named directory.
        let mismatched = cmake_dirs
            .iter()
            .filter_map(|(cmake_dir, _)| std::fs::read_dir(cmake_dir).ok())
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name();
                let name = name.to_str()?;
                if !name.starts_with("mimalloc-") || name == versioned_dir {
                    return None;
                }
                let path = entry.path().join(cmake::VERSION_FILE_NAME);
                let found_version = cmake::detect_version(&path).ok()?;
                Some(format!("{} ({found_version})", path.display()))
            })
            .collect::<Vec<_>>();
        if mismatched.is_empty() {
            return Ok(None);
        }
        bail!(
            "Mismatched mimalloc versions: {} reports {version}, but the installed CMake packages are for other versions: {}",
            header.display(),
            mismatched.join(", ")
        );
    };
    println!("cargo::rerun-if-changed={}", cmake_file.display());
    let cmake_version = cmake::detect_version(&cmake_file)
        .with_context(|| format!("Failed to read version from {}", cmake_file.display()))?;
    Ok(Some((cmake_file, cmake_version)))
}

enum MimallocLibrary {
    FoundSystem(Box<SystemLibrary>),
    BuiltVendored(BuiltLibrary),
}
impl MimallocLibrary {
    fn mimalloc_version(&self) -> &semver::Version {
        match self {
            MimallocLibrary::FoundSystem(system) => &system.version,
            MimallocLibrary::BuiltVendored(built) => built.mimalloc_version.as_semver(),
        }
    }
    fn main_include_dir(&self) -> &Path {
        match self {
            MimallocLibrary::FoundSystem(system) => &system.main_include_dir,
            MimallocLibrary::BuiltVendored(built) => &built.include_dir,
        }
    }
    fn main_header_file(&self) -> &Path {
        match self {
            MimallocLibrary::FoundSystem(system) => &system.main_header_file,
            MimallocLibrary::BuiltVendored(built) => &built.header_file,
        }
    }
}

fn finish_build(library: &MimallocLibrary) -> anyhow::Result<()> {
    match library {
        MimallocLibrary::BuiltVendored(vendored) => {
            println!("cargo::rustc-link-search=native={}", vendored.library_dir.display());
            println!("cargo::rustc-link-lib=static={}", vendored.library_name);
            println!("cargo::rustc-cfg=mimalloc_vendored");
            println!(
                "cargo::rustc-env=MIMALLOC_VENDORED_VERSION={}",
                vendored.mimalloc_version
            );
        }
        MimallocLibrary::FoundSystem(system) => {
            let link_specifier = if has_feature("static") { "=static" } else { "" };
            for library_dir in &system.pkg_config.link_paths {
                println!("cargo::rustc-link-search=native={}", library_dir.display());
            }
            println!("cargo::rustc-link-lib{link_specifier}={}", system.main_library_name);
            for secondary in &system.secondary_libraries {
                println!("cargo::rustc-link-lib={secondary}");
            }
        }
    }

    // emit metadata
    {
        println!("cargo::metadata=MIMALLOC_VERSION={}", library.mimalloc_version());
        println!(
            "cargo::metadata=MIMALLOC_MAJOR_VERSION={}",
            library.mimalloc_version().major
        );
        println!(
            "cargo::metadata=MIMALLOC_INCLUDE_DIR={}",
            library.main_include_dir().display()
        );
    }

    //
    // generate bindings
    //
    println!("generating bindings");
    let bindings = bindgen::Builder::default()
        .header(library.main_header_file().to_string_lossy().into_owned())
        .allowlist_item("mi_.*")
        .allowlist_item("MI_.*")
        .rustified_non_exhaustive_enum("mi_option_e")
        .use_core()
        .generate()
        .context("Failed to generate bindings")?;
    let out_dir = PathBuf::from(var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_dir.join("mimalloc_bindings.rs"))
        .context("Failed to write bindings")?;
    Ok(())
}

#[derive(Copy, Clone, Debug, Default)]
enum MajorVersion {
    V1 = 1,
    V2 = 2,
    #[default]
    V3 = 3,
}
macro_rules! version_info {
    ($($version:ident => {
        vendored_available_when => $vendored_required_feature:literal,
        vendored_crate => $vendored_crate:ident,
    }),+ $(,)?) => {
        impl MajorVersion {
            const ALL: &[MajorVersion] = &[$(MajorVersion::$version),*];
            fn to_int(self) -> u64 {
                self as u64
            }
            fn from_int(x: u64) -> Option<Self> {
                for &ver in Self::ALL {
                    if ver.to_int() == x {
                        return Some(ver)
                    }
                }
                None
            }
            fn detect_forced() -> anyhow::Result<Option<Self>> {
                fn force_feature(ver: MajorVersion) -> String {
                    format!("force-mimalloc-{ver}")
                }
                let mut matches: Vec<MajorVersion> = Vec::new();
                for &ver in Self::ALL {
                    if has_feature(&force_feature(ver)) {
                        matches.push(ver);
                    }
                }
                match matches.len() {
                    0 => Ok(None),
                    1 => Ok(Some(matches[0])),
                    _ => {
                        let flag_names = matches.iter()
                            .copied()
                            .map(force_feature)
                            .collect::<Vec<_>>();
                        Err(anyhow!(
                            "Conflicting feature flags: {}", flag_names.join(", ")
                        ))
                    }
                }
            }
            fn build_vendored(self, opts: &Options, ctx: &CompilationContext) -> anyhow::Result<BuiltLibrary> {
                match self {
                    $(MajorVersion::$version => {
                        cfg_if::cfg_if! {
                            if #[cfg(feature = $vendored_required_feature)] {
                                // The vendored crate only provides plain data,
                                // so changes to `mimalloc-rich-src-build` are never breaking for it.
                                let source = mimalloc_rich_src_build::VendoredSource {
                                    source_root: $vendored_crate::vendored_source_root().to_path_buf(),
                                    vendored_crate_name: $vendored_crate::CRATE_NAME,
                                    vendored_crate_version: $vendored_crate::CRATE_VERSION,
                                    expected_version: $vendored_crate::MIMALLOC_VERSION.into(),
                                };
                                mimalloc_rich_src_build::build::build(&source, opts, ctx)
                            } else {
                                panic!(
                                    "Vendored mimalloc {self} not available unless `feature = {name}` is enabled",
                                    name = $vendored_required_feature,
                                )
                            }
                        }
                    },)*
                }
            }
        }
    }
}
version_info! {
    V1 => {
        vendored_available_when => "force-mimalloc-v1",
        vendored_crate => mimalloc_rich_src_v1,
    },
    V2 => {
        vendored_available_when => "force-mimalloc-v2",
        vendored_crate => mimalloc_rich_src_v2,
    },
    V3 => {
        vendored_available_when => "vendored-fallback",
        vendored_crate => mimalloc_rich_src_v3,
    }
}
impl Display for MajorVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "v{}", *self as u32)
    }
}

fn var(name: impl AsRef<str>) -> Option<String> {
    let name = name.as_ref();
    match std::env::var(name) {
        Ok(success) => Some(success),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(value)) => {
            panic!("Variable {name:?} is not unicode: {}", value.to_string_lossy())
        }
    }
}
fn has_feature(name: &str) -> bool {
    let name = name.replace('-', "_").to_uppercase();
    var(format!("CARGO_FEATURE_{name}")).is_some()
}
