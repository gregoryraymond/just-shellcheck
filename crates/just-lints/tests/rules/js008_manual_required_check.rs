//! JS008 manual-required-check: a shell check that an argument was given,
//! which just already does (or could do).

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS008";

const CHECK: &str = "if [ -z \"{{target}}\" ]; then echo 'need a target'; exit 1; fi";

#[test]
fn flags_empty_checks_on_a_parameter() {
    for cond in [
        "[ -z \"{{target}}\" ]",
        "[ -z {{target}} ]",
        "[[ -z \"{{target}}\" ]]",
        "test -z \"{{target}}\"",
    ] {
        let src = jf(&format!("deploy target='':\n    {cond} && exit 1\n"));
        let d = one(&src, CODE);
        assert_eq!(
            marked(&src, &d),
            cond.trim_start_matches("[[ ")
                .trim_start_matches("[ ")
                .trim_start_matches("test ")
                .trim_end_matches(" ]]")
                .trim_end_matches(" ]")
        );
    }
}

#[test]
fn flags_shell_variable_checks() {
    one(
        &jf("[positional-arguments]\ndeploy target='':\n    [ -z \"$1\" ] && exit 1\n"),
        CODE,
    );
    one(
        &jf("[positional-arguments]\ndeploy target='':\n    [ -z \"${1}\" ] && exit 1\n"),
        CODE,
    );
    one(&jf("deploy $target='':\n    [ -z \"$target\" ] && exit 1\n"), CODE);
}

#[test]
fn flags_argument_count_checks() {
    for cond in ["$# -eq 0", "\"$#\" -eq 0", "$# -lt 1", "$# -le 0", "$# = 0"] {
        let src = jf(&format!(
            "[positional-arguments]\ntest *args:\n    if [ {cond} ]; then exit 1; fi\n"
        ));
        one(&src, CODE);
    }
}

#[test]
fn messages_depend_on_the_parameter() {
    let d = one(&jf(&format!("deploy target:\n    {CHECK}\n")), CODE);
    assert_eq!(d.message, "just already requires `target`");
    assert!(d.help.unwrap().contains("got 0 positional arguments"));
    let d = one(&jf(&format!("deploy target='':\n    {CHECK}\n")), CODE);
    assert_eq!(
        d.message,
        "`target` has an empty default, then a check that it was given"
    );
    let d = one(
        &jf("[positional-arguments]\ntest *args:\n    [ $# -eq 0 ] && exit 1\n"),
        CODE,
    );
    assert_eq!(
        d.message,
        "`*args` accepts no arguments, then a check that there are some"
    );
    let d = one(
        &jf("[positional-arguments]\ntest +args:\n    [ $# -eq 0 ] && exit 1\n"),
        CODE,
    );
    assert_eq!(d.message, "just already requires `args`");
}

#[test]
fn ignores_other_checks() {
    for src in [
        // Non-empty default: the check rejects an explicit empty argument only.
        jf("deploy target='prod':\n    [ -z \"{{target}}\" ] && exit 1\n"),
        jf("deploy target='':\n    [ -n \"{{target}}\" ] && echo given\n"),
        jf("deploy target='':\n    [ -z \"$OTHER\" ] && exit 1\n"),
        jf("deploy target='':\n    [ -z \"{{target}}x\" ] && exit 1\n"),
        jf("deploy target='':\n    [ -z \"{{target}}\" -o -z \"$X\" ] && exit 1\n"),
        jf("[positional-arguments]\ntest *args:\n    [ $# -eq 2 ] && exit 1\n"),
        jf("[positional-arguments]\ntest *args:\n    [ $# -gt 0 ] && echo some\n"),
        // `$#` without positional arguments is always 0.
        jf("test *args:\n    [ $# -eq 0 ] && exit 1\n"),
        // Not exported: `$target` is not the parameter.
        jf("deploy target='':\n    [ -z \"$target\" ] && exit 1\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn no_fix_for_a_required_parameter() {
    let d = one(&jf(&format!("deploy target:\n    {CHECK}\n")), CODE);
    assert!(d.fix.is_empty());
}

#[test]
fn fix_removes_an_empty_default() {
    let src = jf(&format!("deploy target='':\n    {CHECK}\n"));
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf(&format!("deploy target:\n    {CHECK}\n"))
    );
    let src = jf(&format!("deploy target=\"\" mode='x':\n    {CHECK}\n"));
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf(&format!("deploy target mode='x':\n    {CHECK}\n"))
    );
}

#[test]
fn fix_makes_star_a_plus() {
    let src = jf("[positional-arguments]\ntest *$args:\n    [ $# -eq 0 ] && exit 1\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("[positional-arguments]\ntest +$args:\n    [ $# -eq 0 ] && exit 1\n")
    );
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn required_parameter_check_only_adds_rejecting_an_empty_argument() {
    require_just!();
    // The claim in the help text, checked: just stops first when omitted.
    let src = jf(&format!(
        "deploy target:\n    @{CHECK}\n    @echo deploying {{{{target}}}}\n"
    ));
    let o = run(&src, &[], &args(&["deploy"]));
    assert!(!o.ok() && o.stdout.is_empty());
    assert!(
        o.stderr
            .contains("recipe `deploy` got 0 positional arguments but takes 1"),
        "{}",
        o.stderr
    );
    // The check still matters for an explicitly empty argument.
    let o = run(&src, &[], &args(&["deploy", ""]));
    assert_eq!((o.ok(), o.stdout.as_str()), (false, "need a target\n"));
}

#[test]
fn removing_the_empty_default_changes_only_the_message_when_omitted() {
    require_just!();
    let src = jf(&format!(
        "deploy target='':\n    @{CHECK}\n    @echo deploying {{{{target}}}}\n"
    ));
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &[
            args(&["deploy", "prod"]),
            args(&["deploy", ""]),
            args(&["deploy", "a b"]),
        ],
    );
    let (a, b) = both(&src, &out, &[], &args(&["deploy"]));
    assert!(!a.ok() && !b.ok(), "both refuse");
    assert_eq!(a.stdout, "need a target\n");
    assert!(b.stdout.is_empty());
    assert!(b.stderr.contains("usage:"), "just prints the usage: {}", b.stderr);
}

#[test]
fn plus_changes_only_the_message_when_no_arguments() {
    require_just!();
    let src = jf(
        "[positional-arguments]\ntest *args:\n    @if [ $# -eq 0 ]; then echo 'no files'; exit 1; fi\n    @printf '<%s>' \"$@\"; echo\n",
    );
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &[args(&["test", "a"]), args(&["test", "a", "b c"]), args(&["test", ""])],
    );
    let (a, b) = both(&src, &out, &[], &args(&["test"]));
    assert!(!a.ok() && !b.ok());
    assert_eq!(a.stdout, "no files\n");
    assert!(b.stderr.contains("takes at least 1"), "{}", b.stderr);
}
