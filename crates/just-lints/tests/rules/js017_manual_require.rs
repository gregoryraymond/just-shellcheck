//! JS017 manual-require: `command -v tool || exit` instead of `require()`.
//! Help only, no fix.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS017";

#[test]
fn flags_installed_checks_that_exit() {
    for (line, cmd) in [
        ("command -v jq >/dev/null || exit 1", "command"),
        (
            "command -v jq > /dev/null 2>&1 || { echo 'install jq'; exit 1; }",
            "command",
        ),
        ("command -v jq &>/dev/null || exit 1", "command"),
        ("which jq || exit 1", "which"),
        ("hash jq 2>/dev/null || { echo no jq >&2; exit 1; }", "hash"),
        ("type jq >/dev/null 2>&1 || exit 1", "type"),
        ("type -p jq || exit 1", "type"),
        ("command -v 'jq' >/dev/null || exit 127", "command"),
    ] {
        let src = jf(&format!("r:\n    {line}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), cmd, "{line}");
        assert_eq!(d.message, "this checks that `jq` is installed, then exits");
        assert_eq!(
            d.help.as_deref(),
            Some("run it as `{{quote(require('jq'))}}`, which stops with an error when `jq` is not on PATH")
        );
        assert!(d.fix.is_empty());
    }
}

#[test]
fn flags_negated_ifs_in_scripts() {
    one(
        &jf("r:\n    #!/bin/sh\n    if ! command -v jq >/dev/null; then\n      echo 'need jq'\n      exit 1\n    fi\n"),
        CODE,
    );
    one(&jf("r:\n    if ! hash jq 2>/dev/null; then exit 1; fi\n"), CODE);
}

#[test]
fn ignores_optional_tools_and_other_text() {
    for line in [
        // Optional: a fallback, not an exit.
        "if command -v jq >/dev/null; then jq . f; else cat f; fi",
        "command -v jq >/dev/null && jq . f",
        "command -v jq || echo 'jq is missing'",
        // Not a literal name.
        "command -v \"$TOOL\" >/dev/null || exit 1",
        "command -v {{tool}} >/dev/null || exit 1",
        // Other commands.
        "command jq . f || exit 1",
        "echo which jq || exit 1",
        "type -t jq || exit 1",
    ] {
        none(&jf(&format!("r tool:\n    {line}\n")), CODE);
    }
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn require_behaves_like_the_check() {
    require_just!();
    for tool in ["sh", "definitely-not-installed-tool"] {
        let shell = jf(&format!(
            "r:\n    @command -v {tool} >/dev/null || {{ echo 'missing'; exit 1; }}\n    @{tool} -c 'echo ran'\n"
        ));
        let suggested = jf(&format!("r:\n    @{{{{quote(require('{tool}'))}}}} -c 'echo ran'\n"));
        let (a, b) = both(&shell, &suggested, &[], &args(&["r"]));
        assert_eq!(a.ok(), b.ok(), "{tool}: {a:?} {b:?}");
        if a.ok() {
            assert_eq!(a.stdout, b.stdout);
        } else {
            assert!(
                b.stderr.contains(&format!("could not find executable `{tool}`")),
                "{}",
                b.stderr
            );
        }
    }
}

#[test]
fn require_is_evaluated_when_the_line_runs() {
    require_just!();
    let src = jf("r:\n    @echo first\n    @{{require('definitely-not-installed-tool')}}\n");
    let o = run(&src, &[], &args(&["r"]));
    assert_eq!((o.ok(), o.stdout.as_str()), (false, "first\n"));
}

#[test]
fn a_top_level_require_stops_every_recipe() {
    require_just!();
    // Why the help suggests the inline form.
    let src = jf("jq := require('definitely-not-installed-tool')\n\nother:\n    @echo other\n");
    assert!(!run(&src, &[], &args(&["other"])).ok());
    let lazy = format!("set lazy\n{src}");
    assert_eq!(run(&lazy, &[], &args(&["other"])).stdout, "other\n");
}
