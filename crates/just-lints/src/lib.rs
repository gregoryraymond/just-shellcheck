//! Justfile analysis for just-shellcheck, usable on its own.
//!
//! * [`justfile`]: a position-preserving parser for the parts of a justfile
//!   that hold or affect shell code.
//! * [`script`]: turns recipes and backticks into standalone shell scripts
//!   ("units") whose every character maps back to the justfile.
//! * The lint engine ([`run`], [`LintConfig`], [`Lint`]) and the rule sets in
//!   `rules/`, one module per group: correctness, suspicious, complexity,
//!   style, pedantic and suggestion.
//! * [`diagnostic`] and [`fix`]: the findings and applying their suggestions.
//!
//! The crate does no I/O and runs no programs; shellcheck is run by the
//! `just-shellcheck` crate.

#![forbid(unsafe_code)]

pub mod diagnostic;
mod engine;
pub mod fix;
pub mod justfile;
mod rules;
pub mod script;
mod shell;

pub use engine::{
    CheckFn, Cx, Finding, Group, LINTS, Lint, LintConfig, LintLevel, explain, find, is_known, list, markdown, run,
};

/// Whether any recipe of `jf` runs just-shellcheck (for JS024, which the
/// CLI applies across a justfile and its imports).
pub fn runs_just_shellcheck(jf: &justfile::Justfile) -> bool {
    jf.recipes
        .iter()
        .any(|r| r.body.iter().any(|b| rules::runs_just_shellcheck(&b.text)))
}

/// Lint justfile text on its own: no imports, `.env` or `.shellcheckrc` are
/// read, and shellcheck is not run. Convenient for tests and tools.
pub fn check_source(
    path: impl AsRef<std::path::Path>,
    source: &str,
    config: &LintConfig,
) -> Vec<diagnostic::Diagnostic> {
    let path = path.as_ref();
    let jf = justfile::parse(path, source);
    let units = script::units(&jf, &jf.settings, &script::Options::default()).units;
    let mut out = run(&Cx::new(path, &jf, &jf.settings, &units), config);
    out.sort_by_key(|d| (d.line, d.column));
    out
}
