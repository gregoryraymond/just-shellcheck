//! JS014 manual-confirm: a yes/no `read -p` prompt instead of `[confirm]`.
//! Help only, no fix.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS014";

#[test]
fn flags_yes_no_prompts() {
    for (line, clean) in [
        ("read -p 'Are you sure? [y/N] ' ans", "Are you sure?"),
        ("read -rp \"Continue? (y/n) \" ans", "Continue?"),
        (
            "read -r -p 'Really delete everything?' ans",
            "Really delete everything?",
        ),
        ("read -p 'Proceed [Y/n]: ' ans", "Proceed"),
        ("read -p 'Deploy to prod? yes/no ' ans", "Deploy to prod?"),
        ("read -p 'Wipe the database? [YES/NO]: ' ans", "Wipe the database?"),
    ] {
        let src = jf(&format!(
            "deploy:\n    #!/usr/bin/env bash\n    {line}\n    [ \"$ans\" = y ] || exit 1\n"
        ));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), "read");
        assert_eq!(d.message, "a yes/no prompt in the shell");
        let help = d.help.unwrap();
        assert!(help.contains(&format!("[confirm('{clean}')]")), "{line}: {help}");
        assert!(help.contains("just --yes"));
        assert!(d.fix.is_empty());
    }
}

#[test]
fn flags_after_an_operator() {
    one(
        &jf("deploy:\n    echo hi && read -p 'Sure? ' a && [ \"$a\" = y ]\n"),
        CODE,
    );
}

#[test]
fn ignores_other_reads() {
    for line in [
        "read -p 'Name: ' name",
        "read -p 'Version? ' v",
        "read line",
        "read -r -s password",
        "echo read -p 'sure?'",
        "echo 'read -p sure?'",
        "# read -p 'sure?' x",
    ] {
        none(&jf(&format!("deploy:\n    #!/bin/bash\n    {line}\n")), CODE);
    }
}

#[test]
fn confirm_attribute_does_what_the_prompt_did() {
    require_just!();
    // What the help suggests, checked against the shell version.
    let shell = jf(
        "deploy:\n    #!/usr/bin/env bash\n    read -p 'Are you sure? [y/N] ' ans\n    [ \"$ans\" = y ] || exit 1\n    echo deployed\n",
    );
    let just = jf("[confirm('Are you sure?')]\ndeploy:\n    @echo deployed\n");
    for (input, ok) in [("y\n", true), ("n\n", false), ("", false)] {
        let case = args(&["deploy"]).stdin(input);
        let (a, b) = both(&shell, &just, &[], &case);
        assert_eq!((a.ok(), b.ok()), (ok, ok), "input {input:?}: {a:?} {b:?}");
        assert_eq!(a.stdout, b.stdout, "input {input:?}");
    }
    // `--yes` answers it.
    let b = run(&just, &[], &args(&["--yes", "deploy"]));
    assert_eq!((b.ok(), b.stdout.as_str()), (true, "deployed\n"));
}
