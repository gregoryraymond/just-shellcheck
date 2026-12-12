//! just-shellcheck's own lints, in the spirit of clippy.
//!
//! Every lint has a code (`JS001`), a kebab-case name, a group and a long
//! explanation. Groups decide the default level:
//!
//! | group       | default | reported as |
//! |-------------|---------|-------------|
//! | correctness | deny    | error       |
//! | suspicious  | warn    | warning     |
//! | complexity  | warn    | info        |
//! | style       | warn    | style       |
//! | pedantic    | allow   | info        |
//! | suggestion  | warn    | info        |
//!
//! Levels can be changed on the command line (`--allow`, `--warn`, `--deny`,
//! with a lint name, code, group, or `all` for every group but pedantic and suggestion) or in
//! the justfile with a comment:
//!
//! ```just
//! # just-shellcheck: allow(unquoted-interpolation) deny(noisy-echo)
//! ```
//!
//! A comment not attached to a recipe applies to the whole file; one directly
//! above a recipe, or at the top of its body, applies to that recipe; one
//! further down a recipe body applies to the next line.
//!
//! To add a lint: write a `fn(&Cx, &mut Vec<Finding>)` and a [`Lint`] constant
//! in the `rules` module of its group, and list it in [`LINTS`].

use crate::diagnostic::{Applicability, Diagnostic, Level, Replacement, Suppress, url_for};
use crate::justfile::{Directive, Justfile, Recipe, Settings, lint_attributes};
use crate::script::Unit;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Correctness,
    Suspicious,
    /// Shell code that re-implements something just already does.
    Complexity,
    Style,
    Pedantic,
    /// Advice about the justfile as a whole. Not part of `all`, so
    /// `--deny all` does not make a suggestion an error.
    Suggestion,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Correctness => "correctness",
            Group::Suspicious => "suspicious",
            Group::Complexity => "complexity",
            Group::Style => "style",
            Group::Pedantic => "pedantic",
            Group::Suggestion => "suggestion",
        }
    }
    fn default_level(self) -> LintLevel {
        match self {
            Group::Correctness => LintLevel::Deny,
            Group::Suspicious | Group::Complexity | Group::Style | Group::Suggestion => LintLevel::Warn,
            Group::Pedantic => LintLevel::Allow,
        }
    }
    fn all() -> [Group; 6] {
        [
            Group::Correctness,
            Group::Suspicious,
            Group::Complexity,
            Group::Style,
            Group::Pedantic,
            Group::Suggestion,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LintLevel {
    Allow,
    Warn,
    Deny,
}

impl LintLevel {
    pub fn parse(s: &str) -> Option<LintLevel> {
        match s {
            "allow" => Some(LintLevel::Allow),
            "warn" => Some(LintLevel::Warn),
            "deny" | "forbid" => Some(LintLevel::Deny),
            _ => None,
        }
    }
}

pub type CheckFn = fn(&Cx, &mut Vec<Finding>);

pub struct Lint {
    pub code: &'static str,
    pub name: &'static str,
    pub group: Group,
    /// One line.
    pub summary: &'static str,
    /// Markdown: what it does, why it is bad, an example.
    pub explanation: &'static str,
    pub check: CheckFn,
}

impl Lint {
    fn matches(&self, key: &str) -> bool {
        key.eq_ignore_ascii_case(self.code)
            || key == self.name
            || key == self.group.name()
            // Like clippy: `all` is every group except pedantic (and
            // suggestion, which is advice, not a problem).
            || (key == "all" && !matches!(self.group, Group::Pedantic | Group::Suggestion))
            || key == format!("just::{}", self.name)
    }
}

pub use crate::rules::LINTS;

pub fn find(key: &str) -> Option<&'static Lint> {
    LINTS
        .iter()
        .find(|l| key.eq_ignore_ascii_case(l.code) || key == l.name || key == format!("just::{}", l.name))
}

/// Is `key` a lint code, name, group or `all`?
pub fn is_known(key: &str) -> bool {
    key == "all" || Group::all().iter().any(|g| g.name() == key) || find(key).is_some()
}

/// A problem found by a lint, before levels are applied.
#[derive(Debug, Clone)]
pub struct Finding {
    pub lint: &'static str,
    /// 0-based source position; end column exclusive.
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub message: String,
    /// Clippy-style `help:` text describing the suggestion.
    pub help: Option<String>,
    /// Suggested edit (0-based positions).
    pub fix: Vec<Replacement>,
    /// Whether `fix` is certain to keep the recipe's behaviour.
    pub applicability: Applicability,
    pub recipe: Option<String>,
    /// Unit the finding is in, for suppression comments.
    pub unit: Option<usize>,
}

/// What a lint sees: one justfile and the shell units built from it.
pub struct Cx<'a> {
    pub path: &'a Path,
    pub justfile: &'a Justfile,
    pub settings: &'a Settings,
    pub units: &'a [Unit],
    pub lines: Vec<&'a str>,
}

