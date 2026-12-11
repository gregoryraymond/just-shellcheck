//! JS019 manual-argument-pattern: a parameter checked against a pattern in
//! the shell, instead of `[arg(NAME, pattern=RE)]`.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS019";

/// The attribute the help suggests.
fn attribute(src: &str) -> String {
    let d = one(src, CODE);
    let help = d.help.expect("help");
    let start = help.find("`[arg(").expect("attribute in help") + 1;
    let end = start + help[start..].find(")]`").expect("end of attribute") + 2;
    help[start..end].to_string()
}

/// Check that `just r VALUE` is accepted by the shell check in `src` exactly
/// when the suggested attribute accepts it.
fn accepts_the_same(src: &str, header: &str, values: &[&str]) {
    let attr = attribute(src);
    let with_attr = format!("{attr}\n{header}\n    @echo accepted\n");
    for v in values {
        let a = run(src, &[], &args(&["r", v]));
        let b = run(&with_attr, &[], &args(&["r", v]));
        assert_eq!(a.ok(), b.ok(), "{v:?}: shell {a:?}\nattribute ({attr}) {b:?}");
    }
}

#[test]
fn flags_case_with_a_rejecting_default() {
    let src = jf(
        "r env:\n    #!/bin/sh\n    case {{env}} in\n      dev|prod) ;;\n      *) echo bad >&2; exit 1 ;;\n    esac\n    deploy {{env}}\n",
    );
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "case");
    assert_eq!(d.message, "this checks `env` against a pattern in the shell");
    assert_eq!(
        d.help.as_deref(),
        Some("use `[arg('env', pattern='dev|prod')]` on the recipe; just rejects other values before anything runs")
    );
    assert!(d.fix.is_empty());
}

#[test]
fn flags_regex_and_grep_checks() {
    let d = one(
        &jf("r n:\n    #!/usr/bin/env bash\n    [[ {{n}} =~ ^[0-9]+$ ]] || exit 1\n"),
        CODE,
    );
    assert!(d.help.unwrap().contains("pattern='[0-9]+'"));
    let d = one(
        &jf("set positional-arguments\n\nr n:\n    #!/usr/bin/env bash\n    if ! [[ $1 =~ ^v ]]; then exit 2; fi\n"),
        CODE,
    );
    assert!(d.help.unwrap().contains("pattern='(?:v).*'"));
    let d = one(&jf("r n:\n    echo {{n}} | grep -Eq '^[a-z]+$' || exit 1\n"), CODE);
    assert!(d.help.unwrap().contains("pattern='[a-z]+'"));
    let d = one(
        &jf("r n:\n    printf '%s' \"{{n}}\" | grep -qxE '[a-z]+' || { echo no; exit 1; }\n"),
        CODE,
    );
    assert!(d.help.unwrap().contains("pattern='[a-z]+'"));
}

#[test]
fn ignores_checks_that_do_not_reject() {
    for src in [
        // The default branch does not exit.
        jf("r env:\n    #!/bin/sh\n    case {{env}} in\n      dev) ;;\n      *) echo other ;;\n    esac\n"),
        // Branches that do something.
        jf("r env:\n    #!/bin/sh\n    case {{env}} in\n      dev) echo d ;;\n      *) exit 1 ;;\n    esac\n"),
        // Not a parameter.
        jf("r:\n    #!/bin/sh\n    case $HOME in\n      /root) ;;\n      *) exit 1 ;;\n    esac\n"),
        // A regex that is not a literal, or the result is not used to stop.
        jf("r n:\n    #!/usr/bin/env bash\n    [[ {{n}} =~ $re ]] || exit 1\n"),
        jf("r n:\n    #!/usr/bin/env bash\n    [[ {{n}} =~ ^[0-9]+$ ]] && echo number\n"),
        jf("r n:\n    #!/usr/bin/env bash\n    [[ {{n}} =~ '^[0-9]+$' ]] || exit 1\n"),
        // grep flags that change the meaning.
        jf("r n:\n    echo {{n}} | grep -Eqi '^[a-z]+$' || exit 1\n"),
        jf("r n:\n    echo {{n}} | grep -q '^[a-z]+$' || exit 1\n"),
        jf("r n:\n    echo {{n}} | grep -Eqv '^[a-z]+$' || exit 1\n"),
    ] {
        none(&src, CODE);
    }
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn case_alternatives_accept_the_same_values() {
    require_just!();
    let src = jf(
        "r env:\n    #!/bin/sh\n    case {{env}} in\n      dev|prod) ;;\n      stage) ;;\n      *) exit 1 ;;\n    esac\n",
    );
    accepts_the_same(
        &src,
        "r env:",
        &["dev", "prod", "stage", "dev2", "xdev", "Dev", "dev|prod", ""],
    );
}

#[test]
fn case_globs_accept_the_same_values() {
    require_just!();
    let src = jf(
        "r v:\n    #!/bin/sh\n    case {{v}} in\n      [0-9]*.[0-9]*) ;;\n      v?) ;;\n      *) exit 1 ;;\n    esac\n",
    );
    accepts_the_same(
        &src,
        "r v:",
        &["1.2", "10.20.3", "1.x", "a1.2", "1-2", "v1", "v", "v12", "1.", ".1"],
    );
    let src = jf("r v:\n    #!/bin/sh\n    case {{v}} in\n      [!a-z]*) ;;\n      *) exit 1 ;;\n    esac\n");
    accepts_the_same(&src, "r v:", &["1", "A", "a", "z9", "-x"]);
}

#[test]
fn regex_matches_accept_the_same_values() {
    require_just!();
    if !have("bash") {
        return;
    }
    for re in ["^[0-9]+$", "[0-9]+", "^v[0-9]", "x$"] {
        let src = jf(&format!(
            "r n:\n    #!/usr/bin/env bash\n    [[ {{{{n}}}} =~ {re} ]] || exit 1\n"
        ));
        accepts_the_same(&src, "r n:", &["12", "1a", "a1", "007", "v1", "xv1", "abx", "x", "a"]);
    }
}

#[test]
fn grep_matches_accept_the_same_values() {
    require_just!();
    for (check, values) in [
        (
            "echo {{n}} | grep -Eq '^[a-z]+$' || exit 1",
            &["abc", "ab1", "A", "x"][..],
        ),
        (
            "printf '%s\\n' {{n}} | grep -Eqx 'v[0-9]+' || exit 1",
            &["v1", "v12", "xv1", "v1x", "v"][..],
        ),
        (
            "echo {{n}} | grep -Eq 'foo' || exit 1",
            &["foo", "afoob", "fo", "FOO"][..],
        ),
    ] {
        let src = jf(&format!("r n:\n    {check}\n"));
        accepts_the_same(&src, "r n:", values);
    }
}

#[test]
fn just_reports_a_mismatch_before_running_anything() {
    require_just!();
    let src = jf("[arg('n', pattern='[0-9]+')]\nr n:\n    @echo ran\n");
    let out = run(&src, &[], &args(&["r", "x12"]));
    assert!(!out.ok());
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("does not match pattern"), "{}", out.stderr);
}
