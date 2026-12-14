//! End-to-end tests of the just-shellcheck binary.
//!
//! Tests that need shellcheck are skipped (with a note) when it is not
//! installed; CI installs it.

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn exe() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_just-shellcheck"));
    c.env_remove("SHELLCHECK_PATH").env("NO_COLOR", "1");
    c
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn have_shellcheck() -> bool {
    let ok = Command::new("shellcheck")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("shellcheck is not installed; skipping");
    }
    ok
}

/// Paths with `/`, so the tests read the same on Windows.
fn slashes(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    }
}

/// The diagnostics printed by `-f json`, with `/` in their file names.
fn json(out: &Output) -> Vec<Value> {
    let mut diags = serde_json::from_slice::<Value>(&out.stdout)
        .unwrap_or_else(|e| panic!("bad JSON ({e}): {}", String::from_utf8_lossy(&out.stdout)))
        .as_array()
        .unwrap()
        .clone();
    for d in &mut diags {
        if let Some(file) = d["file"].as_str() {
            d["file"] = Value::String(slashes(file));
        }
    }
    diags
}

/// (line, code) pairs for one file.
fn codes(diags: &[Value], file_suffix: &str) -> Vec<(u64, String)> {
    let mut v: Vec<_> = diags
        .iter()
        .filter(|d| d["file"].as_str().unwrap().ends_with(file_suffix))
        .map(|d| (d["line"].as_u64().unwrap(), d["code"].as_str().unwrap().to_string()))
        .collect();
    v.sort();
    v
}

fn has(v: &[(u64, String)], line: u64, code: &str) -> bool {
    v.iter().any(|(l, c)| *l == line && c == code)
}

