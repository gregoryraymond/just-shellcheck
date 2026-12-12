#![forbid(unsafe_code)]
use anyhow::{Result, bail};
use clap::{ArgAction, CommandFactory, FromArgMatches, Parser, ValueEnum};
use just_lints::{self as lints, LintConfig, LintLevel};
use just_shellcheck::diagnostic::Level;
use just_shellcheck::output::{self, Format};
use just_shellcheck::shellcheck::{Backend, Shellcheck};
use just_shellcheck::{Config, Input};
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Severity {
    Style,
    Info,
    Warning,
    Error,
}

impl From<Severity> for Level {
    fn from(s: Severity) -> Level {
        match s {
            Severity::Style => Level::Style,
            Severity::Info => Level::Info,
            Severity::Warning => Level::Warning,
            Severity::Error => Level::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BackendChoice {
    /// The embedded library if this build has it, else the executable.
    Auto,
    /// ShellCheck linked into this binary (needs the `embedded` feature).
    Embedded,
    /// The `shellcheck` executable.
    Process,
}

/// Run shellcheck on the shell code inside justfiles: recipe bodies, shebang
/// and [script] recipes, and backtick expressions. Diagnostics point at the
/// justfile itself. Also runs just-specific lints (see --list-lints).
#[derive(Debug, Parser)]
#[command(version, max_term_width = 100)]
struct Cli {
    /// Justfiles or directories to check. Defaults to the justfile just would
    /// use from the current directory. `-` reads from stdin.
    paths: Vec<PathBuf>,

    /// Output format.
    #[arg(short, long, value_enum, default_value_t = Format::Human)]
    format: Format,

    /// Minimum severity to report.
    #[arg(short = 'S', long, value_enum, default_value_t = Severity::Style)]
    severity: Severity,

    /// Codes or lint names to ignore (SC2086, 2086, JS004, noisy-echo).
    #[arg(short, long, value_delimiter = ',')]
    exclude: Vec<String>,

    /// Optional shellcheck checks to enable (see `shellcheck --list-optional`).
    #[arg(short = 'o', long, value_delimiter = ',')]
    enable: Vec<String>,

    /// Treat all shell code as this dialect (sh, bash, dash, ksh).
    #[arg(short, long)]
    shell: Option<String>,

    /// Allow a lint (code, name, group or `all`). Repeatable; later flags win.
    #[arg(short = 'A', long, value_name = "LINT", action = ArgAction::Append)]
    allow: Vec<String>,

    /// Report a lint as a warning.
    #[arg(short = 'W', long, value_name = "LINT", action = ArgAction::Append)]
    warn: Vec<String>,

    /// Report a lint as an error.
    #[arg(short = 'D', long, value_name = "LINT", action = ArgAction::Append)]
    deny: Vec<String>,

    /// Apply suggested fixes to the files, then report what is left.
    #[arg(long)]
    fix: bool,

    /// With --fix, also apply fixes marked maybe-incorrect: they can change
    /// behaviour in edge cases (empty arguments, when values are computed).
    #[arg(long, requires = "fix")]
    unsafe_fixes: bool,

    /// File name to use for text read from stdin; imports resolve from it.
    #[arg(long, value_name = "PATH")]
    stdin_filename: Option<PathBuf>,

    /// Don't follow `import` and `mod` statements.
    #[arg(long)]
    no_imports: bool,

    /// Don't check script files that recipes run (./scripts/build.sh).
    #[arg(long)]
    no_scripts: bool,

    /// Only run just-shellcheck's own lints.
    #[arg(long)]
    no_shellcheck: bool,

    /// Ignore .shellcheckrc files.
    #[arg(long)]
    norc: bool,

    /// How to run ShellCheck.
    #[arg(long, value_enum, default_value_t = BackendChoice::Auto)]
    backend: BackendChoice,

    /// Path of the shellcheck executable (implies --backend process).
    #[arg(long, env = "SHELLCHECK_PATH", value_name = "PATH")]
    shellcheck_path: Option<PathBuf>,

    /// When to use colors.
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    color: ColorChoice,

    /// List just-shellcheck's own lints and exit.
    #[arg(long)]
    list_lints: bool,

    /// Explain a lint (code or name) and exit.
    #[arg(long, value_name = "LINT")]
    explain: Option<String>,

    /// Print the lint reference as Markdown and exit.
    #[arg(long, hide = true)]
    lint_docs: bool,

    /// Print the shell scripts generated from the justfile and exit.
    #[arg(long)]
    dump_scripts: bool,

    /// Print how ShellCheck is run and its version, then exit.
    #[arg(long)]
    print_backend: bool,
}

/// `--allow/--warn/--deny` in command-line order.
fn lint_overrides(matches: &clap::ArgMatches) -> Result<Vec<(String, LintLevel)>> {
    let mut v = Vec::new();
    for (id, level) in [
        ("allow", LintLevel::Allow),
        ("warn", LintLevel::Warn),
        ("deny", LintLevel::Deny),
    ] {
        if let (Some(vals), Some(idx)) = (matches.get_many::<String>(id), matches.indices_of(id)) {
            for (val, i) in vals.zip(idx) {
                for key in val.split(',') {
                    let key = key.trim();
                    if !lints::is_known(key) {
                        bail!("unknown lint `{key}` (see --list-lints)");
                    }
                    v.push((i, key.to_string(), level));
                }
            }
        }
    }
    v.sort_by_key(|(i, ..)| *i);
    Ok(v.into_iter().map(|(_, k, l)| (k, l)).collect())
}

fn inputs(cli: &Cli) -> Result<Vec<Input>> {
    let mut out = Vec::new();
    if cli.paths.is_empty() && cli.stdin_filename.is_some() || cli.paths.iter().any(|p| p.as_os_str() == "-") {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        let path = match &cli.stdin_filename {
            Some(p) => std::path::absolute(p)?,
            None => std::env::current_dir()?.join("justfile"),
        };
        out.push(Input { path, source: Some(s) });
    }
    for p in cli.paths.iter().filter(|p| p.as_os_str() != "-") {
        if p.is_dir() {
            match just_shellcheck::find_in_dir(p) {
                Some(j) => out.push(Input { path: j, source: None }),
                None => bail!("no justfile in {}", p.display()),
            }
        } else if p.exists() {
            out.push(Input {
                path: p.clone(),
                source: None,
            });
        } else {
            bail!("{} does not exist", p.display());
        }
    }
    if out.is_empty() {
        let cwd = std::env::current_dir()?;
        match just_shellcheck::find_upwards(&cwd) {
            Some(j) => out.push(Input { path: j, source: None }),
            None => bail!("no justfile found in {} or its parents", cwd.display()),
        }
    }
    Ok(out)
}

fn backend(cli: &Cli) -> Result<Backend> {
    if let Some(p) = &cli.shellcheck_path {
        return Ok(Backend::Process(p.clone()));
    }
    let embedded = cfg!(feature = "embedded");
    Ok(match cli.backend {
        BackendChoice::Process => Backend::Process("shellcheck".into()),
        BackendChoice::Embedded if !embedded => {
            bail!("this build does not include the embedded ShellCheck; rebuild with `--features embedded`")
        }
        BackendChoice::Embedded => Backend::Embedded,
        BackendChoice::Auto if embedded => Backend::Embedded,
        BackendChoice::Auto => Backend::Process("shellcheck".into()),
    })
}

fn run() -> Result<ExitCode> {
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches)?;
    let lint_cfg = LintConfig {
        overrides: lint_overrides(&matches)?,
    };

    if cli.list_lints {
        print!("{}", lints::list(&lint_cfg));
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(key) = &cli.explain {
        let Some(l) = lints::find(key) else {
            bail!("unknown lint `{key}` (see --list-lints)")
        };
        print!("{}", lints::explain(l));
        return Ok(ExitCode::SUCCESS);
    }
    if cli.lint_docs {
        print!("{}", lints::markdown());
        return Ok(ExitCode::SUCCESS);
    }

    let shellcheck = Shellcheck {
        backend: backend(&cli)?,
        severity: cli.severity.into(),
        exclude: cli.exclude.clone(),
        enable: cli.enable.clone(),
    };
    if cli.print_backend {
        println!("{}", shellcheck.backend.describe());
        println!("ShellCheck {}", just_shellcheck::ensure_shellcheck(&shellcheck)?);
        return Ok(ExitCode::SUCCESS);
    }
    if !cli.no_shellcheck && !cli.dump_scripts {
        just_shellcheck::ensure_shellcheck(&shellcheck)?;
    }
    let cfg = Config {
        shellcheck,
        run_shellcheck: !cli.no_shellcheck,
        lints: lint_cfg,
        follow_imports: !cli.no_imports,
        follow_scripts: !cli.no_scripts,
        use_rc: !cli.norc,
        shell: cli.shell.clone(),
        severity: cli.severity.into(),
        exclude: cli.exclude.clone(),
    };
    let inputs = inputs(&cli)?;

    if cli.dump_scripts {
        let cfg = Config {
            run_shellcheck: false,
            ..cfg
        };
        let report = just_shellcheck::check(&inputs, &cfg)?;
        for (path, unit) in &report.units {
            let what = unit
                .recipe
                .as_deref()
                .map_or("backtick".to_string(), |r| format!("recipe `{r}`"));
            println!("### {} {what} ({:?}, {})", path.display(), unit.kind, unit.shell);
            print!("{}", unit.render());
        }
        for (path, s) in &report.skipped {
            println!("### {} skipped {}: {}", path.display(), s.what, s.reason);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let mut report = just_shellcheck::check(&inputs, &cfg)?;
    if cli.fix {
        let stdin_paths: Vec<&PathBuf> = inputs.iter().filter(|i| i.source.is_some()).map(|i| &i.path).collect();
        let mut total = 0;
        // Fixes can unlock or shift others; a few rounds settle it.
        for _ in 0..4 {
            let mut changed = 0;
            for (path, src) in &report.sources {
                if stdin_paths.contains(&path) {
                    continue;
                }
                // Suggestions add things nobody asked for; the editor offers them one at a time.
                let diags: Vec<_> = report
                    .diagnostics
                    .iter()
                    .filter(|d| &d.file == path && !d.is_suggestion())
                    .collect();
                let (new, n) = just_shellcheck::fix::apply(src, &diags, cli.unsafe_fixes);
                if n > 0 && new != *src {
                    std::fs::write(path, &new)?;
                    changed += n;
                }
            }
            if changed == 0 {
                break;
            }
            total += changed;
            report = just_shellcheck::check(&inputs, &cfg)?;
        }
        if total > 0 {
            eprintln!("applied {total} fix{}", if total == 1 { "" } else { "es" });
        }
    }

    let color = match cli.color {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
    };
    let text = output::render(cli.format, &report.diagnostics, &report.sources, color);
    std::io::stdout().write_all(text.as_bytes())?;
    // Suggestions (JS024) are advice: they do not fail the run.
    let failing = report.diagnostics.iter().any(|d| !d.is_suggestion());
    Ok(if !failing { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("just-shellcheck: error: {e:#}");
            ExitCode::from(2)
        }
    }
}
