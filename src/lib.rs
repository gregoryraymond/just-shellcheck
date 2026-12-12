#![forbid(unsafe_code)]
//! Run shellcheck on the shell code inside justfiles.
//!
//! The pipeline:
//! 1. [`justfile::parse`] finds recipes, settings and backticks, keeping positions.
//! 2. [`script::units`] turns them into standalone shell scripts with column maps.
//! 3. [`shellcheck::Shellcheck`] checks every script in one run and maps the
//!    findings back to the justfile.
//! 4. [`lints`] adds just-specific, clippy-style checks.

pub mod output;
pub mod shellcheck;

pub use just_lints::{self as lints, diagnostic, fix, justfile, script};

use anyhow::{Context, Result, bail};
use diagnostic::{Diagnostic, Level};
use justfile::{Justfile, Settings};
use script::{Skipped, Unit, UnitKind};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// A justfile to check. `source` is set when the text does not come from disk
/// (an unsaved editor buffer on stdin).
#[derive(Debug, Clone)]
pub struct Input {
    pub path: PathBuf,
    pub source: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub shellcheck: shellcheck::Shellcheck,
    /// Run shellcheck at all (off: only just-shellcheck's own lints).
    pub run_shellcheck: bool,
    pub lints: lints::LintConfig,
    pub follow_imports: bool,
    pub follow_scripts: bool,
    pub use_rc: bool,
    pub shell: Option<String>,
    pub severity: Level,
    pub exclude: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    pub skipped: Vec<(PathBuf, Skipped)>,
    /// Source text of every file a diagnostic can point into.
    pub sources: BTreeMap<PathBuf, String>,
    /// Generated scripts, for `--dump-scripts`.
    pub units: Vec<(PathBuf, Unit)>,
}

/// The justfile names just looks for, in order.
const NAMES: &[&str] = &["justfile", ".justfile"];

/// Find a justfile in `dir` (case-insensitively, like just).
pub fn find_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    for name in NAMES {
        if let Some(e) = entries
            .iter()
            .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_file())
        {
            return Some(e.path());
        }
    }
    None
}

/// Find the justfile just would use from `start`: the first one in it or a parent.
pub fn find_upwards(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(find_in_dir)
}

fn module_path(dir: &Path, m: &justfile::Module) -> Option<PathBuf> {
    if let Some(p) = &m.path {
        let p = dir.join(p);
        return if p.is_dir() {
            find_in_dir(&p).or_else(|| Some(p.join("mod.just")).filter(|p| p.is_file()))
        } else {
            Some(p)
        };
    }
    let candidates = [dir.join(format!("{}.just", m.name)), dir.join(&m.name).join("mod.just")];
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| find_in_dir(&dir.join(&m.name)))
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))
}

/// `.shellcheckrc` lines that can be passed on as directives.
fn rc_directives(dir: &Path) -> Vec<String> {
    let mut candidates: Vec<PathBuf> = dir
        .ancestors()
        .flat_map(|d| [d.join(".shellcheckrc"), d.join("shellcheckrc")])
        .collect();
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        candidates.push(PathBuf::from(x).join("shellcheckrc"));
    }
    if let Some(h) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(&h).join(".config/shellcheckrc"));
        candidates.push(PathBuf::from(&h).join(".shellcheckrc"));
    }
    let Some(text) = candidates.iter().find_map(|p| std::fs::read_to_string(p).ok()) else {
        return vec![];
    };
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| l.starts_with("disable=") || l.starts_with("enable="))
        .map(String::from)
        .collect()
}

/// Names of the variables a `.env` file defines.
fn dotenv_names(dir: &Path, s: &Settings) -> Vec<String> {
    if !s.dotenv_load {
        return vec![];
    }
    let path = match (&s.dotenv_path, &s.dotenv_filename) {
        (Some(p), _) => Some(dir.join(p)),
        (None, name) => {
            let name = name.as_deref().unwrap_or(".env");
            dir.ancestors().map(|d| d.join(name)).find(|p| p.is_file())
        }
    };
    let Some(text) = path.and_then(|p| std::fs::read_to_string(p).ok()) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, _) = l.split_once('=')?;
            let k = k.trim();
            (!k.starts_with('#') && !k.is_empty()).then(|| k.to_string())
        })
        .collect()
}

