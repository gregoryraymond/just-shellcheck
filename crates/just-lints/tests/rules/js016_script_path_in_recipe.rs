//! JS016 script-path-in-recipe: `$0` / `BASH_SOURCE` in shebang and
//! `[script]` recipes name the temporary file just runs.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MachineApplicable;

const CODE: &str = "JS016";

#[test]
fn flags_directory_idioms_with_a_fix() {
    for idiom in [
        "$(dirname \"$0\")",
        "$(dirname $0)",
        "$(dirname -- \"$0\")",
        "$(dirname \"${0}\")",
        "$(dirname \"${BASH_SOURCE[0]}\")",
        "$(dirname \"$BASH_SOURCE\")",
        "$(cd \"$(dirname \"$0\")\" && pwd)",
        "$(cd -- \"$(dirname -- \"${BASH_SOURCE[0]}\")\" &> /dev/null && pwd -P)",
        "$(cd \"$(dirname \"$0\")\" >/dev/null 2>&1 && pwd)",
        "$(dirname \"$(realpath \"$0\")\")",
        "$(dirname \"$(readlink -f \"$0\")\")",
    ] {
        let src = jf(&format!("r:\n    #!/usr/bin/env bash\n    here=\"{idiom}\"\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), idiom);
        assert!(
            d.message
                .ends_with("is a temporary directory: just runs this recipe from a temporary file")
        );
        assert!(!d.fix.is_empty(), "{idiom}");
    }
}

#[test]
fn flags_other_uses_without_a_fix() {
    for (body, text) in [
        ("echo \"$0\"", "$0"),
        ("name=\"${0##*/}\"", "${0##*/}"),
        ("src=\"${BASH_SOURCE[0]}\"", "${BASH_SOURCE[0]}"),
        ("cp \"$0\" backup.sh", "$0"),
        ("echo \"$(basename \"$0\")\"", "$0"),
    ] {
        let src = jf(&format!("r:\n    #!/bin/bash\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), text, "{body}");
        assert!(d.fix.is_empty());
        assert!(
            d.message
                .ends_with("is a temporary file: just runs this recipe from a temporary file")
        );
    }
}

#[test]
fn flags_script_recipes() {
    one(&jf("[script]\nr:\n    cd \"$(dirname \"$0\")\"\n"), CODE);
    one(&jf("[script('bash')]\nr:\n    echo \"$0\"\n"), CODE);
}

#[test]
fn ignores_linewise_recipes_and_other_text() {
    for src in [
        // `$0` is `sh` here, and `dirname sh` is `.`.
        jf("r:\n    cd \"$(dirname \"$0\")\" && ls\n"),
        jf("r:\n    #!/bin/sh\n    echo '$0'\n"),
        jf("r:\n    #!/bin/sh\n    echo \\$0\n"),
        jf("r:\n    #!/bin/sh\n    echo hi # $0\n"),
        jf("r:\n    #!/bin/sh\n    echo $10 $01x\n"),
        jf("r:\n    #!/bin/sh\n    f() { echo \"$1\"; }\n"),
        // Not a shell script.
        jf("r:\n    #!/usr/bin/env python3\n    import sys; print(sys.argv[0])\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn fix_uses_source_directory() {
    let src = jf(
        "r:\n    #!/usr/bin/env bash\n    here=\"$(cd \"$(dirname \"${BASH_SOURCE[0]}\")\" && pwd)\"\n    \"$here/x.sh\"\n",
    );
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("r:\n    #!/usr/bin/env bash\n    here=\"{{source_directory()}}\"\n    \"$here/x.sh\"\n")
    );
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn the_original_finds_a_temporary_directory_and_the_fix_the_justfile_one() {
    require_just!();
    for idiom in ["$(dirname \"$0\")", "$(cd \"$(dirname \"${BASH_SOURCE[0]}\")\" && pwd)"] {
        let src = jf(&format!("r:\n    #!/usr/bin/env bash\n    cat \"{idiom}/data.txt\"\n"));
        let out = fixed(&src, CODE, MachineApplicable);
        let files = [("data.txt", "found\n")];
        let (a, b) = both(&src, &out, &files, &args(&["r"]));
        assert!(!a.ok(), "the bug: no data.txt in the temporary directory: {a:?}");
        assert_eq!((b.ok(), b.stdout.as_str()), (true, "found\n"));
        // Also when run from a subdirectory, or with a working directory set.
        let (_, b) = both(
            &src,
            &out,
            &[("data.txt", "found\n"), ("sub/", "")],
            &args(&["r"]).from("sub"),
        );
        assert_eq!(b.stdout, "found\n");
    }
}

#[test]
fn source_directory_is_the_imported_files_directory() {
    require_just!();
    let src = jf("import 'tools/tools.just'\n");
    let tools = jf("r:\n    #!/bin/sh\n    cat \"$(dirname \"$0\")/data.txt\"\n");
    let tools_fixed = fixed(&tools, CODE, MachineApplicable);
    let files = [
        ("tools/tools.just", tools_fixed.as_str()),
        ("tools/data.txt", "tools\n"),
        ("data.txt", "root\n"),
    ];
    let o = run(&src, &files, &args(&["r"]));
    assert_eq!(o.stdout, "tools\n", "{o:?}");
}

#[test]
fn script_recipes_behave_the_same_way() {
    require_just!();
    let src = jf("[script]\nr:\n    cat \"$(dirname \"$0\")/data.txt\"\n");
    let out = fixed(&src, CODE, MachineApplicable);
    let (a, b) = both(&src, &out, &[("data.txt", "found\n")], &args(&["r"]));
    assert!(!a.ok());
    assert_eq!(b.stdout, "found\n");
}

#[test]
fn linewise_dollar_zero_really_is_the_shell() {
    require_just!();
    // Why linewise recipes are not flagged.
    let o = run(&jf("r:\n    @echo \"$0 $(dirname \"$0\")\"\n"), &[], &args(&["r"]));
    // `sh .` here; Git Bash on Windows gives its own path, `/usr/bin/bash /usr/bin`.
    let (zero, dir) = o.stdout.trim_end().split_once(' ').expect("two words");
    let shell = zero.rsplit('/').next().unwrap();
    assert!(["sh", "bash", "dash"].contains(&shell), "$0 is the shell: {o:?}");
    assert!(!dir.contains("$ROOT"), "not the justfile's directory: {o:?}");
}
