//! JS004 noisy-echo: `echo` on a line just prints before running, so the
//! message shows twice.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MachineApplicable;

const CODE: &str = "JS004";

#[test]
fn flags_echo_and_printf() {
    for body in ["echo hello", "printf 'hello\\n'", "-echo hello"] {
        let src = jf(&format!("r:\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(
            marked(&src, &d),
            body.trim_start_matches('-').split(' ').next().unwrap()
        );
    }
}

#[test]
fn flags_at_in_a_quiet_recipe() {
    let src = jf("@r:\n    @echo hello\n");
    let d = one(&src, CODE);
    assert_eq!(
        d.help.as_deref(),
        Some("remove the `@`, which turns echoing back on in a quiet recipe")
    );
}

#[test]
fn ignores_lines_that_are_not_echoed() {
    none(&jf("r:\n    @echo hello\n"), CODE);
    none(&jf("r:\n    -@echo hello\n"), CODE);
    none(&jf("@r:\n    echo hello\n"), CODE);
    none(&jf("set quiet\n\nr:\n    echo hello\n"), CODE);
}

#[test]
fn no_quiet_turns_echoing_back_on() {
    one(&jf("set quiet\n\n[no-quiet]\nr:\n    echo hello\n"), CODE);
}

#[test]
fn ignores_other_commands_and_scripts() {
    none(&jf("r:\n    cargo build\n"), CODE);
    none(&jf("r:\n    x=1 echo hi\n"), CODE);
    none(&jf("r:\n    #!/bin/sh\n    echo hi\n"), CODE);
    none(&jf("[script]\nr:\n    echo hi\n"), CODE);
}

#[test]
fn fix_adds_or_removes_the_at() {
    assert_eq!(
        fixed(&jf("r:\n    echo hi\n"), CODE, MachineApplicable),
        jf("r:\n    @echo hi\n")
    );
    assert_eq!(
        fixed(&jf("r:\n    -echo hi\n"), CODE, MachineApplicable),
        jf("r:\n    @-echo hi\n")
    );
    assert_eq!(
        fixed(&jf("@r:\n    @echo hi\n"), CODE, MachineApplicable),
        jf("@r:\n    echo hi\n")
    );
    assert_eq!(
        fixed(&jf("@r:\n    -@echo hi\n"), CODE, MachineApplicable),
        jf("@r:\n    -echo hi\n")
    );
}

#[test]
fn fix_keeps_stdout_and_drops_the_echoed_command() {
    require_just!();
    for src in [
        jf("r:\n    echo hi\n    printf 'x%s\\n' y\n"),
        jf("r:\n    -echo hi\n    false\n"),
        jf("@r:\n    @echo hi\n"),
    ] {
        let out = fixed(&src, CODE, MachineApplicable);
        same(&src, &out, &[], &[args(&["r"])]);
        let (a, b) = both(&src, &out, &[], &args(&["r"]));
        assert!(a.stderr.contains("echo hi"), "{a:?}");
        assert!(!b.stderr.contains("echo hi"), "{b:?}");
    }
}
