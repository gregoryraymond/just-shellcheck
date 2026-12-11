//! JS007 manual-parameter-default: `${1:-word}` / `${name-word}` for a
//! parameter that could have a default in the recipe header.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS007";

const POS: &str = "[positional-arguments]\n";

#[test]
fn flags_positional_fallbacks() {
    for (header, expansion) in [
        ("greet name=''", "${1:-world}"),
        ("greet name=\"\"", "${1:-world}"),
        ("greet name", "${1:-world}"),
        ("greet name", "${1-world}"),
        ("greet a b=''", "${2:-world}"),
    ] {
        let src = jf(&format!("{POS}{header}:\n    echo \"{expansion}\"\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), expansion, "{header}");
        assert_eq!(d.message, format!("`{expansion}` re-implements a parameter default"));
    }
}

#[test]
fn flags_exported_parameters_by_name() {
    one(&jf("greet $name:\n    echo \"${name:-world}\"\n"), CODE);
    one(&jf("set export\n\ngreet name='':\n    echo \"${name:-world}\"\n"), CODE);
    one(
        &jf("set positional-arguments\n\ngreet name:\n    echo \"${1:-world}\"\n"),
        CODE,
    );
}

#[test]
fn flags_in_scripts() {
    one(
        &jf(&format!(
            "{POS}greet name='':\n    #!/bin/sh\n    echo \"${{1:-world}}\"\n"
        )),
        CODE,
    );
}

#[test]
fn help_shows_the_default() {
    let d = one(
        &jf(&format!("{POS}greet name='':\n    echo \"${{1:-hello world}}\"\n")),
        CODE,
    );
    assert_eq!(
        d.help.as_deref(),
        Some("give `name` a default in the recipe header: `name='hello world'`")
    );
}

#[test]
fn ignores_parameters_that_already_have_a_default() {
    // `${1:-x}` still matters for an empty argument there, so it is not dead code.
    none(
        &jf(&format!("{POS}greet name='bob':\n    echo \"${{1:-world}}\"\n")),
        CODE,
    );
    // With an empty default, `${1-x}` never uses `x`.
    none(&jf(&format!("{POS}greet name='':\n    echo \"${{1-world}}\"\n")), CODE);
}

#[test]
fn ignores_what_is_not_a_parameter() {
    for src in [
        // No positional arguments: `$1` is empty, not the parameter (JS002).
        jf("greet name:\n    echo \"${1:-world}\"\n"),
        // Not exported: `$name` is unset (JS006).
        jf("greet name:\n    echo \"${name:-world}\"\n"),
        // Not a parameter at all.
        jf(&format!("{POS}greet:\n    echo \"${{1:-world}}\"\n")),
        jf(&format!("{POS}greet name:\n    echo \"${{OTHER:-world}}\"\n")),
        // Other operators.
        jf(&format!("{POS}greet name='':\n    echo \"${{1:+world}}\"\n")),
        jf(&format!("{POS}greet name='':\n    echo \"${{1:=world}}\"\n")),
        jf(&format!("{POS}greet name='':\n    echo \"${{1:?world}}\"\n")),
        // Positions after a variadic depend on the call.
        jf(&format!("{POS}greet *rest:\n    echo \"${{1:-world}}\"\n")),
        // Quoted or commented out.
        jf(&format!("{POS}greet name='':\n    echo '${{1:-world}}'\n")),
        jf(&format!("{POS}greet name='':\n    echo hi # ${{1:-world}}\n")),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn fix_replaces_an_empty_default() {
    let src = jf(&format!("{POS}greet name='':\n    echo \"hello ${{1:-world}}\"\n"));
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf(&format!("{POS}greet name='world':\n    echo \"hello ${{1}}\"\n"))
    );
}

#[test]
fn fix_adds_a_default() {
    let src = jf("greet $name:\n    echo \"hello ${name-world}\"\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("greet $name='world':\n    echo \"hello ${name}\"\n")
    );
}

#[test]
fn fix_keeps_the_rest_of_the_header() {
    let src = jf(&format!(
        "dep:\n\n{POS}greet a name='' *rest: dep\n    echo \"${{2:-x y}}\"\n"
    ));
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf(&format!(
            "dep:\n\n{POS}greet a name='x y' *rest: dep\n    echo \"${{2}}\"\n"
        ))
    );
}

#[test]
fn fix_uses_an_interpolated_default_as_an_expression() {
    let src = jf(&format!(
        "who := 'world'\n\n{POS}greet name='':\n    echo \"${{1:-{{{{who}}}}}}\"\n"
    ));
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf(&format!(
            "who := 'world'\n\n{POS}greet name=(who):\n    echo \"${{1}}\"\n"
        ))
    );
}