impl<'a> Cx<'a> {
    pub fn new(path: &'a Path, justfile: &'a Justfile, settings: &'a Settings, units: &'a [Unit]) -> Self {
        Cx {
            path,
            justfile,
            settings,
            units,
            lines: justfile.source.lines().collect(),
        }
    }

    pub fn recipe(&self, name: &str) -> Option<&'a Recipe> {
        self.justfile.recipes.iter().find(|r| r.name == name)
    }

    /// Source line `line` (0-based) as chars.
    pub fn chars(&self, line: usize) -> Vec<char> {
        self.lines.get(line).map(|l| l.chars().collect()).unwrap_or_default()
    }
}

/// Lint levels set on the command line, in order; later entries win.
#[derive(Debug, Clone, Default)]
pub struct LintConfig {
    pub overrides: Vec<(String, LintLevel)>,
}

impl LintConfig {
    fn level(&self, lint: &Lint, scoped: &[(String, LintLevel)]) -> LintLevel {
        let mut level = lint.group.default_level();
        for (key, l) in self.overrides.iter().chain(scoped) {
            if lint.matches(key) {
                level = *l;
            }
        }
        level
    }

    /// Is any lint enabled at all? Used to skip work.
    pub fn any_enabled(&self) -> bool {
        LINTS.iter().any(|l| self.level(l, &[]) != LintLevel::Allow)
    }
}

/// `# just-shellcheck:` comments, resolved to the lines they cover.
struct Scopes {
    file: Vec<(String, LintLevel)>,
    recipe: HashMap<String, Vec<(String, LintLevel)>>,
    /// Keyed by the 0-based source line of the command they precede.
    line: HashMap<usize, Vec<(String, LintLevel)>>,
}

fn attrs(ds: &[Directive]) -> Vec<(String, LintLevel)> {
    ds.iter()
        .flat_map(|d| lint_attributes(&d.text))
        .filter_map(|(l, n)| Some((n, LintLevel::parse(&l)?)))
        .collect()
}

impl Scopes {
    fn new(jf: &Justfile, lines: &[&str]) -> Scopes {
        let mut s = Scopes {
            file: attrs(&jf.directives),
            recipe: HashMap::new(),
            line: HashMap::new(),
        };
        for r in &jf.recipes {
            s.recipe.entry(r.name.clone()).or_default().extend(attrs(&r.directives));
            let mut pending = Vec::new();
            let mut seen_command = false;
            for b in &r.body {
                let t = lines.get(b.line).copied().unwrap_or("");
                let found: Vec<_> = lint_attributes(t)
                    .into_iter()
                    .filter_map(|(l, n)| Some((n, LintLevel::parse(&l)?)))
                    .collect();
                if !found.is_empty() {
                    if seen_command {
                        pending.extend(found);
                    } else {
                        // Before the first command: applies to the whole recipe.
                        s.recipe.entry(r.name.clone()).or_default().extend(found);
                    }
                } else if !t.trim().is_empty() && !t.trim_start().trim_start_matches(['@', '-']).starts_with('#') {
                    seen_command = true;
                    if !pending.is_empty() {
                        s.line.insert(b.line, std::mem::take(&mut pending));
                    }
                }
            }
        }
        s
    }

    fn for_finding(&self, f: &Finding, cx: &Cx) -> Vec<(String, LintLevel)> {
        let mut v = self.file.clone();
        if let Some(r) = &f.recipe {
            v.extend(self.recipe.get(r).cloned().unwrap_or_default());
        }
        let cmd_line = f
            .unit
            .and_then(|u| cx.units.get(u))
            .and_then(|u| u.command_line)
            .unwrap_or(f.line);
        for l in [cmd_line, f.line] {
            v.extend(self.line.get(&l).cloned().unwrap_or_default());
        }
        v
    }
}

