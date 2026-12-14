//! The environment a recipe runs in: required tools, environment variables
//! and `.env` files, which just can provide itself.

use crate::diagnostic::Applicability;
use crate::engine::{Cx, Finding, Group, Lint};
use crate::rules::util::*;
use crate::script::UnitKind;
use crate::shell::*;

pub const MANUAL_REQUIRE: Lint = Lint {
    code: "JS017",
    name: "manual-require",
    group: Group::Complexity,
    summary: "`command -v tool || exit` instead of `require('tool')`",
    explanation: r#"
**What it does:** flags shell checks that a program is installed, followed
by `exit`: `command -v jq >/dev/null || exit 1`, `which jq || { ...; exit 1; }`,
`if ! hash jq 2>/dev/null; then ... exit 1; fi`, and the same with `type`.

**Why is this bad?** `require('jq')` finds the program on `PATH` and stops
with "could not find executable `jq`" when it is missing, without a shell.
Written where the program is run, `{{quote(require('jq'))}} .name data.json`,
the check and the use cannot drift apart. `quote()` keeps a path with spaces
(`C:\Program Files\...` on Windows) in one word.

**Example:**

```just
names:
    command -v jq >/dev/null || { echo "install jq"; exit 1; }
    jq -r .name package.json
```

Use instead:

```just
names:
    {{quote(require('jq'))}} -r .name package.json
```

There is no automatic fix. As a top-level variable (`jq := require('jq')`)
the check runs before every recipe, not only the ones that use it, unless
`set lazy` is on. Your own message and exit status are replaced by just's.
"#,
    check: manual_require,
};

pub const MANUAL_ENV_ATTRIBUTE: Lint = Lint {
    code: "JS018",
    name: "manual-env-attribute",
    group: Group::Complexity,
    summary: "every line of a recipe sets the same environment variable",
    explanation: r#"
**What it does:** flags a linewise recipe (two or more lines) whose every
line starts with the same assignments, `RUST_LOG=debug cargo ...`, or with
`export NAME=value &&`.

**Why is this bad?** `[env('RUST_LOG', 'debug')]` sets the variable for the
whole recipe in one place.

**Example:**

```just
test:
    RUST_LOG=debug cargo test
    RUST_LOG=debug cargo test --doc
```

Use instead:

```just
[env('RUST_LOG', 'debug')]
test:
    cargo test
    cargo test --doc
```

Only literal values are converted, and a line is left alone when the
difference would show: an assignment prefix applies to one command, while
`[env]` applies to the whole shell, so lines that expand the variable
themselves (`FOO=1 echo $FOO`), run several commands (`&&`, `|`, `;`) or
use command substitutions are not flagged.

**Fix:** machine-applicable, except for variables the shell itself reads
(`PATH`, `IFS`, `HOME`, `CDPATH`, `LANG`, `LC_*`, ...), where it is
maybe-incorrect: with `[env]` the shell also sees them, which changes
command lookup, word splitting, `~` or glob order.
"#,
    check: manual_env_attribute,
};

pub const MANUAL_DOTENV: Lint = Lint {
    code: "JS021",
    name: "manual-dotenv",
    group: Group::Complexity,
    summary: "`source .env` in a recipe instead of `set dotenv-load`",
    explanation: r#"
**What it does:** flags `source .env`, `. ./.env`, `set -a; . .env` and
`export $(cat .env | xargs)` style loading of dotenv files in recipes.

**Why is this bad?** `set dotenv-load` (or `set dotenv-path := 'file'`)
loads the file once for every recipe and backtick, without a shell, and
makes the values available to `env()`.

**Example:**

```just
run:
    set -a && . ./.env && ./server
```

Use instead:

```just
set dotenv-load

run:
    ./server
```

There is no automatic fix: just's dotenv parser is not a shell (no
`$(...)`, and `$VAR` is only expanded in double quotes), variables already
in the environment win unless `set dotenv-override` is on, and the setting
applies to every recipe.
"#,
    check: manual_dotenv,
};

