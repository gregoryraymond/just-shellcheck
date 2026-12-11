//! JS009 manual-recipe-call: `just other` as the first or last lines of a
//! recipe, instead of a dependency.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS009";

const BASE: &str = "build:\n    @echo build\n\ntest:\n    @echo test\n\ngreet who='x':\n    @echo \"hi {{who}}\"\n\n";

fn with(recipe: &str) -> String {
    format!("{BASE}{}", jf(recipe))
}

#[test]
fn flags_leading_calls() {
    let src = with("release:\n    just build\n    echo release\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "just build");
    assert_eq!(
        d.message,
        "this line calls another recipe with `just`; use a dependency"
    );
    assert_eq!(d.help.as_deref(), Some("run it first: `release: build`"));
}

#[test]
fn flags_trailing_calls() {
    let d = one(&with("release:\n    echo release\n    just test\n"), CODE);
    assert_eq!(d.help.as_deref(), Some("run it after the recipe: `release: && test`"));
}

#[test]
fn flags_runs_of_calls_once() {
    let d = one(
        &with("release:\n    just build\n    just test\n    echo release\n"),
        CODE,
    );
    assert_eq!(
        d.message,
        "these lines call another recipe with `just`; use a dependency"
    );
    assert_eq!(d.help.as_deref(), Some("run it first: `release: build test`"));
    // Leading and trailing runs are separate findings.
    assert_eq!(
        lint(
            &with("release:\n    just build\n    echo release\n    just test\n"),
            CODE
        )
        .len(),
        2
    );
    // A recipe that only calls others: one leading run.
    assert_eq!(lint(&with("all:\n    just build\n    just test\n"), CODE).len(), 1);
}

#[test]
fn flags_quiet_lines_and_just_executable() {
    one(&with("release:\n    @just build\n    echo release\n"), CODE);
    one(
        &with("release:\n    {{just_executable()}} build\n    echo release\n"),
        CODE,
    );
}

#[test]
fn converts_arguments() {
    let d = one(&with("release v:\n    just greet bob\n    echo\n"), CODE);
    assert_eq!(d.help.as_deref(), Some("run it first: `release: (greet 'bob')`"));
    let d = one(&with("release v:\n    just greet \"two words\"\n    echo\n"), CODE);
    assert_eq!(d.help.as_deref(), Some("run it first: `release: (greet 'two words')`"));
    let d = one(&with("release v:\n    just greet {{v}}\n    echo\n"), CODE);
    assert_eq!(d.help.as_deref(), Some("run it first: `release: (greet v)`"));
}

#[test]
fn ignores_calls_that_are_not_plain_dependencies() {
    for recipe in [
        // In the middle: order matters.
        "release:\n    echo a\n    just build\n    echo b\n",
        // Flags, unknown recipes, itself, other commands.
        "release:\n    just --list\n    echo\n",
        "release:\n    just -f other.just build\n    echo\n",
        "release:\n    just nope\n    echo\n",
        "release:\n    just release\n    echo\n",
        "release:\n    just build && echo done\n    echo\n",
        "release:\n    just build | tee log\n    echo\n",
        "release:\n    cargo build\n    echo\n",
        // Errors ignored: a dependency cannot do that.
        "release:\n    -just build\n    echo\n",
        "release:\n    @-just build\n    echo\n",
        // Arguments that are not literals.
        "release:\n    just greet $USER\n    echo\n",
        "release v:\n    just greet {{v}}x\n    echo\n",
        "release v:\n    just greet x{{v}}\n    echo\n",
        // The recipe changes directory, so `just` may find another justfile.
        "[working-directory('sub')]\nrelease:\n    just build\n    echo\n",
        // Script recipes.
        "release:\n    #!/bin/sh\n    just build\n    echo\n",
    ] {
        none(&with(recipe), CODE);
    }
}

#[test]
fn fix_moves_leading_calls_into_dependencies() {
    let src = with("release:\n    just build\n    just greet 'a b'\n    echo release\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        with("release: build (greet 'a b')\n    echo release\n")
    );
}

#[test]
fn fix_moves_trailing_calls_after() {
    let src = with("release: build\n    echo release\n    just test\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        with("release: build && test\n    echo release\n")
    );
    let src = with("release: build && greet\n    echo release\n    just test\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        with("release: build && greet test\n    echo release\n")
    );
}

#[test]
fn fix_keeps_parameters_and_both_ends() {
    let src = with("release v:\n    just greet {{v}}\n    echo release\n    just test\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        with("release v: (greet v) && test\n    echo release\n")
    );
}

#[test]
fn no_fix_with_a_comment_on_the_header() {
    let d = one(&with("release: # ship it\n    just build\n    echo\n"), CODE);
    assert!(d.fix.is_empty());
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn dependencies_run_the_same_commands_in_order() {
    require_just!();
    let src = with("release v='1':\n    @just build\n    @just greet {{v}}\n    @echo release {{v}}\n    @just test\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &[args(&["release"]), args(&["release", "2"]), args(&["release", "-x"])],
    );
    assert_eq!(
        run(&out, &[], &args(&["release"])).stdout,
        "build\nhi 1\nrelease 1\ntest\n"
    );
}

#[test]
fn failures_stop_the_recipe_the_same_way() {
    require_just!();
    let src = format!(
        "fail:\n    @echo failing\n    @false\n\n{}",
        jf("release:\n    @just fail\n    @echo release\n")
    );
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &[args(&["release"])]);
    assert!(!run(&out, &[], &args(&["release"])).ok());
}

#[test]
fn a_dependency_runs_once_per_invocation() {
    require_just!();
    // Why the fix is maybe-incorrect.
    let src = with("release:\n    @just build\n    @echo release\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["build", "release"]));
    assert_eq!(a.stdout, "build\nbuild\nrelease\n");
    assert_eq!(b.stdout, "build\nrelease\n");
}

#[test]
fn an_interpolated_argument_is_no_longer_split() {
    require_just!();
    let src = with("release v:\n    @just greet {{v}}\n    @echo release\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &[args(&["release", "bob"])]);
    let (a, b) = both(&src, &out, &[], &args(&["release", "a b"]));
    assert!(!a.ok(), "`just greet a b` gets two arguments: {a:?}");
    assert_eq!(b.stdout, "hi a b\nrelease\n");
}

#[test]
fn settings_given_on_the_command_line_now_reach_the_dependency() {
    require_just!();
    let src = format!(
        "v := 'default'\n\nshow:\n    @echo {{{{v}}}}\n\n{}",
        jf("release:\n    @just show\n")
    );
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["v=cli", "release"]));
    assert_eq!(a.stdout, "default\n", "the child `just` does not see `v=cli`");
    assert_eq!(b.stdout, "cli\n");
}

#[test]
fn fix_appends_to_a_continued_header() {
    let src = with("release: \\\n  build\n    echo release\n    just test\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    assert_eq!(out, with("release: \\\n  build && test\n    echo release\n"));
    if have_just() {
        let src = with("release: \\\n  build\n    @echo release\n    @just test\n");
        same(&src, &fixed(&src, CODE, MaybeIncorrect), &[], &[args(&["release"])]);
    }
}
