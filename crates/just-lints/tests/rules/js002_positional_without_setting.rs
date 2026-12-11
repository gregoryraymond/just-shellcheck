//! JS002 positional-without-setting: `$1` in a recipe that does not receive
//! its arguments as positional parameters.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MachineApplicable;

const CODE: &str = "JS002";

#[test]
fn flags_positional_references() {
    for (text, marked_text) in [
        ("echo $1", "$1"),
        ("echo \"$2\"", "$2"),
        ("echo ${1}", "${1}"),
        ("echo ${12}", "${12}"),
        ("echo $@", "$@"),
        ("echo \"$*\"", "$*"),
        ("echo $#", "$#"),
    ] {
        let src = jf(&format!("r a b:\n    {text}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), marked_text, "{text}");
    }
}

#[test]
fn flags_every_reference() {
    assert_eq!(lint(&jf("r a b:\n    echo $1 $2\n"), CODE).len(), 2);
}

#[test]
fn ignores_recipes_with_positional_arguments() {
    none(&jf("[positional-arguments]\nr a:\n    echo $1\n"), CODE);
    none(&jf("set positional-arguments\n\nr a:\n    echo $1\n"), CODE);
}

#[test]
fn ignores_non_positional_text() {
    for text in [
        "echo '$1'",
        "echo \\$1",
        "echo $0",
        "echo ${0}",
        "echo $HOME",
        "echo ${x}",
        "echo price # costs $1",
        "f() { echo $1; }; f hi",
    ] {
        none(&jf(&format!("r:\n    {text}\n")), CODE);
    }
}

#[test]
fn ignores_scripts() {
    // A shebang script gets the arguments only with positional-arguments too,
    // but `$1` there is as likely to be a function's own parameter.
    none(&jf("r a:\n    #!/bin/sh\n    echo $1\n"), CODE);
}

#[test]
fn fix_adds_the_attribute() {
    let src = jf("r a:\n    echo $1\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("[positional-arguments]\nr a:\n    echo $1\n")
    );
}

#[test]
fn fix_goes_above_existing_attributes() {
    let src = jf("[private]\nr a:\n    echo $1\n");
    let out = fixed(&src, CODE, MachineApplicable);
    assert!(out.contains("[positional-arguments]\n"), "{out}");
    none(&out, CODE);
}

#[test]
fn fix_passes_the_arguments() {
    require_just!();
    let src = jf("r a b='dflt':\n    echo \"[${1-}] [${2-}] [$#]\"\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let (a, b) = both(&src, &out, &[], &args(&["r", "x y", "z"]));
    assert_eq!(a.stdout, "[] [] [0]\n", "the bug");
    assert_eq!(b.stdout, "[x y] [z] [2]\n", "fixed");
    // Defaults count as arguments too.
    let (a, b) = both(&src, &out, &[], &args(&["r", "x"]));
    assert_eq!(a.stdout, "[] [] [0]\n");
    assert_eq!(b.stdout, "[x] [dflt] [2]\n");
}

#[test]
fn fix_passes_variadic_arguments() {
    require_just!();
    let src = jf("r +files:\n    printf '<%s>' \"$@\"; echo\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let (a, b) = both(&src, &out, &[], &args(&["r", "a b", "c"]));
    assert_eq!(a.stdout, "<>\n", "the bug");
    assert_eq!(b.stdout, "<a b><c>\n", "fixed");
}
