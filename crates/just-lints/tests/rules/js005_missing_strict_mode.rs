//! JS005 missing-strict-mode (pedantic): a shebang or `[script]` recipe
//! without `set -e` keeps going after a failure (unlike linewise recipes).

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS005";

#[test]
fn flags_shebang_scripts() {
    for shebang in [
        "#!/bin/sh",
        "#!/usr/bin/env bash",
        "#!/bin/bash -x",
        "#!/usr/bin/env -S bash -x",
    ] {
        let src = jf(&format!("r:\n    {shebang}\n    false\n    echo after\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), shebang);
        assert_eq!(d.message, "this script keeps running after a command fails");
    }
}

#[test]
fn flags_script_recipes_with_a_lax_interpreter() {
    let src = jf("[script('bash')]\nr:\n    false\n");
    let d = one(&src, CODE);
    assert_eq!(d.line, 2);
    assert_eq!(marked(&src, &d), "r");
    one(
        &jf("set script-interpreter := ['bash']\n\n[script]\nr:\n    false\n"),
        CODE,
    );
}

#[test]
fn ignores_scripts_that_stop_on_errors() {
    for body in [
        "#!/bin/sh -e\n    false",
        "#!/bin/sh -eu\n    false",
        "#!/usr/bin/env -S bash -euo pipefail\n    false",
        "#!/bin/bash -o errexit\n    false",
        "#!/bin/sh\n    set -e\n    false",
        "#!/bin/sh\n    set -eu\n    false",
        "#!/usr/bin/env bash\n    set -euxo pipefail\n    false",
        "#!/bin/sh\n    set -o errexit\n    false",
    ] {
        none(&jf(&format!("r:\n    {body}\n")), CODE);
    }
    // `[script]` defaults to `sh -eu`.
    none(&jf("[script]\nr:\n    false\n"), CODE);
    none(&jf("[script('bash', '-e')]\nr:\n    false\n"), CODE);
}

#[test]
fn ignores_linewise_recipes() {
    none(&jf("r:\n    false\n    echo after\n"), CODE);
}

#[test]
fn suggestion_follows_the_shell() {
    let bash = one(&jf("r:\n    #!/usr/bin/env bash\n    false\n"), CODE);
    assert_eq!(
        bash.help.as_deref(),
        Some("add `set -euo pipefail` at the top of the script")
    );
    let sh = one(&jf("r:\n    #!/bin/sh\n    false\n"), CODE);
    assert_eq!(sh.help.as_deref(), Some("add `set -eu` at the top of the script"));
}

#[test]
fn fix_inserts_set_after_the_shebang() {
    let src = jf("r:\n    #!/usr/bin/env bash\n    false\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("r:\n    #!/usr/bin/env bash\n    set -euo pipefail\n    false\n")
    );
}

#[test]
fn fix_stops_at_the_first_failure() {
    require_just!();
    let src = jf("r:\n    #!/bin/sh\n    echo before\n    false\n    echo after\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    assert!(a.ok(), "the bug: the failure is ignored");
    assert_eq!(a.stdout, "before\nafter\n");
    assert!(!b.ok(), "fixed: the recipe fails");
    assert_eq!(b.stdout, "before\n");
}

#[test]
fn fix_keeps_scripts_that_succeed() {
    require_just!();
    let src = jf("r x='1':\n    #!/usr/bin/env bash\n    for i in 1 2; do echo \"$i {{x}}\"; done\n    true | cat\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &[args(&["r"]), args(&["r", "2"])]);
}

#[test]
fn fix_catches_failures_inside_pipelines_in_bash() {
    require_just!();
    let src = jf("r:\n    #!/usr/bin/env bash\n    false | cat\n    echo after\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    assert_eq!(a.stdout, "after\n");
    assert!(!b.ok() && b.stdout.is_empty(), "pipefail: {b:?}");
}

#[test]
fn fix_makes_unset_variables_errors() {
    require_just!();
    // `-u` is part of the fix: a typo in a variable name now fails.
    let src = jf("r:\n    #!/bin/sh\n    echo \"[$TYPO]\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    assert_eq!(a.stdout, "[]\n");
    assert!(!b.ok());
}
