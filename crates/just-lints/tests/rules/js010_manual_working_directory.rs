//! JS010 manual-working-directory: every line of a recipe starts with
//! `cd DIR &&`.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::{MachineApplicable, MaybeIncorrect};

const CODE: &str = "JS010";

#[test]
fn flags_a_repeated_cd() {
    let src = jf("web:\n    cd ./frontend && npm ci\n    cd ./frontend && npm run build\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "cd");
    assert_eq!(d.line, 2);
    assert_eq!(d.message, "every line of `web` starts with `cd ./frontend &&`");
    assert_eq!(
        d.help.as_deref(),
        Some("use `[working-directory('./frontend')]` on the recipe")
    );
}

#[test]
fn flags_quoted_directories_and_prefixes() {
    one(
        &jf("web:\n    @cd 'my app' && npm ci\n    -cd \"my app\" && npm test\n"),
        CODE,
    );
}

#[test]
fn ignores_recipes_that_do_not_cd_everywhere() {
    for src in [
        // One line: nothing repeated.
        jf("web:\n    cd frontend && npm ci\n"),
        // Not every line.
        jf("web:\n    cd frontend && npm ci\n    npm test\n"),
        // Different directories.
        jf("web:\n    cd a && make\n    cd b && make\n"),
        // Not `&&`.
        jf("web:\n    cd a; make\n    cd a; make\n"),
        jf("web:\n    cd a || exit 1\n    cd a || exit 1\n"),
        // `||` or `;` later on the line runs code even when `cd` fails.
        jf("web:\n    cd a && make || echo failed\n    cd a && make\n"),
        jf("web:\n    cd a && make; echo done\n    cd a && make\n"),
        jf("web:\n    cd a && make &\n    cd a && make\n"),
        // Not literal, or an option.
        jf("web:\n    cd $DIR && make\n    cd $DIR && make\n"),
        jf("web d:\n    cd {{d}} && make\n    cd {{d}} && make\n"),
        jf("web:\n    cd - && make\n    cd - && make\n"),
        // Already somewhere else.
        jf("[working-directory('x')]\nweb:\n    cd a && make\n    cd a && make\n"),
        jf("[no-cd]\nweb:\n    cd a && make\n    cd a && make\n"),
        // Scripts.
        jf("web:\n    #!/bin/sh\n    cd a && make\n    cd a && make\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn allows_pipes_and_redirections_after_the_cd() {
    one(
        &jf("web:\n    cd ./a && make | tee log\n    cd ./a && make > out 2>&1\n"),
        CODE,
    );
    one(&jf("web:\n    cd ./a && make &> log\n    cd ./a && make < in\n"), CODE);
}

#[test]
fn fix_adds_the_attribute_and_removes_the_cds() {
    let src = jf("# Build the site.\nweb:\n    cd ./frontend && npm ci\n    @cd ./frontend && npm run build\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("# Build the site.\n[working-directory('./frontend')]\nweb:\n    npm ci\n    @npm run build\n")
    );
}

#[test]
fn bare_names_are_maybe_incorrect() {
    // `cd frontend` consults $CDPATH; `[working-directory]` does not.
    let src = jf("web:\n    cd frontend && npm ci\n    cd frontend && npm test\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("[working-directory('frontend')]\nweb:\n    npm ci\n    npm test\n")
    );
    // `../` and absolute paths are never looked up in $CDPATH.
    fixed(
        &jf("web:\n    cd ../x && a\n    cd ../x && b\n"),
        CODE,
        MachineApplicable,
    );
    fixed(
        &jf("web:\n    cd /tmp && a\n    cd /tmp && b\n"),
        CODE,
        MachineApplicable,
    );
}

// ---- behaviour -----------------------------------------------------------

const RECIPE: &str = "web:\n    @cd ./sub && pwd | sed 's|.*/||'\n    @cd ./sub && ls\n    @cd ./sub && cat f.txt\n";

#[test]
fn runs_in_the_same_directory() {
    require_just!();
    let src = jf(RECIPE);
    let out = fixed(&src, CODE, MachineApplicable);
    let files = [("sub/f.txt", "contents\n")];
    let cases = [
        args(&["web"]),
        args(&["web"]).from("sub"),
        args(&["web"]).env("CDPATH", "/nonexistent"),
    ];
    same(&src, &out, &files, &cases);
    assert_eq!(run(&out, &files, &args(&["web"])).stdout, "sub\nf.txt\ncontents\n");
}

#[test]
fn a_missing_directory_fails_both() {
    require_just!();
    let src = jf(RECIPE);
    let out = fixed(&src, CODE, MachineApplicable);
    let (a, b) = both(&src, &out, &[], &args(&["web"]));
    assert!(!a.ok() && !b.ok());
    assert_eq!((a.stdout.as_str(), b.stdout.as_str()), ("", ""));
}

#[test]
fn a_failing_command_stops_both() {
    require_just!();
    let src = jf("web:\n    @cd ./sub && false\n    @cd ./sub && echo after\n");
    let out = fixed(&src, CODE, MachineApplicable);
    same(&src, &out, &[("sub/", "")], &[args(&["web"])]);
}

#[test]
fn cdpath_changes_where_a_bare_name_goes() {
    require_just!();
    // Why bare names are maybe-incorrect.
    let src = jf("web:\n    @cd sub && cat f.txt\n    @cd sub && true\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let files = [("sub/f.txt", "local\n")];
    same(&src, &out, &files, &[args(&["web"])]);
    let dir = tempfile::tempdir().unwrap();
    let cdpath = dir.path().join("elsewhere");
    std::fs::create_dir_all(cdpath.join("sub")).unwrap();
    std::fs::write(cdpath.join("sub/f.txt"), "cdpath\n").unwrap();
    let case = args(&["web"]).env("CDPATH", cdpath.to_str().unwrap());
    let (a, b) = both(&src, &out, &files, &case);
    // `cd` found `sub` through $CDPATH, and printed where it went.
    assert!(a.stdout.contains("/elsewhere/sub\ncdpath\n"), "{a:?}");
    assert_eq!(b.stdout, "local\n");
}