/// Whether `toks[i]` starts a command: first, after an operator, or after
/// `!`, `if`, `then`, `elif`, `else`, `do`, `while`, `until`, or first on a
/// line of a script.
fn command_position(toks: &[Tok], i: usize) -> bool {
    let line = |t: &Tok| match t {
        Tok::Word { line, .. } => Some(*line),
        Tok::Op(_) => None,
    };
    i == 0
        || line(&toks[i]).is_some_and(|l| line(&toks[i - 1]).is_some_and(|p| p != l))
        || matches!(&toks[i - 1], Tok::Op(o) if o != ">" && o != "<")
        || matches!(
            toks[i - 1].word(),
            Some("!" | "if" | "then" | "elif" | "else" | "do" | "while" | "until" | "{")
        )
}

fn manual_require(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let lines = if unit.kind == UnitKind::Linewise {
            command_lines(unit)
        } else {
            source_lines(unit)
        };
        let toks = tokens(&lines);
        for i in 0..toks.len() {
            let Tok::Word { text, line, col } = &toks[i] else {
                continue;
            };
            if !command_position(&toks, i) {
                continue;
            }
            // The program name, and the index after it.
            let (tool, next) = match (
                text.as_str(),
                toks.get(i + 1).and_then(Tok::word),
                toks.get(i + 2).and_then(Tok::word),
            ) {
                ("command", Some("-v" | "-V"), Some(t)) => (t, i + 3),
                ("type", Some("-p" | "-P"), Some(t)) => (t, i + 3),
                ("which" | "hash" | "type", Some(t), _) => (t, i + 2),
                _ => continue,
            };
            let Some(tool) = literal_word(tool).filter(|t| !t.is_empty() && !t.starts_with('-')) else {
                continue;
            };
            // Not a `{{...}}` placeholder.
            let Some(Tok::Word {
                line: tl,
                col: tc,
                text: tt,
            }) = toks.get(next - 1)
            else {
                continue;
            };
            if src_text(cx, unit, *tl, *tc, tc + tt.chars().count()).is_none_or(|t| t.contains("{{")) {
                continue;
            }
            // Skip redirections (`>/dev/null 2>&1`).
            let mut k = next;
            while k < toks.len() {
                match &toks[k] {
                    // `>&2`, `2>&1`
                    Tok::Op(o) if o == ">" && toks.get(k + 1).is_some_and(|t| t.is_op("&")) => k += 3,
                    Tok::Op(o) if o == ">" || o == "<" => k += 2,
                    // `&>/dev/null`
                    Tok::Op(o) if o == "&" && toks.get(k + 1).is_some_and(|t| t.is_op(">")) => k += 1,
                    Tok::Word { text, .. }
                        if text.chars().all(|c| c.is_ascii_digit())
                            && toks.get(k + 1).is_some_and(|t| t.is_op(">")) =>
                    {
                        k += 1
                    }
                    _ => break,
                }
            }
            let negated = i > 0 && toks[i - 1].word() == Some("!");
            let after = &toks[k.min(toks.len())..];
            let or_exit = after.first().is_some_and(|t| t.is_op("||"));
            let exits = after
                .iter()
                .take(16)
                .take_while(|t| t.word() != Some("fi"))
                .any(|t| t.word() == Some("exit"));
            if !(exits && (or_exit || negated)) {
                continue;
            }
            let Some(mut f) = finding(
                ui,
                unit,
                *line,
                *col,
                text.chars().count(),
                "JS017",
                format!("this checks that `{tool}` is installed, then exits"),
            ) else {
                continue;
            };
            f.help = Some(format!(
                "run it as `{{{{quote(require({}))}}}}`, which stops with an error when `{tool}` is not on PATH",
                just_string(&tool)
            ));
            out.push(f);
        }
    }
}

