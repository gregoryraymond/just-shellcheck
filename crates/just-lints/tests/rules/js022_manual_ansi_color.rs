//! JS022 manual-ansi-color: terminal escape codes written out in a recipe,
//! instead of just's style constants.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS022";

fn suggested(src: &str) -> String {
    let help = one(src, CODE).help.expect("help");
    help.strip_prefix("use `{{")
        .and_then(|h| h.split_once("}}`"))
        .map(|(c, _)| c.to_string())
        .expect(&help)
}

#[test]
fn flags_escape_codes() {
    let src = jf("ok:\n    @printf '\\033[1;32mok\\033[0m\\n'\n");
    let found = lint(&src, CODE);
    assert_eq!(found.len(), 2);
    assert_eq!(marked(&src, &found[0]), "\\033[1;32m");
    assert_eq!(found[0].message, "`\\033[1;32m` is a terminal style code");
    assert_eq!(
        found[0].help.as_deref(),
        Some("use `{{BOLD + GREEN}}`; just has constants for terminal styles")
    );
    assert_eq!(
        found[1].help.as_deref(),
        Some("use `{{NORMAL}}`; just has constants for terminal styles")
    );
    assert!(found[0].fix.is_empty());

    for (code, constant) in [
        ("\\e[31m", "RED"),
        ("\\E[44m", "BG_BLUE"),
        ("\\x1b[4m", "UNDERLINE"),
        ("\\x1B[m", "NORMAL"),
        ("\\u001b[3;9m", "ITALIC + STRIKETHROUGH"),
        ("\\033[7;8m", "INVERT + HIDE"),
        ("\\033[2;5m", "style('dim') + style('blink')"),
        ("\\033[38;5;208m", "style('208')"),
        ("\\033[1;48;5;17m", "BOLD + style('bg:17')"),
        ("\\033[38;2;255;128;0m", "style('#ff8000')"),
        ("\\033[48;2;0;0;10m", "style('bg:#00000a')"),
    ] {
        assert_eq!(
            suggested(&jf(&format!("r:\n    echo -e '{code}x'\n"))),
            constant,
            "{code}"
        );
    }
}

#[test]
fn flags_tput() {
    for (cmd, constant) in [
        ("tput setaf 1", "RED"),
        ("tput setab 2", "BG_GREEN"),
        ("tput bold", "BOLD"),
        ("tput sgr0", "NORMAL"),
        ("tput smul", "UNDERLINE"),
        ("tput rev", "INVERT"),
        ("tput sitm", "ITALIC"),
    ] {
        let src = jf(&format!("r:\n    echo \"$({cmd})x\"\n"));
        assert_eq!(marked(&src, &one(&src, CODE)), format!("$({cmd})"));
        assert_eq!(suggested(&src), constant);
    }
}

#[test]
fn codes_without_a_constant_get_general_help() {
    let d = one(&jf("r:\n    printf '\\033[91mx'\n"), CODE);
    assert_eq!(
        d.help.as_deref(),
        Some("use just's `style()` function or its style constants (`RED`, `BOLD`, `NORMAL`, ...)")
    );
    one(&jf("r:\n    printf '\\033[38;5mx'\n"), CODE);
}

#[test]
fn ignores_other_escapes() {
    for src in [
        jf("r:\n    printf '\\033[2J'\n"),
        jf("r:\n    printf '\\033[1A'\n"),
        jf("r:\n    echo '[31m'\n"),
        jf("r:\n    echo ok # \\033[31m red\n"),
        jf("r:\n    echo \"$(tput cols)\"\n"),
        jf("r:\n    echo \"$(tput setaf $n)\"\n"),
    ] {
        none(&src, CODE);
    }
}

// ---- behaviour -----------------------------------------------------------

/// The bytes a recipe prints, as hex.
fn bytes(justfile: &str) -> String {
    let out = run(justfile, &[], &args(&["r"]));
    assert!(out.ok(), "{out:?}");
    out.stdout
}

/// `1;38;5;9` as `\033[1m\033[38;5;9m`: one escape per style.
fn separate_escapes(code: &str) -> String {
    let parts: Vec<&str> = code.split(';').collect();
    let mut out = String::new();
    let mut i = 0;
    while i < parts.len() {
        let n = match (parts[i], parts.get(i + 1)) {
            ("38" | "48", Some(&"5")) => 3,
            ("38" | "48", Some(&"2")) => 5,
            _ => 1,
        };
        let p = parts[i..i + n].join(";");
        out += &format!("\\033[{}m", if p.is_empty() { "0" } else { &p });
        i += n;
    }
    out
}

#[test]
fn constants_print_the_same_bytes() {
    require_just!();
    if !have("od") {
        return;
    }
    // Each constant is one escape: `\033[1;32m` becomes `{{BOLD + GREEN}}`,
    // which prints `\033[1m\033[32m` (the same style), and `\033[m` becomes
    // `{{NORMAL}}`, which prints `\033[0m`.
    for code in [
        "0",
        "1",
        "3",
        "4",
        "7",
        "8",
        "9",
        "30",
        "31",
        "32",
        "33",
        "34",
        "35",
        "36",
        "37",
        "40",
        "41",
        "47",
        "1;32",
        "",
        "2",
        "5",
        "38;5;208",
        "48;5;17",
        "38;2;255;128;0",
        "48;2;0;0;10",
        "1;38;5;9",
    ] {
        let constant = suggested(&jf(&format!("r:\n    @printf '\\033[{code}mx'\n")));
        let separate = separate_escapes(code);
        let escape = format!("r:\n    @printf '{separate}x' | od -An -tx1\n");
        let with_constant = format!("r:\n    @printf '%s' '{{{{{constant}}}}}x' | od -An -tx1\n");
        assert_eq!(
            bytes(&escape),
            bytes(&with_constant),
            "{separate} vs {{{{{constant}}}}}"
        );
    }
}

#[test]
fn tput_constants_print_the_same_bytes() {
    require_just!();
    if !have("tput") || !have("od") {
        return;
    }
    for cmd in ["tput setaf 1", "tput setab 4", "tput bold", "tput smul", "tput rev"] {
        let src = jf(&format!("r:\n    @printf '%s' \"$({cmd})\" | od -An -tx1\n"));
        let constant = suggested(&src);
        let fixed = format!("r:\n    @printf '%s' '{{{{{constant}}}}}' | od -An -tx1\n");
        let a = run(&src, &[], &args(&["r"]).env("TERM", "xterm"));
        if !a.ok() {
            // No terminfo database here.
            return;
        }
        assert_eq!(a.stdout, bytes(&fixed), "{cmd} vs {{{{{constant}}}}}");
    }
}

#[test]
fn a_recipe_line_prints_the_same_text() {
    require_just!();
    let original = jf("r:\n    @printf '\\033[1m\\033[32mok\\033[0m\\n'\n");
    let fixed = jf("r:\n    @echo '{{BOLD + GREEN}}ok{{NORMAL}}'\n");
    let (a, b) = both(&original, &fixed, &[], &args(&["r"]));
    assert_eq!(a, b);
}
