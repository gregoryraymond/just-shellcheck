//! JS021 manual-dotenv: loading a dotenv file in the shell, instead of
//! `set dotenv-load` / `set dotenv-path`.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS021";

#[test]
fn flags_sourcing_a_dotenv_file() {
    let src = jf("run:\n    set -a && . ./.env && ./server\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), ".");
    assert_eq!(d.message, "this loads a dotenv file in the shell");
    assert_eq!(
        d.help.as_deref(),
        Some("use `set dotenv-load` at the top of the justfile")
    );
    assert!(d.fix.is_empty());

    one(&jf("run:\n    source .env; ./server\n"), CODE);
    one(
        &jf("run:\n    #!/bin/bash\n    set -a\n    source .env\n    ./server\n"),
        CODE,
    );
    let d = one(&jf("run:\n    . config/prod.env && ./server\n"), CODE);
    assert_eq!(
        d.help.as_deref(),
        Some("use `set dotenv-path := 'config/prod.env'` at the top of the justfile")
    );
    let d = one(&jf("run:\n    . .env.local && ./server\n"), CODE);
    assert_eq!(
        d.help.as_deref(),
        Some("use `set dotenv-path := '.env.local'` at the top of the justfile")
    );
}

#[test]
fn flags_export_of_a_substitution() {
    let src = jf("run:\n    export $(cat .env | xargs) && ./server\n");
    let d = one(&src, CODE);
    assert_eq!(marked(&src, &d), "$(cat .env | xargs)");
    one(&jf("run:\n    env $(grep -v '^#' .env | xargs) ./server\n"), CODE);
    one(&jf("run:\n    export $(xargs < .env) && ./server\n"), CODE);
}

#[test]
fn ignores_other_files_and_uses() {
    for src in [
        jf("run:\n    . ./venv/bin/activate && ./server\n"),
        jf("run:\n    source ~/.profile\n"),
        jf("run:\n    cat .env\n"),
        jf("run:\n    cp .env.example .env\n"),
        jf("run:\n    echo $(cat .env)\n"),
        jf("run:\n    echo source .env\n"),
        jf("run:\n    # . .env\n    ./server\n"),
    ] {
        none(&src, CODE);
    }
}

// ---- behaviour -----------------------------------------------------------

const PRINT: &str = "    @echo \"[${PORT-unset}] [${NAME-unset}] [${EMPTY-unset}]\"\n";

#[test]
fn dotenv_load_gives_the_same_variables() {
    require_just!();
    let original = jf("run:\n    @set -a && . ./.env && echo \"[${PORT-unset}] [${NAME-unset}] [${EMPTY-unset}]\"\n");
    let setting = format!("set dotenv-load\n\nrun:\n{PRINT}");
    let files = [
        (".env", "# settings\nPORT=8080\nNAME='my app'\nEMPTY=\n"),
        ("sub/keep", ""),
    ];
    let (a, b) = both(&original, &setting, &files, &args(&["run"]));
    assert_eq!(a, b);
    assert_eq!(a.stdout, "[8080] [my app] []\n");
    // From a subdirectory, too: dotenv-load looks in the justfile's directory.
    let (a, b) = both(&original, &setting, &files, &args(&["run"]).from("sub"));
    assert_eq!(a, b);
}

#[test]
fn dotenv_path_gives_the_same_variables() {
    require_just!();
    let original =
        jf("run:\n    @set -a && . config/prod.env && echo \"[${PORT-unset}] [${NAME-unset}] [${EMPTY-unset}]\"\n");
    let setting = format!("set dotenv-path := 'config/prod.env'\n\nrun:\n{PRINT}");
    let files = [("config/prod.env", "PORT=1\nNAME=\"double quoted\"\n")];
    let (a, b) = both(&original, &setting, &files, &args(&["run"]));
    assert_eq!(a, b);
    assert_eq!(a.stdout, "[1] [double quoted] [unset]\n");
}

#[test]
fn the_environment_wins_over_dotenv_but_not_over_source() {
    require_just!();
    // One reason there is no automatic fix.
    let original = jf("run:\n    @set -a && . ./.env && echo $PORT\n");
    let setting = jf("set dotenv-load\n\nrun:\n    @echo $PORT\n");
    let files = [(".env", "PORT=8080\n")];
    let (a, b) = both(&original, &setting, &files, &args(&["run"]).env("PORT", "1"));
    assert_eq!((a.stdout.as_str(), b.stdout.as_str()), ("8080\n", "1\n"));
    let overriding = jf("set dotenv-load\nset dotenv-override\n\nrun:\n    @echo $PORT\n");
    let (a, b) = both(&original, &overriding, &files, &args(&["run"]).env("PORT", "1"));
    assert_eq!(a, b);
}

#[test]
fn dotenv_files_are_not_shell_scripts() {
    require_just!();
    // The other reason: just does not run substitutions in the file.
    let original = jf("run:\n    @set -a && . ./.env && echo \"$NOW\"\n");
    let setting = jf("set dotenv-load\n\nrun:\n    @echo \"$NOW\"\n");
    let files = [(".env", "NOW=$(echo shell)\n")];
    let (a, b) = both(&original, &setting, &files, &args(&["run"]));
    assert_eq!(a.stdout, "shell\n");
    assert_ne!(a.stdout, b.stdout);
}
