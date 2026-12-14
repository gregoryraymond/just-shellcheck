//! Test harness for the rule sets.
//!
//! Detection tests call [`lint`], [`one`] and [`none`]. Behaviour tests use
//! [`fixed`] to apply a rule's suggestions the way `--fix` does, then run the
//! original and the fixed justfile with the real `just` binary ([`same`],
//! [`run`]) to show that the fix keeps (or, for correctness lints, repairs)
//! what the recipe does.
//!
//! Without `just` on `PATH` the behaviour tests are skipped with a note;
//! set `JUST_LINTS_REQUIRE_JUST=1` (CI does) to make that an error.
#![allow(dead_code)]

use just_lints::diagnostic::{Applicability, Diagnostic};
use just_lints::{LintConfig, LintLevel, check_source, fix};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Every lint at warn, pedantic included.
pub fn config() -> LintConfig {
    LintConfig {
        overrides: vec![("all".into(), LintLevel::Warn), ("pedantic".into(), LintLevel::Warn)],
    }
}

/// The findings of one lint (`JS007`) in `src`.
pub fn lint(src: &str, code: &str) -> Vec<Diagnostic> {
    check_source("justfile", src, &config())
        .into_iter()
        .filter(|d| d.code == code)
        .collect()
}

/// Exactly one finding of `code`.
#[track_caller]
pub fn one(src: &str, code: &str) -> Diagnostic {
    let mut d = lint(src, code);
    assert_eq!(d.len(), 1, "expected exactly one {code} in:\n{src}\ngot: {d:#?}");
    d.remove(0)
}

/// No finding of `code`.
#[track_caller]
pub fn none(src: &str, code: &str) {
    let d = lint(src, code);
    assert!(d.is_empty(), "expected no {code} in:\n{src}\ngot: {d:#?}");
}

/// The text a finding points at.
pub fn marked(src: &str, d: &Diagnostic) -> String {
    assert_eq!(d.line, d.end_line, "multi-line finding");
    let line = src.lines().nth(d.line - 1).expect("finding line");
    line.chars().skip(d.column - 1).take(d.end_column - d.column).collect()
}

/// Apply `code`'s fixes until none apply, like `--fix` (with
/// `--unsafe-fixes` when `unsafe_fixes`).
pub fn apply(src: &str, code: &str, unsafe_fixes: bool) -> String {
    let mut s = src.to_string();
    for _ in 0..4 {
        let diags = lint(&s, code);
        let refs: Vec<&Diagnostic> = diags.iter().collect();
        let (new, n) = fix::apply(&s, &refs, unsafe_fixes);
        if n == 0 {
            break;
        }
        s = new;
    }
    s
}

/// The fixed source; asserts that the fix exists, has the expected
/// applicability, and leaves nothing fixable behind.
#[track_caller]
pub fn fixed(src: &str, code: &str, applicability: Applicability) -> String {
    let diags = lint(src, code);
    assert!(
        diags.iter().any(|d| !d.fix.is_empty()),
        "no {code} fix for:\n{src}\ngot: {diags:#?}"
    );
    for d in diags.iter().filter(|d| !d.fix.is_empty()) {
        assert_eq!(d.applicability, applicability, "{code} applicability for:\n{src}");
    }
    if applicability == Applicability::MaybeIncorrect {
        assert_eq!(
            apply(src, code, false),
            src,
            "a maybe-incorrect fix was applied without --unsafe-fixes"
        );
    }
    let out = apply(src, code, true);
    assert_ne!(out, src, "{code} fix changed nothing");
    let left: Vec<_> = lint(&out, code).into_iter().filter(|d| !d.fix.is_empty()).collect();
    assert!(left.is_empty(), "{code} still fixable after fixing:\n{out}\n{left:#?}");
    out
}

/// One invocation of `just`.
#[derive(Clone, Debug, Default)]
pub struct Case {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Directory (relative to the justfile) to run `just` from.
    pub from: String,
    pub stdin: String,
}

/// `just ARGS...`.
pub fn args(a: &[&str]) -> Case {
    Case {
        args: a.iter().map(|s| s.to_string()).collect(),
        ..Case::default()
    }
}

impl Case {
    pub fn env(mut self, k: &str, v: &str) -> Self {
        self.env.push((k.into(), v.into()));
        self
    }
    pub fn from(mut self, dir: &str) -> Self {
        self.from = dir.into();
        self
    }
    pub fn stdin(mut self, s: &str) -> Self {
        self.stdin = s.into();
        self
    }
}

impl std::fmt::Display for Case {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "just")?;
        for a in &self.args {
            write!(f, " {a:?}")?;
        }
        for (k, v) in &self.env {
            write!(f, " [{k}={v:?}]")?;
        }
        if !self.from.is_empty() {
            write!(f, " (from {})", self.from)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
    pub status: Option<i32>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.status == Some(0)
    }
}

/// Whether `just` can be run. Prints a note once when it cannot.
pub fn have_just() -> bool {
    static HAVE: OnceLock<bool> = OnceLock::new();
    *HAVE.get_or_init(|| {
        let ok = Command::new("just")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            assert!(
                std::env::var_os("JUST_LINTS_REQUIRE_JUST").is_none(),
                "JUST_LINTS_REQUIRE_JUST is set but `just` is not on PATH"
            );
            eprintln!("note: `just` is not installed; skipping behaviour tests");
        }
        ok
    })
}

/// Skip the rest of a behaviour test when `just` is missing.
#[macro_export]
macro_rules! require_just {
    () => {
        if !$crate::support::have_just() {
            return;
        }
    };
}

