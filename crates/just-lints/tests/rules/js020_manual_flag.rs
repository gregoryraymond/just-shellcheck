//! JS020 manual-flag: a parameter compared with `--name`, instead of a flag
//! declared with `[arg(NAME, long=..., value=...)]`.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS020";

#[test]
fn flags_comparisons_with_options() {
    let src = jf("clean force='':\n    if [ \"{{force}}\" = --force ]; then rm -rf build; fi\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "\"{{force}}\"");
    assert_eq!(d.message, "`force` is compared with `--force`: it is used as a flag");
    assert_eq!(
        d.help.as_deref(),
        Some("make it a flag: `[arg('force', long='force', value='--force')]`")
    );
    assert!(d.fix.is_empty());

    let d = one(&jf("r verbose:\n    [[ -v == {{verbose}} ]] && set -x\n"), CODE);
    assert_eq!(
        d.help.as_deref(),
        Some(
            "make it a flag: `[arg('verbose', short='v', value='-v')]`, and a default (`verbose=''`) to make it optional"
        )
    );
    one(&jf("r dry='':\n    test {{dry}} != --dry-run && make install\n"), CODE);
    one(
        &jf("set positional-arguments\n\nr opt='':\n    [ \"$1\" == '--all' ] && echo all\n"),
        CODE,
    );
}

#[test]
fn one_finding_per_parameter() {
    one(
        &jf("r f='':\n    [ {{f}} = --force ] && a\n    [ {{f}} = --force ] && b\n"),
        CODE,
    );
}

#[test]
fn ignores_other_comparisons() {
    for src in [
        // Not an option.
        jf("r mode='':\n    [ {{mode}} = fast ] && a\n"),
        jf("r mode='':\n    [ {{mode}} = - ] && a\n"),
        jf("r mode='':\n    [ {{mode}} = -abc ] && a\n"),
        // Not a parameter.
        jf("r:\n    [ \"$X\" = --force ] && a\n"),
        // Variadic parameters take several values.
        jf("r *opts:\n    [ \"{{opts}}\" = --force ] && a\n"),
        // Other tests.
        jf("r f='':\n    [ -n {{f}} ] && a\n"),
    ] {
        none(&src, CODE);
    }
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn the_flag_behaves_like_the_comparison() {
    require_just!();
    let original =
        jf("clean force='':\n    @if [ \"{{force}}\" = --force ]; then echo removing; else echo keeping; fi\n");
    let flag = jf(
        "[arg('force', long='force', value='--force')]\nclean force='':\n    @if [ \"{{force}}\" = --force ]; then echo removing; else echo keeping; fi\n",
    );
    for case in [args(&["clean"]), args(&["clean", "--force"])] {
        let (a, b) = both(&original, &flag, &[], &case);
        assert_eq!(a, b);
        assert!(a.ok());
    }
    let (a, _) = both(&original, &flag, &[], &args(&["clean", "--force"]));
    assert_eq!(a.stdout, "removing\n");
}

#[test]
fn short_flags_behave_like_the_comparison() {
    require_just!();
    let body = "    @if [ \"{{v}}\" = -v ]; then echo verbose; else echo quiet; fi\n";
    let original = format!("r v='':\n{body}");
    let flag = format!("[arg('v', short='v', value='-v')]\nr v='':\n{body}");
    for case in [args(&["r"]), args(&["r", "-v"])] {
        let (a, b) = both(&original, &flag, &[], &case);
        assert_eq!(a, b);
    }
}

#[test]
fn a_flag_rejects_values_the_comparison_ignored() {
    require_just!();
    // With the flag, other words are no longer taken as the parameter: what
    // was silently "not forced" is now an error. This is the point.
    let original = jf("clean force='':\n    @[ \"{{force}}\" = --force ] && echo removing || echo keeping\n");
    let flag = jf(
        "[arg('force', long='force', value='--force')]\nclean force='':\n    @[ \"{{force}}\" = --force ] && echo removing || echo keeping\n",
    );
    let (a, b) = both(&original, &flag, &[], &args(&["clean", "--froce"]));
    assert!(a.ok(), "{a:?}");
    assert_eq!(a.stdout, "keeping\n");
    assert!(!b.ok(), "{b:?}");
}