#[test]
fn no_fix_without_a_literal_default() {
    let d = one(&jf(&format!("{POS}greet name='':\n    echo \"${{1:-$HOME}}\"\n")), CODE);
    assert!(d.fix.is_empty());
    assert_eq!(d.help.as_deref(), Some("give `name` a default in the recipe header"));
}

#[test]
fn no_fix_when_a_later_parameter_has_no_default() {
    // `greet name='x' b` is an error in just.
    let d = one(&jf(&format!("{POS}greet name b:\n    echo \"${{1:-x}} $2\"\n")), CODE);
    assert!(d.fix.is_empty());
}

// ---- behaviour -----------------------------------------------------------

fn cases(extra: &[&[&str]]) -> Vec<Case> {
    let mut v = vec![
        args(&["greet", "bob"]),
        args(&["greet", "two words"]),
        args(&["greet", "*"]),
        args(&["greet", "-n"]),
        args(&["greet", "$HOME"]),
    ];
    v.extend(extra.iter().map(|a| args(a)));
    v
}

#[test]
fn colon_dash_with_empty_default_differs_only_for_an_empty_argument() {
    require_just!();
    let src = jf(&format!("{POS}greet name='':\n    @echo \"hello ${{1:-world}}\"\n"));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[&["greet"]]));
    let (a, b) = both(&src, &out, &[], &args(&["greet", ""]));
    assert_eq!(
        a.stdout, "hello world\n",
        "the shell treats an empty argument as missing"
    );
    assert_eq!(b.stdout, "hello \n", "just passes the empty argument");
}

#[test]
fn dash_without_default_differs_only_when_omitted() {
    require_just!();
    let src = jf(&format!("{POS}greet name:\n    @echo \"hello ${{1-world}}\"\n"));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[&["greet", ""]]));
    let (a, b) = both(&src, &out, &[], &args(&["greet"]));
    assert!(!a.ok(), "just required the argument: {a:?}");
    assert!(
        a.stderr.contains("got 0 positional arguments but takes 1"),
        "{}",
        a.stderr
    );
    assert_eq!(b.stdout, "hello world\n");
}

#[test]
fn colon_dash_without_default_differs_when_omitted_or_empty() {
    require_just!();
    let src = jf(&format!("{POS}greet name:\n    @echo \"hello ${{1:-world}}\"\n"));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[]));
    let (a, b) = both(&src, &out, &[], &args(&["greet"]));
    assert!(!a.ok() && b.ok());
    let (a, b) = both(&src, &out, &[], &args(&["greet", ""]));
    assert_eq!((a.stdout.as_str(), b.stdout.as_str()), ("hello world\n", "hello \n"));
}

#[test]
fn exported_parameter_behaves_the_same() {
    require_just!();
    let src = jf("greet $name='':\n    @echo \"hello ${name:-world}\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[&["greet"]]));
    // An environment variable of the same name does not leak into either.
    same(&src, &out, &[], &[args(&["greet"]).env("name", "env")]);
}

#[test]
fn interpolated_default_behaves_the_same() {
    require_just!();
    let src = jf(&format!(
        "who := 'the world'\n\n{POS}greet name='':\n    @echo \"hello ${{1:-{{{{who}}}}}}\"\n"
    ));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[&["greet"]]));
}

#[test]
fn script_recipe_behaves_the_same() {
    require_just!();
    let src = jf(&format!(
        "{POS}greet name='':\n    #!/bin/sh\n    echo \"hello ${{1:-world}}\"\n"
    ));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &cases(&[&["greet"]]));
}

#[test]
fn no_fix_for_words_with_quotes_or_expansions() {
    // dash and bash disagree on quotes inside `${1:-...}`.
    for word in ["'a b'", "\\\"a\\\"", "$HOME", "~/x", "`pwd`", "a\\\\b"] {
        let src = jf(&format!("{POS}greet name='':\n    echo ${{1:-{word}}}\n"));
        assert!(one(&src, CODE).fix.is_empty(), "{word}");
    }
}

#[test]
fn unquoted_expansions_split_and_glob_the_same() {
    require_just!();
    let src = jf(&format!(
        "{POS}greet name='':\n    @printf '<%s>' ${{1:-a b *.txt}}; echo\n"
    ));
    let out = fixed(&src, CODE, MaybeIncorrect);
    let files = [("x.txt", ""), ("y.txt", "")];
    same(&src, &out, &files, &cases(&[&["greet"]]));
    let (a, _) = both(&src, &out, &files, &args(&["greet"]));
    assert_eq!(a.stdout, "<a><b><x.txt><y.txt>\n");
}
