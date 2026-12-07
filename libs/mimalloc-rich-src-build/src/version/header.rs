use std::fs;
use std::path::Path;

use anyhow::{Context, anyhow, bail, ensure};
use semver::Version;

/// Read the compile-time mimalloc version from the selected `mimalloc.h`.
pub fn detect_version(header: &Path) -> anyhow::Result<Version> {
    let contents = fs::read_to_string(header).with_context(|| format!("Failed to read {}", header.display()))?;
    parse_version(&contents).with_context(|| format!("Invalid MI_MALLOC_VERSION in {}", header.display()))
}

fn parse_version(contents: &str) -> anyhow::Result<Version> {
    for line in contents.lines() {
        let Some(directive) = line.trim_start().strip_prefix('#') else {
            continue;
        };
        let mut tokens = directive.split_ascii_whitespace();
        if tokens.next() != Some("define") || tokens.next() != Some("MI_MALLOC_VERSION") {
            continue;
        }
        let encoded = parse_define_value(directive).with_context(|| format!("Failed to parse {:?}", line.trim()))?;
        let num_digits = encoded.checked_ilog10().unwrap_or(0) + 1;
        // Upstream has used multiple encoding across releases,
        // whose interpretation varies based on the number of digits in the resulting string
        // 5 digits -> major + 2 digits minor + 2 digits patch:
        //   - https://github.com/microsoft/mimalloc/blob/v3.7.2/include/mimalloc.h
        // 4 digits -> major + minor + 2 digits patch:
        //   - https://github.com/microsoft/mimalloc/blob/v3.2.8/include/mimalloc.h
        // 3 digits encoding depends on the major version
        //   - 301 -> v3.0.1, 201 -> v2.0.1, 315 -> v3.1.5, 217 -> v2.1.7 ==> suggests major + minor + patch
        //   - v1.6.0 through v1.9.7 also use major + minor + patch (160 -> v1.6.0, 182 -> v1.8.2)
        //     except v1.7.2, which still reports 171
        //   - Before v1.6, the patch was not tracked (v1.0.0 through v1.0.8 all report 100,
        //     v1.2.0 through v1.2.2 all report 120), so we refuse to support those releases
        let major_scale = 10u64.checked_pow(num_digits - 1).expect("Overflow not possible");
        let (major_version, remaining_encoded) = (encoded / major_scale, encoded % major_scale);
        let minor_scale = match num_digits {
            3 => {
                match major_version {
                    1 => {
                        let minor_version = remaining_encoded / 10;
                        // resulting patch version is ambiguous
                        ensure!(
                            minor_version >= 6,
                            "The 3-digit version encoding for mimalloc v1.{minor_version}.* is not supported"
                        );
                        10
                    }
                    2 | 3 => 10,
                    _ => bail!("Unsupported major version {major_version} for encoding {encoded}"),
                }
            }
            4 | 5 => 100,
            _ => bail!("Unknown {num_digits} digit mimalloc version encoding: {encoded}"),
        };
        let (minor_version, patch_version) = (remaining_encoded / minor_scale, remaining_encoded % minor_scale);
        return Ok(Version::new(major_version, minor_version, patch_version));
    }
    Err(anyhow!("Missing MI_MALLOC_VERSION definition"))
}

/// Parse the integer from a `#define MI_MALLOC_VERSION ...` directive.
///
/// Tolerates parentheses, integer suffixes, and comments without a leading space,
/// such as `(30702L)// version`.
fn parse_define_value(directive: &str) -> anyhow::Result<u64> {
    let (_, value) = directive
        .split_once("MI_MALLOC_VERSION")
        .context("Missing MI_MALLOC_VERSION")?;
    let value = value.trim_start().trim_start_matches('(').trim_start();
    let digits_end = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
    let (digits, rest) = value.split_at(digits_end);
    ensure!(!digits.is_empty(), "Missing version value");
    let rest = rest.trim_start_matches(['u', 'U', 'l', 'L']);
    ensure!(
        rest.is_empty() || rest.starts_with([')', '/']) || rest.starts_with(char::is_whitespace),
        "Unexpected text after version value: {rest:?}"
    );
    Ok(digits.parse()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN_VERSION_ENCODINGS: &[(&str, &str)] = &[
        // ("100", "1.0.2") // intentionally unsupported (see above)
        ("160", "1.6.0"),
        ("167", "1.6.7"),
        ("182", "1.8.2"),
        ("197", "1.9.7"),
        ("10908", "1.9.8"),
        ("201", "2.0.1"),
        ("301", "3.0.1"),
        ("217", "2.1.7"),
        ("315", "3.1.5"),
        ("3208", "3.2.8"),
        ("30702", "3.7.2"),
        ("20502", "2.5.2"),
        ("11500", "1.15.0"),
    ];

    #[test]
    fn header_version_encodings() {
        // See comments above `match encoding` for sources
        for &(encoded, version) in KNOWN_VERSION_ENCODINGS {
            let header = format!("#ifndef MI_MALLOC_VERSION\n#  define MI_MALLOC_VERSION {encoded} // version\n#endif");
            assert_eq!(parse_version(&header).unwrap().to_string(), version);
        }
    }

    #[test]
    fn header_version_formatting() {
        for define in [
            "#define MI_MALLOC_VERSION 30702",
            "#define MI_MALLOC_VERSION 30702// version",
            "#define MI_MALLOC_VERSION 30702/* version */",
            "#define MI_MALLOC_VERSION (30702)",
            "#define MI_MALLOC_VERSION ( 30702 ) // version",
            "#define MI_MALLOC_VERSION 30702L",
            "#define MI_MALLOC_VERSION\t30702UL\t// version",
        ] {
            assert_eq!(parse_version(define).unwrap().to_string(), "3.7.2", "{define:?}");
        }
        for define in [
            "#define MI_MALLOC_VERSION",
            "#define MI_MALLOC_VERSION 0x77E6",
            "#define MI_MALLOC_VERSION 30702abc",
        ] {
            assert!(parse_version(define).is_err(), "{define:?}");
        }
    }

    #[test]
    fn unsupported_v1_encoding_names_minor_version() {
        let err = parse_version("#define MI_MALLOC_VERSION 120").unwrap_err();
        assert!(err.to_string().contains("v1.2.*"), "{err}");
    }
}