/// Run `just` on `justfile` in a fresh directory that also holds `files`
/// (`("dir/", "")` makes a directory). The environment is cleared except for
/// `PATH`, so only the case's variables are set. The directory's path reads
/// `$ROOT` in the outcome.
pub fn run(justfile: &str, files: &[(&str, &str)], case: &Case) -> Outcome {
    run_each(&[justfile], files, case).remove(0)
}

/// Run several justfiles in turn in the same fresh directory.
pub fn run_each(justfiles: &[&str], files: &[(&str, &str)], case: &Case) -> Vec<Outcome> {
    let dir = tempfile::tempdir().expect("tempdir");
    // The real path, as the shell's `pwd` reports it.
    let root = dir.path().canonicalize().unwrap();
    let root = root.as_path();
    for (path, contents) in files {
        let p = root.join(path);
        if path.ends_with('/') {
            std::fs::create_dir_all(&p).unwrap();
        } else {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, contents).unwrap();
        }
    }
    justfiles
        .iter()
        .map(|jf| {
            std::fs::write(root.join("justfile"), jf).unwrap();
            run_in(root, case)
        })
        .collect()
}

pub fn run_in(root: &Path, case: &Case) -> Outcome {
    let cwd = if case.from.is_empty() {
        root.to_path_buf()
    } else {
        root.join(&case.from)
    };
    let mut cmd = Command::new("just");
    cmd.args(&case.args)
        .current_dir(&cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root)
        .env("PWD", &cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // What Windows programs need: `PATHEXT` for finding `sh.exe` from `sh`
    // (as just's `which` and `require` do), `SystemRoot` for the system.
    if cfg!(windows) {
        for k in ["PATHEXT", "SystemRoot", "windir"] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
    }
    for (k, v) in &case.env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("run just");
    child.stdin.take().unwrap().write_all(case.stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let spellings = root_spellings(root);
    let text = |b: &[u8]| {
        let mut t = String::from_utf8_lossy(b).into_owned();
        for r in &spellings {
            t = t.replace(r.as_str(), "$ROOT");
        }
        t
    };
    Outcome {
        stdout: text(&out.stdout),
        stderr: text(&out.stderr),
        status: out.status.code(),
    }
}

/// The ways `root` can be written in output, longest first. On Windows one
/// directory is written `\\?\C:\dir` (by `canonicalize`), `C:\dir` (by just),
/// `C:/dir`, and `/c/dir` (by Git Bash's `pwd`): all read `$ROOT`.
fn root_spellings(root: &Path) -> Vec<String> {
    let full = root.to_string_lossy().into_owned();
    if !cfg!(windows) {
        return vec![full];
    }
    let plain = full.strip_prefix(r"\\?\").unwrap_or(&full).to_string();
    let mut out = vec![full.clone(), plain.clone(), plain.replace('\\', "/")];
    let mut chars = plain.chars();
    if let (Some(drive), Some(':')) = (chars.next(), chars.next()) {
        out.push(format!(
            "/{}{}",
            drive.to_ascii_lowercase(),
            chars.as_str().replace('\\', "/")
        ));
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    out.dedup();
    out
}

/// Run both justfiles for every case; stdout and exit status must match.
#[track_caller]
pub fn same(original: &str, fixed: &str, files: &[(&str, &str)], cases: &[Case]) {
    let mut report = String::new();
    for case in cases {
        let (a, b) = both(original, fixed, files, case);
        if (&a.stdout, a.status) != (&b.stdout, b.status) {
            let _ = writeln!(
                report,
                "{case}:\n  original: {:?} {:?}\n    stderr: {:?}\n  fixed:    {:?} {:?}\n    stderr: {:?}",
                a.status, a.stdout, a.stderr, b.status, b.stdout, b.stderr
            );
        }
    }
    assert!(
        report.is_empty(),
        "behaviour changed\n--- original\n{original}\n--- fixed\n{fixed}\n{report}"
    );
}

/// Run both justfiles; returns (original, fixed) so the test can pin down
/// how they differ.
pub fn both(original: &str, fixed: &str, files: &[(&str, &str)], case: &Case) -> (Outcome, Outcome) {
    let mut v = run_each(&[original, fixed], files, case);
    let b = v.pop().unwrap();
    (v.pop().unwrap(), b)
}

/// The usual argument matrix for a recipe with one optional parameter.
pub fn arg_matrix(recipe: &str) -> Vec<Case> {
    vec![
        args(&[recipe]),
        args(&[recipe, "value"]),
        args(&[recipe, "two words"]),
        args(&[recipe, "-dash"]),
        args(&[recipe, "*"]),
    ]
}

/// A justfile written indented inside a test: drops the first newline and
/// the common indentation (tabs are kept as written).
pub fn jf(s: &str) -> String {
    let s = s.strip_prefix('\n').unwrap_or(s);
    let s = s.trim_end_matches(' ');
    let indent = s
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    let mut out: String = s
        .lines()
        .map(|l| {
            if l.len() >= indent {
                &l[indent..]
            } else {
                l.trim_start_matches(' ')
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    out.push('\n');
    out
}

/// Whether `cmd` is on `PATH`.
pub fn have(cmd: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {cmd}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Whether `sh`'s `echo` takes `-n` (macOS's `/bin/sh`, bash in POSIX mode,
/// prints it instead).
pub fn echo_takes_n() -> bool {
    Command::new("sh")
        .args(["-c", "echo -n x"])
        .output()
        .is_ok_and(|o| o.stdout == b"x")
}

/// Whether the core utilities are GNU's (some edge cases differ on BSD).
pub fn gnu_coreutils() -> bool {
    Command::new("basename")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}
