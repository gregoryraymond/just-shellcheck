//! JS006 parameter-not-exported: `$name` for a recipe parameter that is not
//! exported, so the shell sees an unset variable.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MachineApplicable;

const CODE: &str = "JS006";

#[test]
fn flags_shell_references_to_parameters() {
    for (body, marked_text) in [
        ("echo $target", "$target"),
        ("echo \"${target}\"", "${target}"),
        ("echo ${target:-x}", "${target:-x}"),
    ] {
        let src = jf(&format!("deploy target:\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), marked_text, "{body}");
        assert_eq!(
            d.message,
            "`target` is a recipe parameter, but it is not exported to the shell"
        );
    }
}

#[test]
fn flags_in_scripts_and_variadic_parameters() {
    one(&jf("r +files:\n    #!/bin/sh\n    ls $files\n"), CODE);
    one(&jf("[script]\nr name:\n    echo $name\n"), CODE);
}

#[test]
fn ignores_exported_parameters() {
    none(&jf("r $target:\n    echo $target\n"), CODE);
    none(&jf("r +$files:\n    ls $files\n"), CODE);
    none(&jf("set export\n\nr target:\n    echo $target\n"), CODE);
}

#[test]
fn ignores_variables_the_script_sets() {
    none(&jf("r name:\n    name=x; echo $name\n"), CODE);
    none(&jf("r name:\n    #!/bin/sh\n    read name\n    echo $name\n"), CODE);
    none(&jf("r f:\n    for f in a b; do echo $f; done\n"), CODE);
}

#[test]
fn ignores_other_text() {
    none(&jf("r target:\n    echo {{target}}\n"), CODE);
    none(&jf("r target:\n    echo '$target'\n"), CODE);
    none(&jf("r target:\n    echo $targets\n"), CODE);
    none(&jf("r target:\n    echo \\$target\n"), CODE);
}

#[test]
fn fix_exports_the_parameter() {
    for (header, fixed_header) in [
        ("r target:", "r $target:"),
        ("r a target='x':", "r a $target='x':"),
        ("r +target:", "r +$target:"),
        ("r *target:", "r *$target:"),
        ("r target: dep", "r $target: dep"),
    ] {
        let src = jf(&format!("dep:\n\n{header}\n    echo $target\n"));
        let out = fixed(&src, CODE, MachineApplicable);
        assert_eq!(
            out,
            jf(&format!("dep:\n\n{fixed_header}\n    echo $target\n")),
            "{header}"
        );
    }
}

#[test]
fn fix_does_not_touch_a_similar_name() {
    let src = jf("r target_dir target:\n    echo $target\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("r target_dir $target:\n    echo $target\n")
    );
}

#[test]
fn fix_passes_the_value() {
    require_just!();
    let src = jf("r target='dflt':\n    echo \"[${target-unset}]\"\n");
    let out = fixed(&src, CODE, MachineApplicable);
    for (case, want_before, want_after) in [
        (args(&["r", "x y"]), "[unset]\n", "[x y]\n"),
        (args(&["r"]), "[unset]\n", "[dflt]\n"),
        (args(&["r", ""]), "[unset]\n", "[]\n"),
    ] {
        let (a, b) = both(&src, &out, &[], &case);
        assert_eq!(a.stdout, want_before, "the bug, {case}");
        assert_eq!(b.stdout, want_after, "fixed, {case}");
    }
}

#[test]
fn fix_passes_variadic_values_space_joined() {
    require_just!();
    let src = jf("r +files:\n    echo \"[${files-unset}]\"\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let (_, b) = both(&src, &out, &[], &args(&["r", "a", "b c"]));
    assert_eq!(b.stdout, "[a b c]\n");
}