/// Run every enabled lint over one justfile.
pub fn run(cx: &Cx, config: &LintConfig) -> Vec<Diagnostic> {
    let scopes = Scopes::new(cx.justfile, &cx.lines);
    let mut out = Vec::new();
    for lint in LINTS {
        // Skip lints that are allowed everywhere.
        let globally = config.level(lint, &scopes.file);
        let maybe_enabled = globally != LintLevel::Allow
            || scopes
                .recipe
                .values()
                .chain(scopes.line.values())
                .flatten()
                .any(|(k, l)| *l != LintLevel::Allow && lint.matches(k));
        if !maybe_enabled {
            continue;
        }
        let mut findings = Vec::new();
        (lint.check)(cx, &mut findings);
        for f in findings {
            let level = config.level(lint, &scopes.for_finding(&f, cx));
            let level = match level {
                LintLevel::Allow => continue,
                LintLevel::Deny => Level::Error,
                LintLevel::Warn => match lint.group {
                    Group::Correctness | Group::Suspicious => Level::Warning,
                    Group::Complexity | Group::Pedantic | Group::Suggestion => Level::Info,
                    Group::Style => Level::Style,
                },
            };
            out.push(to_diagnostic(cx, lint, f, level));
        }
    }
    out
}

fn to_diagnostic(cx: &Cx, lint: &Lint, f: Finding, level: Level) -> Diagnostic {
    let unit = f.unit.and_then(|u| cx.units.get(u));
    let suppress = unit.map(|u| Suppress {
        line: u.command_line.map_or(f.line, |l| l) + 1,
        recipe_line: u.recipe_directive_line.map(|l| l + 1),
        indent: u.indent.clone(),
        prefix: u.comment_prefix.clone(),
    });
    Diagnostic {
        file: cx.path.to_path_buf(),
        line: f.line + 1,
        column: f.column + 1,
        end_line: f.end_line + 1,
        end_column: f.end_column + 1,
        level,
        code: lint.code.to_string(),
        name: Some(lint.name.to_string()),
        group: Some(lint.group.name().to_string()),
        message: f.message,
        help: f.help,
        recipe: f.recipe,
        fix: f
            .fix
            .into_iter()
            .map(|r| Replacement {
                line: r.line + 1,
                column: r.column + 1,
                end_line: r.end_line + 1,
                end_column: r.end_column + 1,
                replacement: r.replacement,
            })
            .collect(),
        suppress,
        applicability: f.applicability,
        url: url_for(lint.code),
    }
}

/// `--list-lints` output.
pub fn list(config: &LintConfig) -> String {
    let mut s = String::new();
    for g in Group::all() {
        s.push_str(&format!("{} (default: {:?})\n", g.name(), g.default_level()).to_lowercase());
        for l in LINTS.iter().filter(|l| l.group == g) {
            let level = format!("{:?}", config.level(l, &[])).to_lowercase();
            s.push_str(&format!("  {}  {:<28} {:<6} {}\n", l.code, l.name, level, l.summary));
        }
    }
    s
}

/// `--explain` output.
pub fn explain(lint: &Lint) -> String {
    format!(
        "{} {} ({}, {} by default)\n\n{}\n\n{}\n",
        lint.code,
        lint.name,
        lint.group.name(),
        format!("{:?}", lint.group.default_level()).to_lowercase(),
        lint.summary,
        lint.explanation.trim()
    )
}

/// Markdown reference for every lint (docs/checks.md).
pub fn markdown() -> String {
    let mut s = String::from(
        "# just-shellcheck lints\n\n\
         These checks are done by just-shellcheck itself, on top of shellcheck.\n\
         They catch mistakes that come from how `just` runs recipes.\n\n\
         Change a lint's level with `--allow`, `--warn` or `--deny` with a code, a name, a group, or\n\
         `all` (every group except pedantic and suggestion),\n\
         or with a comment in the justfile:\n\n\
         ```just\n# just-shellcheck: allow(unquoted-interpolation) deny(noisy-echo)\n```\n\n\
         A comment that is not attached to a recipe applies to the whole file, one directly above a\n\
         recipe or at the top of its body applies to that recipe, and one further down a recipe body\n\
         applies to the next line.\n\n\
         <!-- Generated by `just-shellcheck --lint-docs`. -->\n\n\
         | Code | Name | Group | Default | Summary |\n|---|---|---|---|---|\n",
    );
    for l in LINTS {
        s.push_str(&format!(
            "| [{}](#{}) | `{}` | {} | {} | {} |\n",
            l.code,
            l.code.to_lowercase(),
            l.name,
            l.group.name(),
            format!("{:?}", l.group.default_level()).to_lowercase(),
            l.summary
        ));
    }
    for l in LINTS {
        s.push_str(&format!(
            "\n## {}\n\n`{}` · {} · {} by default\n\n{}\n\n{}\n",
            l.code,
            l.name,
            l.group.name(),
            format!("{:?}", l.group.default_level()).to_lowercase(),
            l.summary,
            l.explanation.trim()
        ));
    }
    s
}
