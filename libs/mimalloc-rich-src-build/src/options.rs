use std::fmt::{Display, Formatter};

use itertools::Itertools;

use crate::context::CompilationContext;

/// Indicates under what condition debugging should be enabled.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DebugCondition {
    Always,
    IfRustDebug,
    Never,
}
impl DebugCondition {
    fn eval(&self, ctx: &CompilationContext) -> bool {
        match self {
            DebugCondition::Always => true,
            DebugCondition::IfRustDebug => ctx.is_rust_debug(),
            DebugCondition::Never => false,
        }
    }
    fn desc(&self) -> &'static str {
        match self {
            DebugCondition::Always => "always",
            DebugCondition::IfRustDebug => "if-rust-debug",
            DebugCondition::Never => "never",
        }
    }
}

macro_rules! builder {
    ($v:vis struct $name:ident {
        $($field:ident: $tp:ty $(= $def:expr)?),+
        $(,)?
    }) => {
        #[derive(Debug)]
        #[allow(clippy::struct_excessive_bools)]
        $v struct $name {
            $($field: $tp,)*
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl $name {
            /// Create the default options.
            pub fn new() -> Self {
                macro_rules! maybe_def {
                    () => (Default::default());
                    ($d:expr) => ($d);
                }
                $name {
                    $($field: maybe_def!($($def)?),)*
                }
            }
            /// If it returns an error, then some of the options require building from source.
            ///
            /// This is never an error for the default options returned by [`Self::new`].
            pub fn check_requires_source_build(&self) -> Result<(), OptionsRequireSourceBuildError> {
                let mut descs = Vec::new();
                $(if OptionBuilderField::requires_source_build(&self.$field) {
                    descs.push(OptionBuilderField::desc_option(&self.$field, stringify!($field)));
                })*
                if descs.is_empty() {
                    Ok(())
                } else {
                    Err(OptionsRequireSourceBuildError {
                        needed_option_descriptions: descs
                    })
                }
            }
            $(pub fn $field(&mut self, val: $tp) -> &mut Self {
                self.$field = val;
                self
            })*
        }
    };
}
trait OptionBuilderField {
    fn requires_source_build(&self) -> bool;
    fn desc_option(&self, name: &str) -> String;
}
impl OptionBuilderField for bool {
    fn requires_source_build(&self) -> bool {
        *self
    }
    fn desc_option(&self, name: &str) -> String {
        format!("{name}={self}")
    }
}
impl OptionBuilderField for DebugCondition {
    fn requires_source_build(&self) -> bool {
        match self {
            DebugCondition::Always => true,
            DebugCondition::IfRustDebug => {
                // If we end up building against the system library,
                // this option is intentionally ignored
                false
            }
            DebugCondition::Never => false,
        }
    }
    fn desc_option(&self, name: &str) -> String {
        format!("{name}={}", self.desc())
    }
}

/// Result of [`OptionsBuilder::check_requires_source_build`] if the library needs to be built from source.
#[derive(Debug)]
pub struct OptionsRequireSourceBuildError {
    needed_option_descriptions: Vec<String>,
}
impl Display for OptionsRequireSourceBuildError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Configured options require building from source: {}",
            self.describe_options()
        )?;
        Ok(())
    }
}
impl std::error::Error for OptionsRequireSourceBuildError {}
impl OptionsRequireSourceBuildError {
    /// Describe the problematic options in a format matching [`Display`],
    /// without including the start of the error message.
    pub fn describe_options(&self) -> impl Display + '_ {
        struct DescribeOptions<'a> {
            descriptions: &'a [String],
        }
        impl Display for DescribeOptions<'_> {
            fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
                const LIMIT: usize = 3;
                let limited = self.descriptions.len().min(LIMIT);
                write!(f, "{}", self.descriptions[..limited].iter().format(", "))?;
                if self.descriptions.len() > LIMIT {
                    f.write_str(", ...")?;
                }
                Ok(())
            }
        }
        DescribeOptions {
            descriptions: &self.needed_option_descriptions,
        }
    }
}

builder!(
    pub struct OptionsBuilder {
        debug: DebugCondition = DebugCondition::IfRustDebug,
        debug_full: bool,
        enable_valgrind: bool,
        enable_address_sanitizer: bool,
        override_malloc: bool,
        secure: bool,
        visit_abandoned: bool,
    }
);

impl OptionsBuilder {
    pub fn build(&self, ctx: &CompilationContext) -> anyhow::Result<Options> {
        let OptionsBuilder {
            ref debug,
            debug_full,
            enable_valgrind,
            enable_address_sanitizer,
            override_malloc,
            secure,
            visit_abandoned,
        } = *self;
        let debug = debug.eval(ctx);
        Ok(Options {
            debug,
            debug_full: debug && debug_full,
            visit_abandoned,
            secure,
            override_malloc,
            alloc_tracker: {
                match (enable_address_sanitizer, enable_valgrind) {
                    (true, true) => {
                        // cargo features need to be additive,
                        // so giving a warning is better than an error
                        ctx.compile_warning("Valgrind conflicts with AddressSanitizer, disabling valgrind");
                        Some(DebugAllocTracker::AddressSanitizer)
                    }
                    (true, false) => Some(DebugAllocTracker::AddressSanitizer),
                    (false, true) => Some(DebugAllocTracker::Valgrind),
                    (false, false) => {
                        if ctx.is_active_sanitizer("address") || ctx.is_active_sanitizer("hwaddress") {
                            // AddressSanitizer is enabled, so implicitly enable support
                            Some(DebugAllocTracker::AddressSanitizer)
                        } else {
                            None
                        }
                    }
                }
            },
        })
    }
}

/// A tool that tracks allocations, in order to debug memory-safety issues.
#[derive(Copy, Clone, Debug)]
pub(crate) enum DebugAllocTracker {
    Valgrind,
    AddressSanitizer,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct Options {
    pub(crate) debug: bool,
    pub(crate) debug_full: bool,
    pub(crate) secure: bool,
    pub(crate) override_malloc: bool,
    pub(crate) visit_abandoned: bool,
    pub(crate) alloc_tracker: Option<DebugAllocTracker>,
}