/// Files of shell scripts a unit runs (`./scripts/build.sh`, `bash ci/test`).
fn referenced_scripts(unit: &Unit, cwd: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in &unit.lines {
        if line.origin.is_none() || line.text.trim_start().starts_with('#') {
            continue;
        }
        for word in line.text.split(|c: char| c.is_whitespace() || ";&|()<>".contains(c)) {
            let w = word.trim_matches(['"', '\'']);
            if w.is_empty() || w.contains(['$', '`', '*', '?', '=']) || w.contains("JUST") {
                continue;
            }
            let shell_ext = [".sh", ".bash", ".ksh", ".dash"].iter().any(|e| w.ends_with(e));
            if !shell_ext && !w.contains('/') {
                continue;
            }
            let p: PathBuf = cwd
                .join(w)
                .components()
                .filter(|c| !matches!(c, std::path::Component::CurDir))
                .collect();
            if !p.is_file() {
                continue;
            }
            if shell_ext || has_shell_shebang(&p) {
                out.push(p);
            }
        }
    }
    out
}

fn has_shell_shebang(p: &Path) -> bool {
    use std::io::Read;
    let mut buf = [0u8; 128];
    let Ok(mut f) = std::fs::File::open(p) else {
        return false;
    };
    let n = f.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    let Some(first) = head.lines().next().and_then(|l| l.strip_prefix("#!")) else {
        return false;
    };
    let words: Vec<String> = first.split_whitespace().map(String::from).collect();
    script::shell_dialect(&words).is_ok()
}

/// Everything loaded for one justfile tree.
struct Loaded {
    files: Vec<(Justfile, Settings)>,
    /// Per file: its group (a root or module with its imports), and whether
    /// it is one of the inputs itself (not an import or a module).
    roles: Vec<(usize, bool)>,
}