#[test]
fn demo_findings_map_to_justfile_lines() {
    if !have_shellcheck() {
        return;
    }
    let out = exe()
        .arg(fixtures().join("demo.just"))
        .args(["-f", "json", "-W", "pedantic"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let diags = json(&out);
    let c = codes(&diags, "demo.just");
    assert!(has(&c, 8, "JS001"), "{c:?}");
    assert!(has(&c, 8, "SC2164"));
    assert!(has(&c, 9, "JS003"));
    assert!(has(&c, 10, "JS004"));
    assert!(has(&c, 14, "JS006"), "parameter used as $dir: {c:?}");
    assert!(!has(&c, 14, "SC2154"), "SC2154 is replaced by JS006");
    assert!(has(&c, 17, "JS002"));
    assert!(has(&c, 22, "SC2045"));
    assert!(has(&c, 21, "JS005"));
    // The interpolation in `[ {{version}} == "1" ]` is not "constant".
    assert!(!c.iter().any(|(_, code)| code == "SC2050"), "{c:?}");
    // The python recipe is skipped.
    assert!(!c.iter().any(|(l, _)| *l >= 31));

    // Columns: `$dir` on a tab-indented line.
    let d = diags.iter().find(|d| d["code"] == "JS006").unwrap();
    assert_eq!((d["column"].as_u64(), d["endColumn"].as_u64()), (Some(13), Some(17)));
    assert_eq!(d["name"], "parameter-not-exported");
    assert!(d["fix"].as_array().is_some_and(|f| !f.is_empty()));
}

#[test]
fn project_follows_imports_modules_scripts_and_directives() {
    if !have_shellcheck() {
        return;
    }
    let out = exe()
        .arg(fixtures().join("project"))
        .args(["-f", "json"])
        .output()
        .unwrap();
    let diags = json(&out);
    let root = codes(&diags, "project/justfile");
    // .env variables are defined; others are not.
    assert!(has(&root, 10, "SC2154"));
    assert_eq!(
        diags
            .iter()
            .filter(|d| d["message"].as_str().unwrap().contains("DATABASE_URL"))
            .count(),
        0
    );
    // allow(noisy-echo) above the recipe, and at the top of a body.
    assert!(!has(&root, 14, "JS004") && !has(&root, 19, "JS004") && !has(&root, 20, "JS004"));
    assert!(has(&root, 10, "JS004"));
    // `@# shellcheck disable=SC2086` covers the next line only.
    assert!(!has(&root, 21, "SC2086") && has(&root, 22, "SC2086"));
    // The import shares `set shell` (bash): `[[ ]]` is fine.
    let common = codes(&diags, "common.just");
    assert!(!common.iter().any(|(_, c)| c == "SC3010"), "{common:?}");
    // Modules are checked too.
    assert!(has(&codes(&diags, "tools/mod.just"), 2, "JS001"));
    // Scripts run by recipes are checked as they are on disk.
    assert!(has(&codes(&diags, "scripts/check.sh"), 2, "SC2045"));

    let out = exe()
        .arg(fixtures().join("project"))
        .args(["-f", "json", "--no-imports", "--no-scripts"])
        .output()
        .unwrap();
    let diags = json(&out);
    assert!(codes(&diags, "check.sh").is_empty() && codes(&diags, "mod.just").is_empty());
}

#[test]
fn stdin_uses_the_given_file_name() {
    if !have_shellcheck() {
        return;
    }
    let mut child = exe()
        .args(["-f", "json", "--stdin-filename", "virtual/justfile", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"a:\n\t@echo $1 \xc3\xa4 $x\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let diags = json(&out);
    assert!(
        diags
            .iter()
            .all(|d| d["file"].as_str().unwrap().ends_with("virtual/justfile"))
    );
    let sc = diags.iter().find(|d| d["code"] == "SC2154").unwrap();
    // `$x` after a tab and a non-ASCII char: character column 13.
    assert_eq!(sc["column"], 13);
}

#[test]
fn fix_rewrites_the_file() {
    if !have_shellcheck() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("justfile");
    std::fs::copy(fixtures().join("demo.just"), &path).unwrap();
    let out = exe()
        .arg(&path)
        .args(["--fix", "--unsafe-fixes", "-W", "pedantic", "-f", "gcc"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("applied"));
    let fixed = std::fs::read_to_string(&path).unwrap();
    let expected = std::fs::read_to_string(fixtures().join("demo.fixed.just")).unwrap();
    assert_eq!(fixed, expected);
}

#[test]
fn fix_skips_maybe_incorrect_fixes_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("justfile");
    let src = "clean dir:\n    rm -rf {{dir}}\n\nwork:\n    cd sub\n    make\n";
    std::fs::write(&path, src).unwrap();
    let out = exe()
        .arg(&path)
        .args(["--fix", "--no-shellcheck", "-W", "pedantic", "-f", "json"])
        .output()
        .unwrap();
    let fixed = std::fs::read_to_string(&path).unwrap();
    // line-state-lost is machine-applicable; unquoted-interpolation is not.
    assert_eq!(fixed, "clean dir:\n    rm -rf {{dir}}\n\nwork:\n    cd sub && make\n");
    let diags: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let left = diags
        .iter()
        .find(|d| d["code"] == "JS003")
        .expect("JS003 still reported");
    assert_eq!(left["applicability"], "maybe-incorrect");
    // `--unsafe-fixes` applies it too.
    exe()
        .arg(&path)
        .args(["--fix", "--unsafe-fixes", "--no-shellcheck", "-W", "pedantic"])
        .output()
        .unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("rm -rf {{quote(dir)}}")
    );
}

#[test]
fn own_lints_work_without_shellcheck() {
    let out = exe()
        .arg(fixtures().join("demo.just"))
        .args(["-f", "json", "--no-shellcheck", "-A", "all", "-D", "line-state-lost"])
        .output()
        .unwrap();
    let diags = json(&out);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "JS001");
    assert_eq!(diags[0]["level"], "error");
}

#[test]
fn exclude_by_code_and_name() {
    let out = exe()
        .arg(fixtures().join("demo.just"))
        .args(["-f", "json", "--no-shellcheck", "-e", "JS001,noisy-echo"])
        .output()
        .unwrap();
    let diags = json(&out);
    assert!(diags.iter().all(|d| d["code"] != "JS001" && d["code"] != "JS004"));
}

#[test]
fn explain_and_list() {
    let out = exe().args(["--explain", "noisy-echo"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("JS004 noisy-echo (style"));
    let out = exe().args(["--list-lints", "-W", "pedantic"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("JS003  unquoted-interpolation") && text.contains("warn"));
    let out = exe().args(["--explain", "nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn lint_docs_are_up_to_date() {
    let out = exe().arg("--lint-docs").output().unwrap();
    let docs = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/checks.md")).unwrap();
    // A Windows checkout may have turned its line endings into CRLF.
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        docs.replace("\r\n", "\n"),
        "docs/checks.md is stale: run `cargo run -- --lint-docs > docs/checks.md`"
    );
}

#[test]
fn missing_shellcheck_is_a_clear_error() {
    let out = exe()
        .arg(fixtures().join("demo.just"))
        .args(["--shellcheck-path", "/nonexistent/shellcheck"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("is shellcheck installed"));
}

/// JS024 findings when linting `root/justfile` (shellcheck off).
fn js024(files: &[(&str, &str)]) -> (Vec<String>, Option<i32>) {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let p = dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let out = exe()
        .args(["--no-shellcheck", "-f", "json"])
        .arg(dir.path().join("justfile"))
        .output()
        .unwrap();
    let found = json(&out)
        .iter()
        .filter(|d| d["code"] == "JS024")
        .map(|d| {
            d["file"]
                .as_str()
                .unwrap()
                .rsplit_once(&slashes(dir.path().to_str().unwrap()))
                .unwrap()
                .1
                .to_string()
        })
        .collect();
    (found, out.status.code())
}

#[test]
fn missing_lint_recipe_is_reported_once_for_the_root() {
    let (found, status) = js024(&[
        ("justfile", "import 'common.just'\nmod tools\n\nbuild:\n    true\n"),
        ("common.just", "test:\n    true\n"),
        ("tools/justfile", "fmt:\n    true\n"),
    ]);
    assert_eq!(found, ["/justfile"]);
    // A suggestion alone does not fail the run.
    assert_eq!(status, Some(0));
}

#[test]
fn a_lint_recipe_in_an_imported_file_counts() {
    let (found, _) = js024(&[
        ("justfile", "import 'common.just'\n\nbuild:\n    true\n"),
        ("common.just", "lint:\n    just-shellcheck\n"),
    ]);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn other_findings_still_fail_the_run() {
    let (found, status) = js024(&[("justfile", "build:\n    cd sub\n    make\n")]);
    assert_eq!(found, ["/justfile"]);
    assert_eq!(status, Some(1));
}
