//! Output formats.

use crate::diagnostic::{Applicability, Diagnostic, Level};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    /// Rustc/clippy-style output with source snippets.
    Human,
    /// `file:line:col: level: message [code]`, one per line.
    Gcc,
    /// A JSON array, for editors and tools.
    Json,
    /// GitHub Actions workflow annotations.
    Github,
}

struct Style {
    color: bool,
}

impl Style {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    fn level(&self, l: Level) -> String {
        let code = match l {
            Level::Error => "1;31",
            Level::Warning => "1;33",
            Level::Info => "1;32",
            Level::Style => "1;36",
        };
        self.paint(code, l.as_str())
    }
}

fn display(path: &Path) -> String {
    let cwd = std::env::current_dir().ok();
    cwd.and_then(|c| path.strip_prefix(&c).ok().map(|p| p.display().to_string()))
        .unwrap_or_else(|| path.display().to_string())
}

pub fn render(format: Format, diags: &[Diagnostic], sources: &BTreeMap<PathBuf, String>, color: bool) -> String {
    match format {
        Format::Json => serde_json::to_string_pretty(diags).unwrap() + "\n",
        Format::Gcc => diags
            .iter()
            .map(|d| {
                let level = if d.level == Level::Style || d.level == Level::Info {
                    "note"
                } else {
                    d.level.as_str()
                };
                format!(
                    "{}:{}:{}: {level}: {} [{}]\n",
                    display(&d.file),
                    d.line,
                    d.column,
                    d.message,
                    d.code
                )
            })
            .collect(),
        Format::Github => diags
            .iter()
            .map(|d| {
                let level = match d.level {
                    Level::Error => "error",
                    Level::Warning => "warning",
                    _ => "notice",
                };
                let msg = d.message.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
                format!(
                    "::{level} file={},line={},col={},endLine={},endColumn={},title={}::{msg}\n",
                    display(&d.file),
                    d.line,
                    d.column,
                    d.end_line,
                    d.end_column,
                    d.code
                )
            })
            .collect(),
        Format::Human => human(diags, sources, &Style { color }),
    }
}

fn human(diags: &[Diagnostic], sources: &BTreeMap<PathBuf, String>, st: &Style) -> String {
    let mut out = String::new();
    for d in diags {
        let tag = match &d.name {
            Some(name) => format!("{}[{}]", d.code, name),
            None => d.code.clone(),
        };
        let _ = writeln!(
            out,
            "{}{}: {}",
            st.level(d.level),
            st.paint("1", &format!("[{tag}]")),
            st.paint("1", &d.message)
        );
        let lines: Vec<&str> = sources.get(&d.file).map(|s| s.lines().collect()).unwrap_or_default();
        let width = (d.end_line.max(d.line)).to_string().len();
        let pad = " ".repeat(width);
        let blue = |s: &str| st.paint("1;34", s);
        let mut loc = format!("{}:{}:{}", display(&d.file), d.line, d.column);
        if let Some(r) = &d.recipe {
            loc.push_str(&format!(" (recipe `{r}`)"));
        }
        let _ = writeln!(out, "{pad}{} {loc}", blue("-->"));
        if let Some(text) = lines.get(d.line - 1) {
            let _ = writeln!(out, "{pad} {}", blue("|"));
            let _ = writeln!(out, "{} {} {}", blue(&format!("{:>width$}", d.line)), blue("|"), text);
            let start = d.column - 1;
            let end = if d.end_line == d.line {
                d.end_column.max(d.column + 1) - 1
            } else {
                text.chars().count().max(start + 1)
            };
            // Keep tabs so the marker lines up with the source.
            let lead: String = text
                .chars()
                .take(start)
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect();
            let marker = "^".repeat(end.saturating_sub(start).max(1));
            let color = match d.level {
                Level::Error => "1;31",
                Level::Warning => "1;33",
                Level::Info => "1;32",
                Level::Style => "1;36",
            };
            let _ = writeln!(out, "{pad} {} {lead}{}", blue("|"), st.paint(color, &marker));
            if let Some(help) = &d.help {
                let _ = writeln!(out, "{pad} {}", blue("|"));
                let _ = writeln!(out, "{pad} {} {}: {help}", blue("="), st.paint("1", "help"));
            } else if !d.fix.is_empty() {
                let _ = writeln!(out, "{pad} {}", blue("|"));
                let _ = writeln!(out, "{pad} {} {}: a fix is available", blue("="), st.paint("1", "help"));
            }
            if !d.fix.is_empty() && d.applicability == Applicability::MaybeIncorrect {
                let _ = writeln!(
                    out,
                    "{pad} {} {}: this fix can change behaviour; apply it with `--fix --unsafe-fixes`",
                    blue("="),
                    st.paint("1", "note")
                );
            }
        }
        let _ = writeln!(out, "{pad} {} {}: {}", blue("="), st.paint("1", "note"), d.url);
        out.push('\n');
    }
    if !diags.is_empty() {
        let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
        let mut parts = Vec::new();
        for (l, n) in [
            (Level::Error, "error"),
            (Level::Warning, "warning"),
            (Level::Info, "info"),
            (Level::Style, "style"),
        ] {
            let c = count(l);
            if c > 0 {
                parts.push(format!(
                    "{c} {n}{}",
                    if c == 1 || n == "info" || n == "style" { "" } else { "s" }
                ));
            }
        }
        let with_fix = diags.iter().filter(|d| !d.fix.is_empty());
        let fixable = with_fix
            .clone()
            .filter(|d| d.applicability == Applicability::MachineApplicable)
            .count();
        let unsafe_fixable = with_fix.count() - fixable;
        let _ = write!(out, "{}: {}", st.paint("1", "summary"), parts.join(", "));
        match (fixable, unsafe_fixable) {
            (0, 0) => {}
            (f, 0) => {
                let _ = write!(out, " ({f} fixable with `--fix`)");
            }
            (0, u) => {
                let _ = write!(out, " ({u} fixable with `--fix --unsafe-fixes`)");
            }
            (f, u) => {
                let _ = write!(out, " ({f} fixable with `--fix`, {u} more with `--unsafe-fixes`)");
            }
        }
        out.push('\n');
    }
    out
}