fn load(inputs: &[Input], follow: bool) -> Result<Loaded> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut roles = Vec::new();
    // Each root (and each module) starts a group sharing settings with its imports.
    let mut roots: Vec<(PathBuf, Option<String>, bool)> = inputs
        .iter()
        .map(|i| (i.path.clone(), i.source.clone(), true))
        .collect();
    roots.reverse();
    let mut groups = 0;
    while let Some((root, source, is_input)) = roots.pop() {
        let key = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if source.is_none() && !seen.insert(key) {
            continue;
        }
        let text = match source {
            Some(s) => s,
            None => read(&root)?,
        };
        let mut group = vec![justfile::parse(&root, text)];
        let mut i = 0;
        while follow && i < group.len() {
            let dir = group[i].dir().to_path_buf();
            for imp in group[i].imports.clone() {
                let p = dir.join(&imp.path);
                let key = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                if !p.is_file() {
                    if !imp.optional {
                        eprintln!("warning: {}: import `{}` not found", group[i].path.display(), imp.path);
                    }
                    continue;
                }
                if seen.insert(key) {
                    group.push(justfile::parse(&p, read(&p)?));
                }
            }
            for m in group[i].modules.clone() {
                match module_path(&dir, &m) {
                    Some(p) if p.is_file() => roots.push((p, None, false)),
                    _ if !m.optional => {
                        eprintln!("warning: {}: module `{}` not found", group[i].path.display(), m.name)
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        let mut settings = Settings::default();
        for jf in &group {
            settings.merge(&jf.settings);
        }
        roles.extend((0..group.len()).map(|k| (groups, is_input && k == 0)));
        groups += 1;
        files.extend(group.into_iter().map(|jf| (jf, settings.clone())));
    }
    Ok(Loaded { files, roles })
}

pub fn check(inputs: &[Input], cfg: &Config) -> Result<Report> {
    let loaded = load(inputs, cfg.follow_imports)?;
    let mut report = Report::default();
    let mut scripts: Vec<PathBuf> = Vec::new();
    let mut per_file: Vec<(usize, usize)> = Vec::new();

    for (jf, settings) in &loaded.files {
        let dir = jf.dir();
        let opts = script::Options {
            shell: cfg.shell.clone(),
            rc_directives: if cfg.use_rc { rc_directives(dir) } else { vec![] },
            env_names: dotenv_names(dir, settings),
        };
        let units = script::units(jf, settings, &opts);
        report
            .skipped
            .extend(units.skipped.into_iter().map(|s| (jf.path.clone(), s)));
        if cfg.follow_scripts {
            for u in &units.units {
                if u.kind == UnitKind::Backtick {
                    scripts.extend(referenced_scripts(u, dir));
                    continue;
                }
                let recipe = u
                    .recipe
                    .as_deref()
                    .and_then(|n| jf.recipes.iter().find(|r| r.name == n));
                if recipe.is_some_and(|r| r.has_attribute("no-cd")) {
                    continue;
                }
                let wd = recipe
                    .and_then(|r| r.attribute("working-directory"))
                    .and_then(|a| a.args.first().cloned())
                    .or_else(|| settings.working_directory.clone());
                let cwd = wd.map_or_else(|| dir.to_path_buf(), |w| dir.join(w));
                scripts.extend(referenced_scripts(u, &cwd));
            }
        }
        report.sources.insert(jf.path.clone(), jf.source.clone());
        let start = report.units.len();
        report
            .units
            .extend(units.units.into_iter().map(|u| (jf.path.clone(), u)));
        per_file.push((start, report.units.len()));
    }

    let mut diags = Vec::new();
    if cfg.run_shellcheck {
        diags.extend(cfg.shellcheck.check_units(&report.units)?);
        let mut seen = HashSet::new();
        scripts.retain(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())));
        for p in &scripts {
            if let Ok(s) = std::fs::read_to_string(p) {
                report.sources.insert(p.clone(), s);
            }
        }
        diags.extend(cfg.shellcheck.check_files(&scripts)?);
    }

    // JS024 (missing lint recipe) is about a whole justfile tree: only the
    // input files themselves, and only when no file in their tree runs
    // just-shellcheck.
    let linted_groups: HashSet<usize> = loaded
        .files
        .iter()
        .zip(&loaded.roles)
        .filter(|((jf, _), _)| lints::runs_just_shellcheck(jf))
        .map(|(_, (g, _))| *g)
        .collect();
    for (((jf, settings), (start, end)), (group, is_input)) in loaded.files.iter().zip(&per_file).zip(&loaded.roles) {
        let units: Vec<Unit> = report.units[*start..*end].iter().map(|(_, u)| u.clone()).collect();
        let cx = lints::Cx::new(&jf.path, jf, settings, &units);
        let keep_js024 = *is_input && !linted_groups.contains(group);
        diags.extend(
            lints::run(&cx, &cfg.lints)
                .into_iter()
                .filter(|d| keep_js024 || d.code != "JS024"),
        );
    }

    // JS006 explains SC2154 for recipe parameters better; keep one of them.
    let js006: HashSet<(PathBuf, usize, usize)> = diags
        .iter()
        .filter(|d| d.code == "JS006")
        .map(|d| (d.file.clone(), d.line, d.column))
        .collect();
    diags.retain(|d| !(d.code == "SC2154" && js006.contains(&(d.file.clone(), d.line, d.column))));

    diags.retain(|d| d.level >= cfg.severity && !cfg.exclude.iter().any(|e| excluded(e, d)));
    diags.sort_by(|a, b| (&a.file, a.line, a.column, &a.code).cmp(&(&b.file, b.line, b.column, &b.code)));
    diags.dedup_by(|a, b| a.file == b.file && a.line == b.line && a.column == b.column && a.code == b.code);
    report.diagnostics = diags;
    Ok(report)
}

fn excluded(pattern: &str, d: &Diagnostic) -> bool {
    let p = pattern.trim();
    let code_match = |code: &str| {
        p.eq_ignore_ascii_case(code)
            || p.strip_prefix("SC").or(Some(p)).and_then(|n| n.parse::<u32>().ok())
                == code.strip_prefix("SC").and_then(|n| n.parse().ok())
    };
    code_match(&d.code) || d.name.as_deref() == Some(p)
}

/// Fail early with a clear message if the shellcheck binary does not work.
pub fn ensure_shellcheck(sc: &shellcheck::Shellcheck) -> Result<String> {
    match sc.version() {
        Ok(v) => Ok(v),
        Err(e) => bail!("{e:#}"),
    }
}
