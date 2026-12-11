//! JS001 line-state-lost: shell state set on one recipe line is gone on the
//! next, because just runs every line in a new shell.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MachineApplicable;

const CODE: &str = "JS001";

#[test]
fn flags_each_kind_of_state() {
    for (line, marked_text) in [
        ("cd sub", "cd"),
        ("pushd sub", "pushd"),
        ("popd", "popd"),
        ("export FOO=1", "export"),
        ("unset FOO", "unset"),
        ("source ./env.sh", "source"),
        (". ./env.sh", "."),
        ("set -e", "set"),
        ("shopt -s nullglob", "shopt"),
        ("alias ll='ls -l'", "alias"),
        ("umask 077", "umask"),
        ("ulimit -n 1024", "ulimit"),
        ("declare -x FOO=1", "declare"),
        ("readonly FOO=1", "readonly"),
        ("FOO=1", "FOO"),
        ("FOO=1 BAR=2", "FOO"),
    ] {
        let src = jf(&format!("r:\n    {line}\n    echo done\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), marked_text, "{line}");
        assert_eq!(d.line, 2);
        assert!(
            d.message.ends_with("just runs each recipe line in a new shell"),
            "{}",
            d.message
        );
    }
}

#[test]
fn messages_name_what_is_lost() {
    let d = one(&jf("r:\n    cd sub\n    ls\n"), CODE);
    assert_eq!(
        d.message,
        "`cd` only changes the directory for this line: just runs each recipe line in a new shell"
    );
    let d = one(&jf("r:\n    FOO=1\n    ls\n"), CODE);
    assert_eq!(
        d.message,
        "this assignment only affects this line: just runs each recipe line in a new shell"
    );
}

#[test]
fn ignores_state_used_on_the_same_line() {
    none(&jf("r:\n    cd sub && make\n    echo done\n"), CODE);
    none(&jf("r:\n    cd sub; make\n    echo done\n"), CODE);
    none(&jf("r:\n    export FOO=1 && ./run\n    echo done\n"), CODE);
    none(&jf("r:\n    FOO=1 ./run\n    echo done\n"), CODE);
}

#[test]
fn ignores_the_last_line_and_lone_set() {
    // Nothing follows, so nothing is lost.
    none(&jf("r:\n    echo start\n    cd sub\n"), CODE);
    // `set` alone only prints variables.
    none(&jf("r:\n    set\n    echo done\n"), CODE);
}

#[test]
fn ignores_scripts() {
    none(&jf("r:\n    #!/bin/sh\n    cd sub\n    pwd\n"), CODE);
    none(&jf("[script]\nr:\n    cd sub\n    pwd\n"), CODE);
}

#[test]
fn ignores_the_next_recipe() {
    none(&jf("a:\n    echo a\n    cd sub\n\nb:\n    pwd\n"), CODE);
}

#[test]
fn joins_with_the_next_line() {
    let src = jf("r:\n    cd sub\n    pwd\n");
    let d = one(&src, CODE);
    assert_eq!(d.help.as_deref(), Some("run both in one shell: `cd sub && pwd`"));
    assert_eq!(fixed(&src, CODE, MachineApplicable), jf("r:\n    cd sub && pwd\n"));
}

#[test]
fn chains_a_run_of_lines() {
    let src = jf("r:\n    cd sub\n    export FOO=1\n    echo $FOO\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("r:\n    cd sub && export FOO=1 && echo $FOO\n")
    );
}

#[test]
fn does_not_join_lines_with_prefixes_or_continuations() {
    for src in [
        jf("r:\n    cd sub\n    @pwd\n"),
        jf("r:\n    cd sub\n    -pwd\n"),
        jf("r:\n    cd sub\n    ls \\\n      -l\n"),
    ] {
        let d = one(&src, CODE);
        assert!(d.fix.is_empty(), "{src}");
        assert!(d.help.unwrap().contains("[working-directory]"));
    }
}

#[test]
fn fix_makes_the_directory_change_stick() {
    require_just!();
    let src = jf("r:\n    cd sub\n    pwd\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let files = [("sub/", "")];
    let (a, b) = both(&src, &out, &files, &args(&["r"]));
    assert!(a.ok() && b.ok());
    assert!(!a.stdout.trim_end().ends_with("/sub"), "the bug: {a:?}");
    assert!(b.stdout.trim_end().ends_with("/sub"), "fixed: {b:?}");
}

#[test]
fn fix_makes_exports_and_assignments_stick() {
    require_just!();
    for first in ["export FOO=bar", "FOO=bar"] {
        let src = jf(&format!("r:\n    {first}\n    echo \"[${{FOO-}}]\"\n"));
        let out = fixed(&src, CODE, MachineApplicable);
        let (a, b) = both(&src, &out, &[], &args(&["r"]));
        assert_eq!(a.stdout, "[]\n", "the bug");
        assert_eq!(b.stdout, "[bar]\n", "fixed");
    }
}

#[test]
fn fix_keeps_failure_behaviour() {
    require_just!();
    // A failing `cd` stopped the recipe before; with `&&` it still does.
    let src = jf("r:\n    cd missing\n    echo after\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    assert!(!a.ok() && !b.ok());
    assert_eq!(a.stdout, b.stdout);
}
