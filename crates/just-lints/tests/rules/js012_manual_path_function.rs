//! JS012 manual-path-function: `$(basename X)`, `$(dirname X)`,
//! `$(realpath X)`, `$(pwd)` on values just knows.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS012";

#[test]
fn flags_path_commands_on_known_values() {
    for (body, text, call) in [
        (
            "echo \"$(basename \"{{f}}\")\"",
            "$(basename \"{{f}}\")",
            "file_name(f)",
        ),
        ("echo \"$(basename {{f}})\"", "$(basename {{f}})", "file_name(f)"),
        (
            "echo \"$(dirname \"{{f}}\")\"",
            "$(dirname \"{{f}}\")",
            "parent_directory(f)",
        ),
        (
            "echo \"$(realpath \"{{f}}\")\"",
            "$(realpath \"{{f}}\")",
            "canonicalize(f)",
        ),
        (
            "echo \"$(readlink -f \"{{f}}\")\"",
            "$(readlink -f \"{{f}}\")",
            "canonicalize(f)",
        ),
        (
            "echo \"$(basename src/main.rs)\"",
            "$(basename src/main.rs)",
            "file_name('src/main.rs')",
        ),
        (
            "echo \"$(dirname 'a b/c')\"",
            "$(dirname 'a b/c')",
            "parent_directory('a b/c')",
        ),
        (
            "echo \"$(basename {{f + '.x'}})\"",
            "$(basename {{f + '.x'}})",
            "file_name(f + '.x')",
        ),
        ("echo \"$(pwd)\"", "$(pwd)", "justfile_directory()"),
        ("echo \"$PWD\"", "$PWD", "justfile_directory()"),
        ("echo \"${PWD}/x\"", "${PWD}", "justfile_directory()"),
    ] {
        let src = jf(&format!("r f:\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), text, "{body}");
        assert_eq!(d.message, format!("`{text}` computes a path just can compute"));
        assert_eq!(d.help, Some(format!("use `{{{{{call}}}}}`")), "{body}");
    }
}

#[test]
fn no_cd_recipes_use_the_invocation_directory() {
    let d = one(&jf("[no-cd]\nr:\n    echo \"$(pwd)\"\n"), CODE);
    assert_eq!(d.help.as_deref(), Some("use `{{invocation_directory()}}`"));
}

#[test]
fn ignores_values_the_shell_computes() {
    for body in [
        "echo \"$(basename \"$f\")\"",
        "echo \"$(basename $1)\"",
        "echo \"$(basename {{f}}x)\"",
        "echo \"$(basename a b)\"",
        "echo \"$(basename -s .rs {{f}})\"",
        "echo \"$(dirname -- {{f}})\"",
        "echo \"$(basename $(pwd))\"",
        "echo \"$(realpath -e {{f}})\"",
        "echo \"$(readlink {{f}})\"",
        "echo \"$(pwd -P)\"",
        "echo \"${PWD:-x}\"",
        "echo '$(pwd)'",
        "echo hi # $(pwd)",
        "pwd",
    ] {
        none(&jf(&format!("r f:\n    {body}\n")), CODE);
    }
}

#[test]
fn ignores_the_directory_when_the_recipe_moves() {
    for src in [
        jf("r:\n    #!/bin/sh\n    cd sub\n    echo \"$(pwd)\"\n"),
        jf("[working-directory('sub')]\nr:\n    echo \"$(pwd)\"\n"),
        jf("set working-directory := 'sub'\n\nr:\n    echo \"$(pwd)\"\n"),
        // canonicalize() resolves against the justfile's directory regardless.
        jf("[working-directory('sub')]\nr f:\n    echo \"$(realpath {{f}})\"\n"),
        jf("[no-cd]\nr f:\n    echo \"$(realpath {{f}})\"\n"),
    ] {
        none(&src, CODE);
    }
    // basename and dirname do not depend on the directory.
    one(
        &jf("[working-directory('sub')]\nr f:\n    echo \"$(basename {{f}})\"\n"),
        CODE,
    );
}

#[test]
fn fix_replaces_the_substitution() {
    let src = jf("pkg f:\n    tar czf \"$(basename {{f}}).tgz\" -C \"$(pwd)\" {{f}}\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("pkg f:\n    tar czf \"{{file_name(f)}}.tgz\" -C \"{{justfile_directory()}}\" {{f}}\n")
    );
}

// ---- behaviour -----------------------------------------------------------

fn path_cases(values: &[&str]) -> Vec<Case> {
    values.iter().map(|v| args(&["r", v])).collect()
}

const PATHS: &[&str] = &[
    "a/b/c.txt",
    "c.txt",
    "a/b/",
    "a//b",
    "./x",
    "/a",
    "/tmp/x/",
    "a b/c",
    "a.b.c/d.e",
    "*",
];

#[test]
fn basename_matches_file_name() {
    require_just!();
    let src = jf("r f:\n    @printf '<%s>\\n' \"$(basename \"{{f}}\")\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &path_cases(PATHS));
}

#[test]
fn dirname_matches_parent_directory() {
    require_just!();
    let src = jf("r f:\n    @printf '<%s>\\n' \"$(dirname \"{{f}}\")\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &path_cases(PATHS));
    same(&src, &out, &[], &path_cases(&[".", ".."]));
}

// On Windows `canonicalize` gives a `\\?\C:\...` path, and the shell's double
// quotes turn its `\\` into `\`: not the same path (see JS012's explanation).
#[test]
#[cfg(unix)]
fn realpath_matches_canonicalize_for_existing_paths() {
    require_just!();
    for cmd in ["realpath", "readlink -f"] {
        let src = jf(&format!("r f:\n    @printf '<%s>\\n' \"$({cmd} \"{{{{f}}}}\")\"\n"));
        let out = fixed(&src, CODE, MaybeIncorrect);
        let files = [("a/b/c.txt", ""), ("sub/", "")];
        let mut cases = path_cases(&["a/b/c.txt", "a/b/../b", "./a", ".", "a//b/"]);
        // From a subdirectory, both still resolve against the justfile's.
        cases.push(args(&["r", "a/b"]).from("sub"));
        same(&src, &out, &files, &cases);
    }
}

#[test]
#[cfg(windows)]
fn realpath_and_canonicalize_differ_on_windows() {
    require_just!();
    let src = jf("r f:\n    @printf '<%s>\\n' \"$(realpath \"{{f}}\")\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[("a/b/c.txt", "")], &args(&["r", "a/b/c.txt"]));
    assert_eq!(a.stdout, "<$ROOT/a/b/c.txt>\n");
    // `\\?\` with one backslash lost to the shell, and backslashes.
    assert!(b.stdout.starts_with("<\\?\\"), "{b:?}");
    assert_ne!(a.stdout, b.stdout);
}

#[test]
fn pwd_matches_the_justfile_directory() {
    require_just!();
    let src = jf("r:\n    @echo \"$(pwd)\"\n    @echo \"$PWD\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[("sub/", "")], &[args(&["r"]), args(&["r"]).from("sub")]);
}

#[test]
fn pwd_in_no_cd_matches_the_invocation_directory() {
    require_just!();
    let src = jf("[no-cd]\nr:\n    @echo \"$(pwd)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[("sub/deeper/", "")],
        &[args(&["r"]), args(&["r"]).from("sub"), args(&["r"]).from("sub/deeper")],
    );
}

#[test]
fn just_stops_where_the_commands_print_something() {
    require_just!();
    // Why the fix is maybe-incorrect.
    let base = jf("r f:\n    @printf '<%s>\\n' \"$(basename \"{{f}}\")\"\n");
    let base_fixed = fixed(&base, CODE, MaybeIncorrect);
    let gnu = gnu_coreutils();
    for (value, shell) in [("/", "</>\n"), (".", "<.>\n"), ("..", "<..>\n"), ("", "<>\n")] {
        let (a, b) = both(&base, &base_fixed, &[], &args(&["r", value]));
        assert!(a.ok(), "basename {value:?}: {a:?}");
        if gnu {
            assert_eq!(a.stdout, shell, "basename {value:?}");
        }
        assert!(!b.ok(), "file_name({value:?}) is an error in just: {b:?}");
    }
    let dir = jf("r f:\n    @printf '<%s>\\n' \"$(dirname \"{{f}}\")\"\n");
    let dir_fixed = fixed(&dir, CODE, MaybeIncorrect);
    for (value, shell) in [("/", "</>\n"), ("", "<.>\n")] {
        let (a, b) = both(&dir, &dir_fixed, &[], &args(&["r", value]));
        assert!(a.ok(), "dirname {value:?}: {a:?}");
        if gnu {
            assert_eq!(a.stdout, shell, "dirname {value:?}");
        }
        assert!(!b.ok(), "parent_directory({value:?}) is an error in just: {b:?}");
    }
    let real = jf("r f:\n    @printf '<%s>\\n' \"$(realpath \"{{f}}\")\"\n");
    let real_fixed = fixed(&real, CODE, MaybeIncorrect);
    let (a, b) = both(&real, &real_fixed, &[], &args(&["r", "missing"]));
    if gnu {
        assert!(
            a.ok() && a.stdout.ends_with("/missing>\n"),
            "GNU realpath allows a missing last part: {a:?}"
        );
    }
    assert!(!b.ok());
}

#[test]
fn the_value_is_read_by_the_shell_after_the_fix() {
    require_just!();
    // In single quotes the shell never expanded the value; in the fixed
    // version it is part of the double-quoted string.
    let src = jf("r f:\n    @printf '<%s>\\n' \"$(basename '{{f}}')\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let case = args(&["r", "dir/$HOME"]).env("HOME", "/home/x");
    let (a, b) = both(&src, &out, &[], &case);
    assert_eq!(a.stdout, "<$HOME>\n");
    assert_eq!(b.stdout, "</home/x>\n");
}

#[test]
fn an_unquoted_operand_with_spaces_was_two_arguments() {
    require_just!();
    let src = jf("r f:\n    @printf '<%s>\\n' \"$(basename {{f}})\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[], &path_cases(&["a/b/c.txt", "c.txt"]));
    let (a, b) = both(&src, &out, &[], &args(&["r", "dir/file.txt .txt"]));
    assert_eq!(a.stdout, "<file>\n", "`basename dir/file.txt .txt` strips the suffix");
    assert_eq!(b.stdout, "<file.txt .txt>\n");
}

#[test]
#[cfg(unix)] // Symlinks need privileges on Windows.
fn pwd_keeps_a_symlinked_path_and_just_does_not() {
    require_just!();
    let src = jf("r:\n    @echo \"$(pwd)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("real")).unwrap();
    std::os::unix::fs::symlink("real", root.join("link")).unwrap();
    let mut outcomes = Vec::new();
    for justfile in [&src, &out] {
        std::fs::write(root.join("real/justfile"), justfile).unwrap();
        outcomes.push(run_in(&root, &args(&["r"]).from("link")));
    }
    assert_eq!(outcomes[0].stdout, "$ROOT/link\n", "the shell's logical directory");
    assert_eq!(outcomes[1].stdout, "$ROOT/real\n", "just's physical directory");
}

// ---- just backticks ----------------------------------------------------------

#[test]
fn flags_just_backticks() {
    for (bt, call) in [
        ("`pwd`", "justfile_directory()"),
        ("`basename src/main.rs`", "file_name('src/main.rs')"),
        ("`dirname src/main.rs`", "parent_directory('src/main.rs')"),
        ("`realpath target`", "canonicalize('target')"),
        ("`readlink -f target`", "canonicalize('target')"),
    ] {
        let src = jf(&format!("v := {bt}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), bt);
        assert_eq!(d.message, format!("`` {bt} `` computes a path just has a function for"));
        assert_eq!(d.help, Some(format!("use `{call}`")));
        assert_eq!(fixed(&src, CODE, MaybeIncorrect), jf(&format!("v := {call}\n")));
    }
}

#[test]
fn ignores_backticks_that_differ() {
    for src in [
        // The directory moves with the setting; canonicalize() does not.
        jf("set working-directory := 'sub'\nv := `pwd`\n"),
        jf("set working-directory := 'sub'\nv := `realpath x`\n"),
        // Not interpolated by just.
        jf("v := `basename {{f}}`\n"),
        jf("v := `basename -s .rs a.rs`\n"),
        jf("v := `pwd -P`\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn backtick_paths_match() {
    require_just!();
    let files = [("src/main.rs", ""), ("target/keep", ""), ("sub/keep", "")];
    for bt in [
        "`pwd`",
        "`basename src/main.rs`",
        "`dirname src/main.rs`",
        "`dirname main.rs`",
        "`basename src/`",
        // On Windows realpath and canonicalize() spell paths differently: see
        // realpath_and_canonicalize_differ_on_windows.
        #[cfg(unix)]
        "`realpath target`",
        #[cfg(unix)]
        "`realpath src/../target`",
    ] {
        let src = jf(&format!("v := {bt}\n\nr:\n    @echo '{{{{v}}}}'\n"));
        let out = fixed(&src, CODE, MaybeIncorrect);
        same(&src, &out, &files, &[args(&["r"]), args(&["r"]).from("sub")]);
    }
}

#[test]
fn backticks_run_in_the_justfile_directory_even_for_no_cd() {
    require_just!();
    // So `pwd` in a backtick is justfile_directory(), never invocation_directory().
    let src = jf("[no-cd]\nr:\n    @echo '{{`pwd`}}'\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    assert_eq!(out, jf("[no-cd]\nr:\n    @echo '{{justfile_directory()}}'\n"));
    same(&src, &out, &[("sub/keep", "")], &[args(&["r"]).from("sub")]);
}
