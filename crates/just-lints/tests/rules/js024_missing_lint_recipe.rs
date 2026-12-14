//! JS024 missing-lint-recipe: nothing in the justfile runs just-shellcheck.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::{MachineApplicable, MaybeIncorrect};
use just_lints::diagnostic::Level;

const CODE: &str = "JS024";

#[test]
fn flags_a_justfile_without_a_lint_recipe() {
    let src = jf("# Build.\n@build:\n    cargo build\n\ntest:\n    cargo test\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "@build");
    assert_eq!(d.level, Level::Info);
    assert_eq!(d.message, "this justfile has no recipe that runs just-shellcheck");
    assert_eq!(
        d.help.as_deref(),
        Some(
            "add a `lint-justfile` recipe that runs `just-shellcheck '{{justfile()}}'`, so it shows up in `just --list`"
        )
    );
}

#[test]
fn a_recipe_that_runs_it_is_enough() {
    for body in [
        "just-shellcheck",
        "just-shellcheck '{{justfile()}}'",
        "@just-shellcheck --deny all justfile",
        "-~/.cargo/bin/just-shellcheck",
        "cargo install just-shellcheck && just-shellcheck",
        "#!/bin/sh\n    exec just-shellcheck \"$@\"",
    ] {
        none(&jf(&format!("build:\n    cargo build\n\nlint:\n    {body}\n")), CODE);
    }
}

#[test]
fn mentions_that_are_not_the_command_do_not_count() {
    for body in [
        "# just-shellcheck: allow(noisy-echo)\n    true",
        "docker build -t just-shellcheck-build .",
        "cp just-shellcheck.toml out/",
    ] {
        one(&jf(&format!("build:\n    {body}\n")), CODE);
    }
    // A comment above a recipe is not part of it.
    one(&jf("# Run just-shellcheck\nbuild:\n    true\n"), CODE);
}

#[test]
fn ignores_files_it_does_not_apply_to() {
    // No recipes.
    none(&jf("x := 'y'\n"), CODE);
    // Only `justfile` and `.justfile` (any case); imported files are not.
    for name in ["Justfile", ".justfile", "JUSTFILE"] {
        assert_eq!(lint_named(name, "build:\n    true\n").len(), 1, "{name}");
    }
    for name in ["common.just", "mod.just", "justfile.bak"] {
        assert!(lint_named(name, "build:\n    true\n").is_empty(), "{name}");
    }
    // And it can be turned off in the file.
    none(
        &jf("# just-shellcheck: allow(missing-lint-recipe)\n\nbuild:\n    true\n"),
        CODE,
    );
}

fn lint_named(name: &str, src: &str) -> Vec<just_lints::diagnostic::Diagnostic> {
    just_lints::check_source(name, src, &config())
        .into_iter()
        .filter(|d| d.code == CODE)
        .collect()
}

#[test]
fn fix_appends_a_recipe() {
    let src = jf("build:\n    cargo build\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf(
            "build:\n    cargo build\n\n# Lint this justfile's recipes with just-shellcheck\nlint-justfile:\n    just-shellcheck '{{justfile()}}'\n"
        )
    );
    // No final newline.
    assert_eq!(
        fixed("build:\n    cargo build", CODE, MachineApplicable),
        "build:\n    cargo build\n\n# Lint this justfile's recipes with just-shellcheck\nlint-justfile:\n    just-shellcheck '{{justfile()}}'\n"
    );
}

#[test]
fn fix_avoids_names_in_use() {
    let src = jf("lint-justfile:\n    true\n");
    assert!(fixed(&src, CODE, MachineApplicable).contains("\nshellcheck-justfile:\n"));
    let d = one(&jf("lint-justfile:\n    true\nshellcheck-justfile:\n    true\n"), CODE);
    assert!(d.fix.is_empty());
}

#[test]
fn fix_is_maybe_incorrect_with_imports() {
    // An imported file could define the same recipe name.
    fixed(&jf("import 'common.just'\n\nbuild:\n    true\n"), CODE, MaybeIncorrect);
}

#[test]
fn deny_all_does_not_make_it_an_error() {
    let cfg = just_lints::LintConfig {
        overrides: vec![("all".into(), just_lints::LintLevel::Deny)],
    };
    let found: Vec<_> = just_lints::check_source("justfile", "build:\n    true\n", &cfg)
        .into_iter()
        .filter(|d| d.code == CODE)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].level, Level::Info);
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn the_added_recipe_keeps_the_default_and_lists() {
    require_just!();
    let src = jf("# Build it\nbuild:\n    @echo building\n");
    let out = fixed(&src, CODE, MachineApplicable);
    // `just` with no arguments still runs the same recipe.
    same(&src, &out, &[], &[args(&[])]);
    let listed = run(&out, &[], &args(&["--list"]));
    assert!(
        listed
            .stdout
            .contains("lint-justfile # Lint this justfile's recipes with just-shellcheck"),
        "{listed:?}"
    );
    // It runs just-shellcheck on the justfile, wherever just is run from.
    let dry = run(
        &out,
        &[("sub/keep", "")],
        &args(&["--dry-run", "lint-justfile"]).from("sub"),
    );
    // justfile() is spelled with `\\` on Windows.
    assert_eq!(dry.stderr.replace('\\', "/"), "just-shellcheck '$ROOT/justfile'\n");
}
