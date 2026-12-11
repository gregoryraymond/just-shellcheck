//! JS018 manual-env-attribute: every line sets the same environment
//! variable, instead of `[env(NAME, VALUE)]`.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::{MachineApplicable, MaybeIncorrect};

const CODE: &str = "JS018";

#[test]
fn flags_a_repeated_prefix() {
    let src = jf("test:\n    RUST_LOG=debug cargo test\n    RUST_LOG=debug cargo test --doc\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "RUST_LOG=debug ");
    assert_eq!(d.message, "every line of `test` sets `RUST_LOG`");
    assert_eq!(
        d.help.as_deref(),
        Some("use `[env('RUST_LOG', 'debug')]` on the recipe")
    );
}

#[test]
fn flags_several_variables_and_export_chains() {
    let d = one(&jf("r:\n    A=1 B='x y' ./a\n    A=1 B=\"x y\" ./b\n"), CODE);
    assert_eq!(d.message, "every line of `r` sets `A`, `B`");
    assert_eq!(
        d.help.as_deref(),
        Some("use `[env('A', '1')] [env('B', 'x y')]` on the recipe")
    );
    one(
        &jf("r:\n    export A=1 && ./a\n    export A=1 && ./b | tee log\n"),
        CODE,
    );
    one(&jf("r:\n    @A=1 ./a\n    -A=1 ./b > out 2>&1\n"), CODE);
}

#[test]
fn ignores_lines_where_the_difference_shows() {
    for src in [
        // One line.
        jf("r:\n    A=1 ./a\n"),
        // Not every line, or different values.
        jf("r:\n    A=1 ./a\n    ./b\n"),
        jf("r:\n    A=1 ./a\n    A=2 ./b\n"),
        jf("r:\n    A=1 ./a\n    B=1 ./b\n"),
        // The line expands the variable: the prefix does not apply to that.
        jf("r:\n    A=1 echo $A\n    A=1 echo ${A}\n"),
        // More than one command: the prefix covers only the first.
        jf("r:\n    A=1 ./a && ./b\n    A=1 ./c\n"),
        jf("r:\n    A=1 ./a | ./b\n    A=1 ./c\n"),
        jf("r:\n    A=1 ./a; ./b\n    A=1 ./c\n"),
        // Substitutions are expanded before the prefix applies.
        jf("r:\n    A=1 ./a $(./v)\n    A=1 ./c\n"),
        jf("r:\n    A=1 ./a $((1+2))\n    A=1 ./c\n"),
        // Values that are not literals.
        jf("r:\n    A=$HOME ./a\n    A=$HOME ./b\n"),
        jf("r x:\n    A={{x}} ./a\n    A={{x}} ./b\n"),
        // Assignments only (JS001), and scripts.
        jf("r:\n    A=1\n    A=1\n"),
        jf("r:\n    #!/bin/sh\n    A=1 ./a\n    A=1 ./b\n"),
    ] {
        none(&src, CODE);
    }
}

#[test]
fn fix_adds_attributes_and_removes_prefixes() {
    let src = jf("# Tests.\ntest:\n    RUST_LOG=debug cargo test\n    @RUST_LOG=debug cargo test --doc\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("# Tests.\n[env('RUST_LOG', 'debug')]\ntest:\n    cargo test\n    @cargo test --doc\n")
    );
    let src = jf("r:\n    export A=1 B=\"it's\" && ./a\n    export A=1 B=\"it's\" && ./b\n");
    assert_eq!(
        fixed(&src, CODE, MachineApplicable),
        jf("[env('A', '1')]\n[env('B', \"it's\")]\nr:\n    ./a\n    ./b\n")
    );
}

#[test]
fn variables_the_shell_reads_are_maybe_incorrect() {
    for name in ["PATH", "HOME", "IFS", "LC_ALL", "LANG", "CDPATH", "TZ"] {
        let src = jf(&format!("r:\n    {name}=x ./a\n    {name}=x ./b\n"));
        fixed(&src, CODE, MaybeIncorrect);
    }
}

// ---- behaviour -----------------------------------------------------------

const PRINT: &str = "#!/bin/sh\nprintf '<%s>' \"${A-unset}\" \"${B-unset}\" \"$@\"; echo\n";

#[test]
fn commands_see_the_same_environment() {
    require_just!();
    let files = [("a", PRINT), ("b", PRINT)];
    for src in [
        jf("r x='1':\n    @A=1 B='x y' sh ./a {{x}}\n    @A=1 B='x y' sh ./b 'two words' > /dev/stdout\n"),
        jf("r:\n    @export A=1 && sh ./a\n    @export A=1 && sh ./b | cat\n"),
        jf("r:\n    @A='$HOME' sh ./a\n    @A='$HOME' sh ./b\n"),
    ] {
        let out = fixed(&src, CODE, MachineApplicable);
        same(
            &src,
            &out,
            &files,
            &[
                args(&["r"]),
                args(&["r", "2"]).env("A", "outer"),
                args(&["r"]).env("B", "outer"),
            ],
        );
    }
}

#[test]
fn failures_behave_the_same() {
    require_just!();
    let src = jf("r:\n    @A=1 sh -c 'echo $A; exit 3'\n    @A=1 echo after\n");
    let out = fixed(&src, CODE, MachineApplicable);
    same(&src, &out, &[], &[args(&["r"])]);
}

#[test]
fn the_shell_itself_sees_an_env_attribute() {
    require_just!();
    // Why HOME (and the others) are maybe-incorrect: `~` is expanded by the
    // shell, before a prefix assignment takes effect.
    let src = jf("r:\n    @HOME=/elsewhere echo ~\n    @HOME=/elsewhere true\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("HOME", "/home/me"));
    assert_eq!(a.stdout, "/home/me\n");
    assert_eq!(b.stdout, "/elsewhere\n");
}

#[test]
fn a_prefix_does_not_reach_expansions_on_its_line() {
    require_just!();
    // Why such lines are left alone.
    let prefix = jf("r:\n    @A=1 echo \"[${A-unset}]\"\n");
    let attr = jf("[env('A', '1')]\nr:\n    @echo \"[${A-unset}]\"\n");
    let (a, b) = both(&prefix, &attr, &[], &args(&["r"]));
    assert_eq!((a.stdout.as_str(), b.stdout.as_str()), ("[unset]\n", "[1]\n"));
}
