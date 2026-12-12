//! Running shellcheck and mapping its findings back into the justfile.

use crate::diagnostic::{Applicability, Diagnostic, Level, Replacement, Suppress, url_for};
use crate::script::{Unit, UnitKind};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How shellcheck is run.
#[derive(Debug, Clone)]
pub enum Backend {
    /// Run the `shellcheck` executable.
    Process(PathBuf),
    /// Call ShellCheck linked into this binary (the `embedded` feature).
    Embedded,
}

impl Backend {
    pub fn describe(&self) -> String {
        match self {
            Backend::Process(p) => format!("process ({})", p.display()),
            Backend::Embedded => "embedded (linked ShellCheck library)".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Shellcheck {
    pub backend: Backend,
    pub severity: Level,
    pub exclude: Vec<String>,
    pub enable: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct Output {
    pub(crate) comments: Vec<Comment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comment {
    file: String,
    line: usize,
    end_line: usize,
    column: usize,
    end_column: usize,
    level: String,
    code: u32,
    message: String,
    fix: Option<Fix>,
}

#[derive(Deserialize)]
struct Fix {
    replacements: Vec<RawReplacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReplacement {
    line: usize,
    end_line: usize,
    column: usize,
    end_column: usize,
    replacement: String,
}

/// Codes that report a "constant" value. They fire on interpolation
/// placeholders, which are constant only to shellcheck, so they are dropped
/// when the line has one. shellcheck often marks the operator rather than
/// the operand, so any placeholder on the line counts.
const PLACEHOLDER_NOISE: &[u32] = &[2050, 2078, 2157, 2193, 2194, 2195];
/// Codes dropped only when their range overlaps a placeholder.
const PLACEHOLDER_OVERLAP_NOISE: &[u32] = &[2034];

impl Shellcheck {
    fn program(&self) -> &Path {
        match &self.backend {
            Backend::Process(p) => p,
            Backend::Embedded => Path::new("shellcheck"),
        }
    }

    #[cfg_attr(not(feature = "embedded"), allow(dead_code))]
    fn sc_excludes(&self) -> Vec<u32> {
        self.exclude
            .iter()
            .filter_map(|c| c.trim().trim_start_matches("SC").parse().ok())
            .collect()
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(self.program());
        cmd.arg("--format=json1");
        cmd.arg(format!("--severity={}", self.severity.as_str()));
        let excl: Vec<&String> = self.exclude.iter().filter(|c| !c.starts_with("JS")).collect();
        if !excl.is_empty() {
            cmd.arg(format!(
                "--exclude={}",
                excl.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")
            ));
        }
        if !self.enable.is_empty() {
            cmd.arg(format!("--enable={}", self.enable.join(",")));
        }
        cmd
    }

    pub fn version(&self) -> Result<String> {
        #[cfg(feature = "embedded")]
        if let Backend::Embedded = self.backend {
            return Ok(shellcheck_shim::version());
        }
        if let Backend::Embedded = self.backend {
            bail!("this build of just-shellcheck does not include the `embedded` feature");
        }
        let out = Command::new(self.program())
            .arg("--version")
            .output()
            .with_context(|| not_found(self.program()))?;
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(text
            .lines()
            .find_map(|l| l.strip_prefix("version: "))
            .unwrap_or("unknown")
            .trim()
            .to_string())
    }

    fn run(&self, cmd: Command, files: &[PathBuf]) -> Result<Vec<Comment>> {
        let mut all = Vec::new();
        for chunk in files.chunks(200) {
            let mut c = Command::new(cmd.get_program());
            c.args(cmd.get_args());
            if let Some(dir) = cmd.get_current_dir() {
                c.current_dir(dir);
            }
            c.args(chunk);
            let out = c.output().with_context(|| not_found(self.program()))?;
            // Exit 0: clean, 1: findings. Anything else is a usage error.
            if !matches!(out.status.code(), Some(0 | 1)) {
                bail!(
                    "shellcheck failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            let parsed: Output =
                serde_json::from_slice(&out.stdout).context("could not parse shellcheck's JSON output")?;
            all.extend(parsed.comments);
        }
        Ok(all)
    }

    /// Check generated units. `units` pairs each unit with the justfile it came from.
    pub fn check_units(&self, units: &[(PathBuf, Unit)]) -> Result<Vec<Diagnostic>> {
        if units.is_empty() {
            return Ok(vec![]);
        }
        let mut index = HashMap::new();
        let comments = if let Backend::Embedded = self.backend {
            let scripts: Vec<(String, String)> = units
                .iter()
                .enumerate()
                .map(|(i, (_, u))| {
                    let name = format!("unit-{i}.{}", u.shell);
                    index.insert(name.clone(), i);
                    (name, u.render())
                })
                .collect();
            self.run_embedded(&scripts)?
        } else {
            let dir = tempfile::tempdir().context("could not create a temporary directory")?;
            let mut files = Vec::new();
            for (i, (_, unit)) in units.iter().enumerate() {
                let p = dir.path().join(format!("unit-{i}.{}", unit.shell));
                std::fs::write(&p, unit.render())?;
                index.insert(p.to_string_lossy().into_owned(), i);
                files.push(p);
            }
            let mut cmd = self.command();
            // Configuration from .shellcheckrc is injected as directives instead.
            cmd.arg("--norc");
            self.run(cmd, &files)?
        };
        let mut out = Vec::new();
        for c in comments {
            let Some(&i) = index.get(&c.file) else { continue };
            let (path, unit) = &units[i];
            if let Some(d) = map_comment(path, unit, &c) {
                out.push(d);
            }
        }
        Ok(out)
    }

    /// Check script files that recipes call, as they are on disk.
    pub fn check_files(&self, files: &[PathBuf]) -> Result<Vec<Diagnostic>> {
        if files.is_empty() {
            return Ok(vec![]);
        }
        let comments = if let Backend::Embedded = self.backend {
            let scripts: Vec<(String, String)> = files
                .iter()
                .filter_map(|p| Some((p.to_string_lossy().into_owned(), std::fs::read_to_string(p).ok()?)))
                .collect();
            self.run_embedded(&scripts)?
        } else {
            self.run(self.command(), files)?
        };
        Ok(comments
            .into_iter()
            .map(|c| {
                let code = format!("SC{}", c.code);
                Diagnostic {
                    file: PathBuf::from(&c.file),
                    line: c.line,
                    column: c.column,
                    end_line: c.end_line,
                    end_column: c.end_column,
                    level: Level::parse(&c.level),
                    url: url_for(&code),
                    code,
                    name: None,
                    group: None,
                    help: None,
                    message: c.message,
                    recipe: None,
                    fix: c
                        .fix
                        .map(|f| {
                            f.replacements
                                .into_iter()
                                .map(|r| Replacement {
                                    line: r.line,
                                    column: r.column,
                                    end_line: r.end_line,
                                    end_column: r.end_column,
                                    replacement: r.replacement,
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    applicability: Applicability::MachineApplicable,
                    suppress: Some(Suppress {
                        line: c.line,
                        recipe_line: None,
                        indent: String::new(),
                        prefix: String::new(),
                    }),
                }
            })
            .collect())
    }
}

fn not_found(program: &Path) -> String {
    format!(
        "could not run `{}`; is shellcheck installed? (https://github.com/koalaman/shellcheck#installing)",
        program.display()
    )
}

impl Shellcheck {
    /// Check in-memory scripts with the linked ShellCheck library.
    #[allow(unused_variables)]
    fn run_embedded(&self, scripts: &[(String, String)]) -> Result<Vec<Comment>> {
        #[cfg(feature = "embedded")]
        {
            let req = shellcheck_shim::Request {
                severity: self.severity.as_str().to_string(),
                exclude: self.sc_excludes(),
                enable: self.enable.clone(),
                files: scripts
                    .iter()
                    .map(|(name, script)| shellcheck_shim::File {
                        name: name.clone(),
                        script: script.clone(),
                    })
                    .collect(),
            };
            let out: Output = serde_json::from_str(&shellcheck_shim::check(&req)?)
                .context("could not parse the embedded ShellCheck's output")?;
            Ok(out.comments)
        }
        #[cfg(not(feature = "embedded"))]
        bail!("this build of just-shellcheck does not include the `embedded` feature")
    }
}

/// Map a generated (line, column), both 1-based, to the source.
fn map_pos(unit: &Unit, line: usize, col: usize) -> Option<(usize, usize)> {
    let gl = unit.lines.get(line.checked_sub(1)?)?;
    let o = gl.origin.as_ref()?;
    Some((o.line + 1, o.src_col(col.saturating_sub(1)) + 1))
}

fn map_comment(path: &Path, unit: &Unit, c: &Comment) -> Option<Diagnostic> {
    let gl = unit.lines.get(c.line.checked_sub(1)?)?;
    let origin = gl.origin.as_ref()?;
    let (line, column) = map_pos(unit, c.line, c.column)?;
    let (end_line, end_column) = map_pos(unit, c.end_line, c.end_column).unwrap_or_else(|| {
        // The range ends on a generated line: stop at the end of this one.
        (line, origin.src_col(usize::MAX) + 1)
    });

    if PLACEHOLDER_NOISE.contains(&c.code) && !origin.placeholders.is_empty() {
        return None;
    }
    if PLACEHOLDER_OVERLAP_NOISE.contains(&c.code) && c.line == c.end_line {
        let (s, e) = (c.column.saturating_sub(1), c.end_column.saturating_sub(1));
        if origin.in_placeholder(s, e.max(s + 1)) {
            return None;
        }
    }

    let mut fix = Vec::new();
    if let Some(f) = &c.fix {
        for r in &f.replacements {
            let ok_line = |l: usize, col: usize| {
                unit.lines
                    .get(l.wrapping_sub(1))
                    .and_then(|g| g.origin.as_ref())
                    .is_some_and(|o| !o.splits_placeholder(col.saturating_sub(1)))
            };
            if !ok_line(r.line, r.column) || !ok_line(r.end_line, r.end_column) {
                fix.clear();
                break;
            }
            let (l1, c1) = map_pos(unit, r.line, r.column)?;
            let (l2, c2) = map_pos(unit, r.end_line, r.end_column)?;
            fix.push(Replacement {
                line: l1,
                column: c1,
                end_line: l2,
                end_column: c2,
                replacement: r.replacement.clone(),
            });
        }
    }

    let suppress_line = match unit.kind {
        UnitKind::Linewise | UnitKind::Backtick => unit.command_line.map_or(line, |l| l + 1),
        UnitKind::Shebang | UnitKind::Script => line,
    };
    let code = format!("SC{}", c.code);
    Some(Diagnostic {
        file: path.to_path_buf(),
        line,
        column,
        end_line: end_line.max(line),
        end_column: if end_line < line { column } else { end_column },
        level: Level::parse(&c.level),
        url: url_for(&code),
        code,
        name: None,
        group: None,
        help: None,
        message: c.message.clone(),
        recipe: unit.recipe.clone(),
        fix,
        applicability: Applicability::MachineApplicable,
        suppress: match unit.kind {
            UnitKind::Backtick => None,
            _ => Some(Suppress {
                line: suppress_line,
                recipe_line: unit.recipe_directive_line.map(|l| l + 1),
                indent: unit.indent.clone(),
                prefix: unit.comment_prefix.clone(),
            }),
        },
    })
}