/// Variables the shell itself reads, so `[env]` (which the shell also sees)
/// can change more than the command does.
fn shell_reads(name: &str) -> bool {
    matches!(
        name,
        "PATH"
            | "IFS"
            | "HOME"
            | "CDPATH"
            | "ENV"
            | "BASH_ENV"
            | "SHELLOPTS"
            | "BASHOPTS"
            | "POSIXLY_CORRECT"
            | "PS4"
            | "LANG"
            | "LANGUAGE"
            | "TMPDIR"
            | "GLOBIGNORE"
            | "TZ"
    ) || name.starts_with("LC_")
}

/// One line's assignments and where the rest of the line starts.
struct EnvLine {
    unit: usize,
    gen_line: usize,
    start: usize,
    rest: usize,
    vars: Vec<(String, String)>,
}

fn env_line(cx: &Cx, ui: usize) -> Option<EnvLine> {
    let unit = &cx.units[ui];
    let lines = command_lines(unit);
    let toks = tokens(&lines);
    let Tok::Word { line: l0, col: c0, .. } = toks.first()? else {
        return None;
    };
    let literal_value = |text: &str, line: usize, col: usize| -> Option<(String, String)> {
        let (name, value) = text.split_once('=')?;
        if src_text(cx, unit, line, col, col + text.chars().count())?.contains("{{") {
            return None;
        }
        Some((name.to_string(), literal_word(value)?))
    };
    // `export A=1 B=2 && rest`
    if toks[0].word() == Some("export") {
        let mut vars = Vec::new();
        let mut k = 1;
        while let Some(Tok::Word { text, line, col }) = toks.get(k) {
            vars.push(literal_value(text, *line, *col)?);
            k += 1;
        }
        if vars.is_empty() || !toks.get(k)?.is_op("&&") {
            return None;
        }
        let Tok::Word { line, col, .. } = toks.get(k + 1)? else {
            return None;
        };
        if *line != *l0 {
            return None;
        }
        return Some(EnvLine {
            unit: ui,
            gen_line: *l0,
            start: *c0,
            rest: *col,
            vars,
        });
    }
    // `A=1 B=2 command args`
    let mut vars = Vec::new();
    let mut k = 0;
    while let Some(Tok::Word { text, line, col }) = toks.get(k) {
        if !is_assignment(text) {
            break;
        }
        vars.push(literal_value(text, *line, *col)?);
        k += 1;
    }
    let Tok::Word { line, col, .. } = toks.get(k)? else {
        return None;
    };
    if vars.is_empty() || *line != *l0 {
        return None;
    }
    // The prefix covers one simple command: no other commands on the line,
    // no expansions of the variables, no substitutions.
    let runs_more = toks[k..].iter().enumerate().any(|(j, t)| match t {
        Tok::Op(o) if o == "&" => {
            !(toks[k + j - 1].is_op(">")
                || toks[k + j - 1].is_op("<")
                || toks.get(k + j + 1).is_some_and(|t| t.is_op(">")))
        }
        Tok::Op(o) => !matches!(o.as_str(), ">" | "<"),
        _ => false,
    });
    let rest_text: String = lines
        .iter()
        .map(|(_, l)| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let expands = expansions(&rest_text).iter().any(|e| match e {
        Expansion::Param { name, .. } => vars.iter().any(|(n, _)| n == name),
        Expansion::Command { .. } => true,
    });
    if runs_more || expands || rest_text.contains("$((") {
        return None;
    }
    Some(EnvLine {
        unit: ui,
        gen_line: *l0,
        start: *c0,
        rest: *col,
        vars,
    })
}

fn manual_env_attribute(cx: &Cx, out: &mut Vec<Finding>) {
    for (r, units) in linewise_by_recipe(cx) {
        if units.len() < 2 {
            continue;
        }
        let Some(lines) = units.iter().map(|&u| env_line(cx, u)).collect::<Option<Vec<_>>>() else {
            continue;
        };
        let vars = &lines[0].vars;
        if lines.iter().any(|l| &l.vars != vars) {
            continue;
        }
        let first = &lines[0];
        let unit = &cx.units[first.unit];
        let names: Vec<&str> = vars.iter().map(|(n, _)| n.as_str()).collect();
        let Some(mut f) = finding(
            first.unit,
            unit,
            first.gen_line,
            first.start,
            first.rest - first.start,
            "JS018",
            format!(
                "every line of `{}` sets {}",
                r.name,
                names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
            ),
        ) else {
            continue;
        };
        let attrs: Vec<String> = vars
            .iter()
            .map(|(n, v)| format!("[env({}, {})]", just_string(n), just_string(v)))
            .collect();
        f.help = Some(format!("use `{}` on the recipe", attrs.join(" ")));
        let mut fix = vec![insert(
            r.line,
            0,
            attrs.iter().map(|a| format!("{a}\n")).collect::<String>(),
        )];
        for l in &lines {
            match replace_gen(&cx.units[l.unit], l.gen_line, l.start, l.rest, "") {
                Some(e) => fix.push(e),
                None => {
                    fix.clear();
                    break;
                }
            }
        }
        if !fix.is_empty() {
            f.fix = fix;
            f.applicability = if names.iter().any(|n| shell_reads(n)) {
                Applicability::MaybeIncorrect
            } else {
                Applicability::MachineApplicable
            };
        }
        out.push(f);
    }
}

fn is_dotenv_path(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or(p);
    name == ".env" || name.starts_with(".env.") || name.ends_with(".env")
}

fn manual_dotenv(cx: &Cx, out: &mut Vec<Finding>) {
    let mut push = |ui: usize, line: usize, col: usize, len: usize, path: Option<String>| {
        let unit = &cx.units[ui];
        let Some(mut f) = finding(
            ui,
            unit,
            line,
            col,
            len,
            "JS021",
            "this loads a dotenv file in the shell".into(),
        ) else {
            return;
        };
        f.help = Some(match path.as_deref() {
            Some(".env" | "./.env") | None => "use `set dotenv-load` at the top of the justfile".to_string(),
            Some(p) => format!("use `set dotenv-path := {}` at the top of the justfile", just_string(p)),
        });
        out.push(f);
    };
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let lines = if unit.kind == UnitKind::Linewise {
            command_lines(unit)
        } else {
            source_lines(unit)
        };
        let toks = tokens(&lines);
        for i in 0..toks.len() {
            let Tok::Word { text, line, col } = &toks[i] else {
                continue;
            };
            if !command_position(&toks, i) {
                continue;
            }
            if text == "source" || text == "." {
                if let Some(p) = toks
                    .get(i + 1)
                    .and_then(Tok::word)
                    .and_then(literal_word)
                    .filter(|p| is_dotenv_path(p))
                {
                    push(ui, *line, *col, text.chars().count(), Some(p));
                }
            }
        }
        // `export $(cat .env | xargs)`, `env $(grep -v '^#' .env | xargs) cmd`
        for (gi, gl) in &lines {
            for e in expansions(&gl.text) {
                let Expansion::Command { start, end, inner, .. } = e else {
                    continue;
                };
                let words: Vec<&str> = inner
                    .split(|c: char| c.is_whitespace() || c == '|' || c == '<')
                    .collect();
                let Some(path) = words.iter().find(|w| is_dotenv_path(w.trim_matches(['\'', '"']))) else {
                    continue;
                };
                let before: String = gl.text.chars().take(start).collect();
                let cmd = before.trim_end().rsplit(char::is_whitespace).next().unwrap_or("");
                if matches!(cmd, "export" | "env") {
                    push(
                        ui,
                        *gi,
                        start,
                        end - start,
                        Some(path.trim_matches(['\'', '"']).to_string()),
                    );
                }
            }
        }
    }
}
