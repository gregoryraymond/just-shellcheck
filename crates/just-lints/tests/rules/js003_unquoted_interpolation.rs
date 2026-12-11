//! JS003 unquoted-interpolation (pedantic): `{{x}}` pasted into shell code
//! without quoting.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS003";

#[test]
fn flags_unquoted_interpolations() {
    for (body, marked_text) in [
        ("rm -rf {{dir}}", "{{dir}}"),
        ("echo {{ dir }}", "{{ dir }}"),
        ("echo x{{dir}}y", "{{dir}}"),
        ("echo {{dir + '/x'}}", "{{dir + '/x'}}"),
        ("echo {{env('HOME')}}", "{{env('HOME')}}"),
    ] {
        let src = jf(&format!("r dir:\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), marked_text, "{body}");
    }
}

#[test]
fn flags_in_scripts_too() {
    one(&jf("r dir:\n    #!/bin/sh\n    rm -rf {{dir}}\n"), CODE);
    one(&jf("[script]\nr dir:\n    rm -rf {{dir}}\n"), CODE);
}

#[test]
fn ignores_quoted_or_constant_interpolations() {
    for body in [
        "rm -rf \"{{dir}}\"",
        "rm -rf '{{dir}}'",
        "rm -rf {{quote(dir)}}",
        "echo {{'literal'}}",
        "echo {{\"literal\"}}",
        "echo {{42}}",
        "echo \"a $(echo \"{{dir}}\")\"",
        "echo \"$(( 1 + {{n}} ))\"",
        "echo hi # {{dir}}",
    ] {
        none(&jf(&format!("r dir n:\n    {body}\n")), CODE);
    }
}

#[test]
fn command_substitutions_start_a_new_quoting_context() {
    // The outer double quotes do not reach inside `$( )`.
    for body in [
        "echo \"a $(echo {{dir}})\"",
        "echo \"$(basename $(dirname {{dir}}))\"",
        "echo \"$(f (x) {{dir}})\"",
    ] {
        let src = jf(&format!("r dir:\n    {body}\n"));
        assert_eq!(marked(&src, &one(&src, CODE)), "{{dir}}", "{body}");
    }
    // ... and the quotes are back after the `)`.
    none(&jf("r dir:\n    echo \"$(true) {{dir}}\"\n"), CODE);
}

#[test]
fn unquoted_in_substitution_splits_in_just_too() {
    require_just!();
    let src = jf("r x:\n    printf '<%s>' \"$(printf '%s,' {{x}})\"; echo\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r", "a b"]));
    assert_eq!(a.stdout, "<a,b,>\n", "split inside the substitution");
    assert_eq!(b.stdout, "<a b,>\n");
}

#[test]
fn ignores_variables_holding_safe_constants() {
    none(
        &jf("target := 'x86_64-unknown-linux-gnu'\n\nr:\n    cargo build --target {{target}}\n"),
        CODE,
    );
    none(&jf("out := \"dist/v1.2\"\n\nr:\n    ls {{out}}\n"), CODE);
    // Not safe: spaces, globs, empty.
    one(&jf("out := 'my dist'\n\nr:\n    ls {{out}}\n"), CODE);
    one(&jf("out := 'dist/*'\n\nr:\n    ls {{out}}\n"), CODE);
    one(&jf("out := ''\n\nr:\n    ls {{out}}\n"), CODE);
    // Not a constant.
    one(&jf("out := `pwd`\n\nr:\n    ls {{out}}\n"), CODE);
}

#[test]
fn quote_state_spans_continuation_lines() {
    none(&jf("r dir:\n    echo \"a \\\n      {{dir}}\"\n"), CODE);
}

#[test]
fn is_pedantic() {
    let src = jf("r dir:\n    rm -rf {{dir}}\n");
    let d = just_lints::check_source("justfile", &src, &Default::default());
    assert!(d.iter().all(|d| d.code != CODE), "allowed by default");
}

#[test]
fn fix_wraps_in_quote() {
    let src = jf("r dir:\n    rm -rf {{ dir }}/tmp\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("r dir:\n    rm -rf {{quote(dir)}}/tmp\n")
    );
}

#[test]
fn fix_is_the_same_for_plain_words() {
    require_just!();
    let src = jf("r x:\n    printf '<%s>' {{x}}; echo\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &[args(&["r", "plain"]), args(&["r", "a.b-c_d/e"]), args(&["r", "42"])],
    );
}

#[test]
fn fix_keeps_one_argument_one_word() {
    require_just!();
    let src = jf("r x:\n    printf '<%s>' {{x}}; echo\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let files = [("a1", ""), ("a2", "")];
    // Word splitting.
    let (a, b) = both(&src, &out, &files, &args(&["r", "two words"]));
    assert_eq!(a.stdout, "<two><words>\n", "the bug");
    assert_eq!(b.stdout, "<two words>\n", "fixed");
    // Globbing.
    let (a, b) = both(&src, &out, &files, &args(&["r", "a*"]));
    assert_eq!(a.stdout, "<a1><a2>\n");
    assert_eq!(b.stdout, "<a*>\n");
    // Injection.
    let (a, b) = both(&src, &out, &files, &args(&["r", "$(echo pwned)"]));
    assert_eq!(a.stdout, "<pwned>\n");
    assert_eq!(b.stdout, "<$(echo pwned)>\n");
    // Quotes in the value.
    let (a, b) = both(&src, &out, &files, &args(&["r", "it's"]));
    assert!(!a.ok(), "unbalanced quote breaks the original");
    assert_eq!(b.stdout, "<it's>\n");
}

#[test]
fn fix_joins_values_meant_as_several_words() {
    require_just!();
    // Why the fix is maybe-incorrect.
    let src = jf("flags := '-a -b'\n\nr:\n    printf '<%s>' {{flags}}; echo\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    assert_eq!(a.stdout, "<-a><-b>\n");
    assert_eq!(b.stdout, "<-a -b>\n");
}
