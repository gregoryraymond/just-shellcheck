//! JS023 interpolation-in-backtick: `{{...}}` in a backtick reaches the
//! shell as text.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS023";

#[test]
fn flags_interpolations_in_backticks() {
    let src = jf("branch := 'main'\nlog := `git log --oneline {{branch}}`\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "{{branch}}");
    assert_eq!(
        d.message,
        "`{{branch}}` is not interpolated: just passes backticks to the shell as they are"
    );
    assert_eq!(
        d.help.as_deref(),
        Some("use `shell('git log --oneline \"$1\"', branch)`, which passes the values as arguments")
    );
    // Parameter defaults and recipe interpolations, too.
    one(&jf("r n=`echo {{x}}`:\n    true\n"), CODE);
    one(&jf("r:\n    echo {{`echo {{x}}`}}\n"), CODE);
}

#[test]
fn ignores_backticks_without_interpolations() {
    for src in [
        jf("v := `echo hi`\n"),
        jf("v := `echo {{{{x}}`\n"),
        jf("v := `awk '{print $1}' f`\n"),
        jf("r:\n    echo {{x}} `echo y`\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn fix_becomes_a_shell_call() {
    for (bt, call) in [
        ("`echo {{a}}`", "shell('echo \"$1\"', a)"),
        (
            "`echo \"x {{a}} y\" {{ b + 'c' }}`",
            "shell('echo \"x $1 y\" \"$2\"', a, b + 'c')",
        ),
        ("`cat {{a}}/f`", "shell('cat \"$1\"/f', a)"),
    ] {
        let src = jf(&format!("v := {bt}\n"));
        let found = lint(&src, CODE);
        assert!(!found.is_empty());
        assert_eq!(apply(&src, CODE, true), jf(&format!("v := {call}\n")), "{bt}");
        fixed(&src, CODE, MaybeIncorrect);
    }
}

#[test]
fn single_quotes_and_multiline_backticks_get_help_only() {
    for src in [jf("v := `echo '{{a}}'`\n"), jf("v := ```\n  echo {{a}}\n```\n")] {
        let d = one(&src, CODE);
        assert!(d.fix.is_empty());
        assert_eq!(
            d.help.as_deref(),
            Some("use `shell('command \"$1\"', value)`, which passes values to the command as arguments")
        );
    }
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn just_does_not_interpolate_backticks() {
    require_just!();
    let src = jf("a := 'value'\nv := `echo {{a}}`\n\nr:\n    @echo '{{v}}'\n");
    assert_eq!(run(&src, &[], &args(&["r"])).stdout, "{{a}}\n");
}

#[test]
fn the_shell_call_uses_the_values() {
    require_just!();
    for (values, bt, expected) in [
        ("a := 'two  words'\n", "`printf '[%s]' {{a}}`", None),
        ("a := 'two  words'\n", "`echo {{a}}`", Some("two  words\n")),
        (
            "a := 'x'\nb := '$HOME;'\n",
            "`echo \"<{{a}}>\" {{b}}`",
            Some("<x> $HOME;\n"),
        ),
        ("a := 'sub'\n", "`cat {{a}}/f`", Some("in sub\n")),
    ] {
        let src = jf(&format!("{values}v := {bt}\n\nr:\n    @echo '{{{{v}}}}'\n"));
        let out = apply(&src, CODE, true);
        let fixed_out = run(&out, &[("sub/f", "in sub\n")], &args(&["r"]));
        assert!(fixed_out.ok(), "{out}\n{fixed_out:?}");
        if let Some(e) = expected {
            assert_eq!(fixed_out.stdout, e, "{out}");
        }
    }
}
