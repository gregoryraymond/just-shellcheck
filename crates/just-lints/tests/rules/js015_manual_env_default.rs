//! JS015 manual-env-default (pedantic): `${VAR:-word}` for an environment
//! variable instead of just's `env()`.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS015";

#[test]
fn flags_environment_fallbacks() {
    for (exp, call) in [
        ("${REGION:-eu-west-1}", Some("env('REGION', 'eu-west-1')")),
        ("${REGION-eu-west-1}", Some("env('REGION', 'eu-west-1')")),
        ("${REGION:-}", Some("env('REGION', '')")),
        ("${REGION:-a b}", Some("env('REGION', 'a b')")),
        ("${REGION:?}", Some("env('REGION')")),
        ("${REGION?must be set}", Some("env('REGION')")),
        ("${_X:-1}", Some("env('_X', '1')")),
        ("${REGION:-$OTHER}", None),
        ("${REGION:-'q'}", None),
    ] {
        let src = jf(&format!("r:\n    echo \"{exp}\"\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), exp);
        assert_eq!(d.message, format!("`{exp}` reads the environment in the shell"));
        match call {
            Some(c) => assert_eq!(
                d.help,
                Some(format!("use `{{{{{c}}}}}`, or a variable: `x := {c}`")),
                "{exp}"
            ),
            None => assert!(d.fix.is_empty(), "{exp}"),
        }
    }
}

#[test]
fn ignores_what_is_not_the_environment() {
    for src in [
        // Parameters (JS007 / JS006 cover them).
        jf("[positional-arguments]\nr name='':\n    echo \"${1:-x}\"\n"),
        jf("r $name='':\n    echo \"${name:-x}\"\n"),
        jf("r name='':\n    echo \"${name:-x}\"\n"),
        // Exported just variables.
        jf("export REGION := 'x'\n\nr:\n    echo \"${REGION:-y}\"\n"),
        jf("set export\nREGION := 'x'\n\nr:\n    echo \"${REGION:-y}\"\n"),
        // Set by the script itself.
        jf("r:\n    #!/bin/sh\n    REGION=$(cat f)\n    echo \"${REGION:-y}\"\n"),
        // Other operators and forms.
        jf("r:\n    echo \"${REGION:+set}\"\n"),
        jf("r:\n    echo \"${REGION:=x}\"\n"),
        jf("r:\n    echo \"$REGION\"\n"),
        jf("r:\n    echo '${REGION:-x}'\n"),
    ] {
        none(&src, CODE);
    }
    // Backticks are evaluated by just itself.
    none(&jf("x := `echo ${REGION:-y}`\n"), CODE);
}

#[test]
fn is_pedantic() {
    let src = jf("r:\n    echo \"${REGION:-x}\"\n");
    let d = just_lints::check_source("justfile", &src, &Default::default());
    assert!(d.iter().all(|d| d.code != CODE));
}

#[test]
fn fix_uses_env() {
    let src = jf("deploy:\n    ./deploy.sh --region \"${AWS_REGION:-eu-west-1}\" --key \"${KEY:?}\"\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("deploy:\n    ./deploy.sh --region \"{{env('AWS_REGION', 'eu-west-1')}}\" --key \"{{env('KEY')}}\"\n")
    );
}

// ---- behaviour -----------------------------------------------------------

fn env_cases(var: &str, values: &[&str]) -> Vec<Case> {
    let mut v = vec![args(&["r"])];
    v.extend(values.iter().map(|val| args(&["r"]).env(var, val)));
    v
}

#[test]
fn dash_matches_env_with_a_default() {
    require_just!();
    let src = jf("r:\n    @printf '<%s>\\n' \"${REGION-eu west}\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &env_cases("REGION", &["us-east-1", "", "a b", "*", "-n"]),
    );
}

#[test]
fn colon_dash_differs_only_for_a_set_but_empty_variable() {
    require_just!();
    let src = jf("r:\n    @printf '<%s>\\n' \"${REGION:-eu-west-1}\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &env_cases("REGION", &["us-east-1", "a b", "*"]));
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("REGION", ""));
    assert_eq!(a.stdout, "<eu-west-1>\n");
    assert_eq!(b.stdout, "<>\n", "env() keeps an empty value");
}

#[test]
fn values_with_shell_syntax_are_read_by_the_shell_after_the_fix() {
    require_just!();
    let src = jf("r:\n    @printf '<%s>\\n' \"${REGION-x}\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("REGION", "$HOME").env("HOME", "/h"));
    assert_eq!(a.stdout, "<$HOME>\n");
    assert_eq!(b.stdout, "</h>\n");
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("REGION", "a\"b"));
    assert_eq!(a.stdout, "<a\"b>\n");
    assert!(!b.ok(), "the quote ends the string: {b:?}");
}

#[test]
fn required_variable_fails_both_when_unset() {
    require_just!();
    let src = jf("r:\n    @echo start\n    @printf '<%s>\\n' \"${KEY:?}\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[],
        &[args(&["r"]).env("KEY", "k"), args(&["r"]).env("KEY", "a b")],
    );
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    // The shell's status varies (dash and bash: 2, macOS's sh: 127); just's is 1.
    assert!(matches!(a.status, Some(n) if n != 0), "the shell fails: {a:?}");
    assert_eq!(b.status, Some(1), "just fails with its own status");
    assert_eq!(a.stdout, "start\n", "the shell got as far as the line");
    assert_eq!(b.stdout, "start\n", "just evaluates the line when it runs it");
    // Set but empty: `:?` refuses, env() accepts.
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("KEY", ""));
    assert!(!a.ok());
    assert_eq!(b.stdout, "start\n<>\n");
}

#[test]
fn dotenv_values_reach_both() {
    require_just!();
    let src = format!(
        "set dotenv-load\n\n{}",
        jf("r:\n    @printf '<%s>\\n' \"${REGION:-x}\"\n")
    );
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[(".env", "REGION=from-dotenv\n")],
        &[args(&["r"]), args(&["r"]).env("REGION", "env")],
    );
}
