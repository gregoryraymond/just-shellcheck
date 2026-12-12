use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Style,
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s {
            "error" => Level::Error,
            "warning" => Level::Warning,
            "info" => Level::Info,
            _ => Level::Style,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Info => "info",
            Level::Style => "style",
        }
    }
}

/// How safe a fix is, as in clippy and rustfix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Applicability {
    /// Keeps the recipe's behaviour; `--fix` applies it.
    #[default]
    MachineApplicable,
    /// Probably what you want, but can change behaviour in edge cases (for
    /// example an empty argument, or when a value is computed). Applied only
    /// with `--fix --unsafe-fixes`.
    MaybeIncorrect,
}

/// One text replacement; positions are 1-based, end column exclusive.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub replacement: String,
}

/// Where to insert a `# shellcheck disable=...` comment to silence a diagnostic.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Suppress {
    /// 1-based line above which to insert a directive for this diagnostic only.
    pub line: usize,
    /// 1-based line above which to insert a directive for the whole recipe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe_line: Option<usize>,
    /// Indentation for the inserted comment.
    pub indent: String,
    /// Text to put before `#` (`@` for linewise recipes so just does not echo it).
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub file: PathBuf,
    /// 1-based.
    pub line: usize,
    /// 1-based, in characters.
    pub column: usize,
    pub end_line: usize,
    /// 1-based, exclusive.
    pub end_column: usize,
    pub level: Level,
    /// `SC2086`, or `JS001` for checks done by just-shellcheck itself.
    pub code: String,
    /// Lint name for just-shellcheck's own checks (`line-state-lost`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Lint group for just-shellcheck's own checks (`suggestion`).
    /// Suggestions are left out of bulk fixes and the exit status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub message: String,
    /// Clippy-style suggestion text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fix: Vec<Replacement>,
    /// Whether `fix` keeps the behaviour (meaningless when `fix` is empty).
    pub applicability: Applicability,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppress: Option<Suppress>,
    pub url: String,
}

impl Diagnostic {
    /// A suggestion (JS024): advice, applied only when picked one at a time,
    /// and not a reason to fail.
    pub fn is_suggestion(&self) -> bool {
        self.group.as_deref() == Some("suggestion")
    }
}

pub fn url_for(code: &str) -> String {
    if code.starts_with("SC") {
        format!("https://www.shellcheck.net/wiki/{code}")
    } else {
        format!(
            "https://github.com/gregoryraymond/just-shellcheck/blob/main/docs/checks.md#{}",
            code.to_lowercase()
        )
    }
}
