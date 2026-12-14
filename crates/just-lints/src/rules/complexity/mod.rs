//! Complexity: shell code that re-implements something just already does.
//! Each lint names the just feature to use instead.

mod arguments;
mod environment;
mod terminal;

pub use arguments::{MANUAL_ARGUMENT_PATTERN, MANUAL_FLAG};
pub use environment::{MANUAL_DOTENV, MANUAL_ENV_ATTRIBUTE, MANUAL_REQUIRE};
pub use terminal::MANUAL_ANSI_COLOR;

use super::util::*;
use crate::diagnostic::{Applicability, Replacement};
use crate::engine::{Cx, Finding, Group, Lint};
use crate::justfile::{Param, Recipe};
use crate::script::{Unit, UnitKind};
use crate::shell::*;

pub const MANUAL_PARAMETER_DEFAULT: Lint = Lint {
    code: "JS007",
    name: "manual-parameter-default",
    group: Group::Complexity,
    summary: "`${1:-value}` in the shell instead of a parameter default",
    explanation: r#"
**What it does:** flags `${N:-word}` and `${N-word}` for a recipe parameter
(`$1` with positional arguments, or `$name` for an exported parameter) that
has no default, or an empty one.

**Why is this bad?** just has parameter defaults. They show up in
`just --list` and `just --usage`, and the shell code gets simpler.

**Example:**

```just
[positional-arguments]
build target:
    cargo build --profile "${1:-dev}"
```

Use instead:

```just
[positional-arguments]
build target='dev':
    cargo build --profile "${1}"
```

**Fix:** maybe-incorrect. On a parameter without a default, just stopped
with a usage error when the argument was omitted; with the default it runs.
For `${1:-word}`, an argument that is given but empty (`just build ''`) made
the shell use `word`, and the parameter default does not apply to it.
"#,
    check: manual_parameter_default,
};

pub const MANUAL_REQUIRED_CHECK: Lint = Lint {
    code: "JS008",
    name: "manual-required-check",
    group: Group::Complexity,
    summary: "Shell check that an argument was given, which just can enforce",
    explanation: r#"
**What it does:** flags `[ -z "$1" ]`, `[ -z "{{name}}" ]` and `[ $# -eq 0 ]`
style checks on recipe parameters.

**Why is this bad?** a parameter without a default is required: just stops
with `recipe `build` got 0 positional arguments but takes 1` and the usage
line before running anything. `+args` requires at least one argument.

**Example:**

```just
deploy env="":
    if [ -z "{{env}}" ]; then echo "usage: just deploy ENV"; exit 1; fi
    ./deploy.sh {{env}}
```

Use instead:

```just
deploy env:
    ./deploy.sh {{env}}
```

**Fix:** when the check is on a parameter with an empty default, removes the
default; on `*args`, changes it to `+args`. Maybe-incorrect: an explicitly
empty argument (`just deploy ''`) is still accepted by just. The shell check
itself is left for you to delete.
"#,
    check: manual_required_check,
};

pub const MANUAL_RECIPE_CALL: Lint = Lint {
    code: "JS009",
    name: "manual-recipe-call",
    group: Group::Complexity,
    summary: "`just other` at the start or end of a recipe instead of a dependency",
    explanation: r#"
**What it does:** flags lines like `just build` (or
`{{just_executable()}} build`) at the start or end of a linewise recipe that
call another recipe of the same justfile.

**Why is this bad?** dependencies do this without starting another `just`:
`release: build` runs `build` first, and `release: && notify` runs `notify`
after. They show up in `just --list`, and just runs each one once.

**Example:**

```just
release:
    just build
    ./upload.sh
    just notify "released"
```

Use instead:

```just
release: build && (notify "released")
    ./upload.sh
```

**Fix:** maybe-incorrect. A dependency runs at most once per `just`
invocation, while `just build` runs every time and also re-reads the
justfile and environment.
"#,
    check: manual_recipe_call,
};

pub const MANUAL_WORKING_DIRECTORY: Lint = Lint {
    code: "JS010",
    name: "manual-working-directory",
    group: Group::Complexity,
    summary: "Every line starts with the same `cd dir &&`",
    explanation: r#"
**What it does:** flags linewise recipes whose every line starts with the same
`cd dir && ...`.

**Why is this bad?** the `[working-directory]` attribute runs the whole recipe
in `dir`.

**Example:**

```just
web:
    cd frontend && npm ci
    cd frontend && npm run build
```

Use instead:

```just
[working-directory('frontend')]
web:
    npm ci
    npm run build
```

Lines with `||`, `;` or `&` after the `cd` are left alone: in
`cd dir && a || b`, `b` runs when `cd` fails.

**Fix:** machine-applicable when the directory starts with `./`, `../` or
`/`. For a bare name (`cd frontend`) it is maybe-incorrect: `cd` looks the
name up in `$CDPATH` when that is set, and `[working-directory]` does not.
"#,
    check: manual_working_directory,
};

pub const MANUAL_OS_DETECTION: Lint = Lint {
    code: "JS011",
    name: "manual-os-detection",
    group: Group::Complexity,
    summary: "`uname` or `$OSTYPE` to detect the platform",
    explanation: r#"
**What it does:** flags `uname`, `uname -s`, `uname -m` and `$OSTYPE`.

**Why is this bad?** just knows the platform: `os()` (`linux`, `macos`,
`windows`, ...), `os_family()` (`unix`, `windows`) and `arch()` (`x86_64`,
`aarch64`, ...) work in any expression, and attributes like `[linux]` and
`[macos]` choose between recipes with the same name.

**Example:**

```just
install:
    if [ "$(uname)" = Darwin ]; then brew install jq; else apt-get install jq; fi
```

Use instead:

```just
[macos]
install:
    brew install jq

[linux]
install:
    apt-get install jq
```

There is no automatic fix: the values differ (`Darwin` and `macos`).
"#,
    check: manual_os_detection,
};

pub const MANUAL_PATH_FUNCTION: Lint = Lint {
    code: "JS012",
    name: "manual-path-function",
    group: Group::Complexity,
    summary: "`$(basename ...)`, `$(dirname ...)`, `$(realpath ...)` or `$(pwd)` on a known value",
    explanation: r#"
**What it does:** flags command substitutions that compute a path just can
compute: `$(basename X)` (`file_name`), `$(dirname X)`
(`parent_directory`), `$(realpath X)` and `$(readlink -f X)`
(`canonicalize`) when `X` is a literal or a `{{...}}` value, and `$(pwd)` or
`$PWD` (`justfile_directory()`, or `invocation_directory()` with `[no-cd]`).

**Why is this bad?** it starts a process for a value just already has.

**Example:**

```just
pkg file:
    tar czf "$(basename {{file}}).tgz" -C "$(pwd)" {{file}}
```

Use instead:

```just
pkg file:
    tar czf "{{file_name(file)}}.tgz" -C "{{justfile_directory()}}" {{file}}
```

`$(realpath X)` is only flagged when the recipe runs in the justfile's
directory: `canonicalize()` resolves a relative path against that directory
even with `[working-directory]` or `[no-cd]`.

**Fix:** maybe-incorrect:

- the result is pasted into the script as text, so a value containing quotes
  or `$` is read by the shell;
- just stops with an error where the commands print something: `file_name`
  of `/`, `.`, `..` or an empty value, `parent_directory` of `/` or an empty
  value, and `canonicalize` of a path that does not exist;
- an unquoted operand with spaces was several arguments to the command;
- `$(pwd)` resolves symbolic links differently;
- on Windows, just's functions write paths the Windows way (`C:\dir`) where
  Git Bash writes `/c/dir`, and `canonicalize` gives a `\\?\C:\dir` path,
  whose leading `\\` the shell turns into `\` inside double quotes.
"#,
    check: manual_path_function,
};

pub const MANUAL_BUILTIN_VALUE: Lint = Lint {
    code: "JS013",
    name: "manual-builtin-value",
    group: Group::Complexity,
    summary: "`$(nproc)`, `$(uuidgen)` or `$(date +FMT)` instead of a just function",
    explanation: r#"
**What it does:** flags `$(nproc)` (and `getconf _NPROCESSORS_ONLN`,
`sysctl -n hw.ncpu`), `$(uuidgen)` and `$(date +FORMAT)`.

**Why is this bad?** just has `num_cpus()`, `uuid()`, `datetime(FORMAT)` and
`datetime_utc(FORMAT)`, which work on every platform.

**Example:**

```just
build:
    make -j"$(nproc)"
```

Use instead:

```just
build:
    make -j"{{num_cpus()}}"
```

`date` formats are only flagged when every `%` code means the same to
`date` and to just's `datetime()`.

**Fix:** maybe-incorrect. In a shebang or `[script]` recipe, just computes
the value once, before the script starts; `nproc` follows
`OMP_NUM_THREADS`; `uuidgen` prints upper case on macOS; and where the
command is missing, the shell carried on with an empty value.
"#,
    check: manual_builtin_value,
};

pub const MANUAL_CONFIRM: Lint = Lint {
    code: "JS014",
    name: "manual-confirm",
    group: Group::Complexity,
    summary: "`read -p \"Are you sure?\"` instead of `[confirm]`",
    explanation: r#"
**What it does:** flags `read -p` prompts that ask for a yes/no confirmation.

**Why is this bad?** the `[confirm]` attribute (or `[confirm("prompt")]`)
asks before the recipe runs, and `just --yes` answers it in scripts.

**Example:**

```just
drop-db:
    #!/usr/bin/env bash
    read -p "Drop the database? [y/N] " answer
    [ "$answer" = y ] || exit 1
    dropdb app
```

Use instead:

```just
[confirm("Drop the database?")]
drop-db:
    dropdb app
```

There is no automatic fix.
"#,
    check: manual_confirm,
};

/// Parameter `n` (1-based) of `r` for a positional reference, if it is a
/// plain parameter.
fn positional_param<'a>(r: &'a Recipe, name: &str) -> Option<(usize, &'a Param)> {
    let n: usize = name.parse().ok()?;
    let idx = n.checked_sub(1)?;
    // A variadic parameter before it makes the numbering depend on the call.
    if r.params.iter().take(idx).any(|p| p.variadic.is_some()) {
        return None;
    }
    let p = r.params.get(idx)?;
    p.variadic.is_none().then_some((idx, p))
}

/// The parameter a shell reference (`1`, `name`) refers to in `unit`.
fn param_for<'a>(cx: &Cx, unit: &Unit, r: &'a Recipe, name: &str) -> Option<(usize, &'a Param)> {
    if name.chars().all(|c| c.is_ascii_digit()) {
        return if unit.positional {
            positional_param(r, name)
        } else {
            None
        };
    }
    r.params
        .iter()
        .enumerate()
        .find(|(_, p)| p.name == name && (p.exported || cx.settings.export))
}

fn is_empty_default(p: &Param) -> bool {
    matches!(p.default.as_deref(), Some("\"\"" | "''"))
}

fn manual_parameter_default(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(r) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        for (gi, gl) in source_lines(unit) {
            for e in expansions(&gl.text) {
                let Expansion::Param {
                    start,
                    end,
                    name,
                    op,
                    word,
                    braced: true,
                    ..
                } = e
                else {
                    continue;
                };
                if op != ":-" && op != "-" {
                    continue;
                }
                let Some((idx, p)) = param_for(cx, unit, r, &name) else {
                    continue;
                };
                let empty_default = is_empty_default(p);
                // With a non-empty default the fallback only matters for an
                // empty argument; with `-` and an empty default it never applies.
                if (p.default.is_some() && !empty_default) || (empty_default && op == "-") {
                    continue;
                }
                let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS007",
                    format!("`{text}` re-implements a parameter default"),
                ) else {
                    continue;
                };
                // The default as a just expression: a literal, or a single `{{expr}}`.
                let word_start = start + 2 + name.chars().count() + op.chars().count();
                let default = interpolation(cx, unit, gi, word_start, end - 1)
                    .map(|expr| format!("({expr})"))
                    .or_else(|| {
                        let src_word = src_text(cx, unit, gi, word_start, end - 1)?;
                        if src_word.contains("{{") {
                            return None;
                        }
                        param_word_literal(&word).map(|v| just_string(&v))
                    });
                let later_ok = r.params[idx + 1..]
                    .iter()
                    .all(|q| q.default.is_some() || q.variadic.is_some());
                let header = r.colon.0 == r.line;
                f.help = Some(match &default {
                    Some(d) => format!("give `{}` a default in the recipe header: `{}={d}`", p.name, p.name),
                    None => format!("give `{}` a default in the recipe header", p.name),
                });
                if let (Some(d), Some(span), true, true) = (default, p.span, later_ok || empty_default, header) {
                    let reference = format!("${{{name}}}");
                    let header_edit = if empty_default {
                        replace(r.line, span.name_end, span.end, format!("={d}"))
                    } else {
                        insert(r.line, span.name_end, format!("={d}"))
                    };
                    if let Some(body_edit) = replace_gen(unit, gi, start, end, reference) {
                        f.fix = vec![header_edit, body_edit];
                        f.applicability = Applicability::MaybeIncorrect;
                    }
                }
                out.push(f);
            }
        }
    }
}

/// Words of a `[ ... ]`, `[[ ... ]]` or `test ...` condition, with positions.
fn conditions(toks: &[Tok]) -> Vec<Vec<(String, usize, usize)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Tok::Word { text, .. } = &toks[i] {
            if text == "[" || text == "[[" || text == "test" {
                let close = if text == "[[" { "]]" } else { "]" };
                let mut words = Vec::new();
                let mut k = i + 1;
                while let Some(Tok::Word { text, line, col }) = toks.get(k) {
                    if text == close {
                        break;
                    }
                    words.push((text.clone(), *line, *col));
                    k += 1;
                }
                out.push(words);
                i = k;
            }
        }
        i += 1;
    }
    out
}

fn unquote(w: &str) -> &str {
    w.strip_prefix('"').and_then(|w| w.strip_suffix('"')).unwrap_or(w)
}

fn manual_required_check(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(r) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        let lines = if unit.kind == UnitKind::Linewise {
            command_lines(unit)
        } else {
            source_lines(unit)
        };
        for cond in conditions(&tokens(&lines)) {
            let [(first, gl, col), rest @ ..] = cond.as_slice() else {
                continue;
            };
            // Which parameter, and is it "no arguments at all"?
            let (param, len): (Option<&Param>, usize) = if first == "-z" && rest.len() == 1 {
                let (operand, ol, oc) = &rest[0];
                let len = oc + operand.chars().count() - col;
                if ol != gl {
                    continue;
                }
                if let Some(expr) = interpolation(cx, unit, *ol, *oc, oc + operand.chars().count()) {
                    (r.params.iter().find(|p| p.name == expr), len)
                } else {
                    let v = unquote(operand);
                    let name = v
                        .strip_prefix("${")
                        .and_then(|v| v.strip_suffix('}'))
                        .or_else(|| v.strip_prefix('$'));
                    (name.and_then(|n| param_for(cx, unit, r, n)).map(|(_, p)| p), len)
                }
            } else if unquote(first) == "$#" && rest.len() == 2 && unit.positional {
                let (op, n) = (&rest[0].0, unquote(&rest[1].0));
                let none = matches!((op.as_str(), n), ("-eq" | "=" | "==" | "-le", "0") | ("-lt", "1"));
                if !none {
                    continue;
                }
                let len = rest[1].2 + rest[1].0.chars().count() - col;
                // "No arguments" is about the first required or variadic parameter.
                (r.params.first(), len)
            } else {
                continue;
            };
            let Some(p) = param else { continue };
            let Some(mut f) = finding(ui, unit, *gl, *col, len, "JS008", String::new()) else {
                continue;
            };
            match (p.variadic, &p.default) {
                (None, None) | (Some('+'), _) => {
                    f.message = format!("just already requires `{}`", p.name);
                    f.help = Some(format!(
                        "just stops with \"recipe `{}` got 0 positional arguments\" and the usage line when `{}` is missing; \
                         this check only adds a rejection of an empty argument (`just {} ''`)",
                        r.name, p.name, r.name
                    ));
                }
                (None, Some(_)) if is_empty_default(p) => {
                    f.message = format!("`{}` has an empty default, then a check that it was given", p.name);
                    f.help = Some(format!(
                        "remove the default to make `{}` required, then remove this check",
                        p.name
                    ));
                    if let (Some(span), true) = (p.span, r.colon.0 == r.line) {
                        f.fix = vec![replace(r.line, span.name_end, span.end, "")];
                        f.applicability = Applicability::MaybeIncorrect;
                    }
                }
                (Some('*'), _) => {
                    f.message = format!("`*{}` accepts no arguments, then a check that there are some", p.name);
                    f.help = Some(format!(
                        "use `+{}` so just requires at least one, then remove this check",
                        p.name
                    ));
                    if let (Some(span), true) = (p.span, r.colon.0 == r.line) {
                        let header = cx.chars(r.line);
                        if let Some(k) = (span.start..span.name_end).find(|&k| header.get(k) == Some(&'*')) {
                            f.fix = vec![replace(r.line, k, k + 1, "+")];
                            f.applicability = Applicability::MaybeIncorrect;
                        }
                    }
                }
                _ => continue,
            }
            out.push(f);
        }
    }
}

/// If the unit is exactly `just NAME ARGS...`, the dependency to write instead.
fn recipe_call(cx: &Cx, unit: &Unit, recipe: &Recipe) -> Option<String> {
    let lines = command_lines(unit);
    if lines.len() != 1 {
        return None;
    }
    let (gi, _) = lines[0];
    // `-just foo` ignores errors; a dependency cannot.
    let src_line = cx.lines.get(unit.command_line?)?.trim_start();
    if src_line.trim_start_matches('@').starts_with('-') {
        return None;
    }
    let toks = tokens(&lines);
    let mut words = Vec::new();
    for t in &toks {
        match t {
            Tok::Word { text, col, .. } => words.push((text.clone(), *col)),
            Tok::Op(_) => return None,
        }
    }
    let [(cmd, cmd_col), (name, _), args @ ..] = words.as_slice() else {
        return None;
    };
    let is_just = cmd == "just"
        || interpolation(cx, unit, gi, *cmd_col, cmd_col + cmd.chars().count()).as_deref() == Some("just_executable()");
    if !is_just || name == &recipe.name || !cx.justfile.recipes.iter().any(|r| &r.name == name) {
        return None;
    }
    let mut dep_args = Vec::new();
    for (a, col) in args {
        if a.starts_with('-') {
            return None;
        }
        let end = col + a.chars().count();
        if let Some(expr) = interpolation(cx, unit, gi, *col, end) {
            dep_args.push(expr);
        } else if src_text(cx, unit, gi, *col, end)?.contains("{{") {
            return None;
        } else {
            dep_args.push(just_string(&literal_word(a)?));
        }
    }
    Some(if dep_args.is_empty() {
        name.clone()
    } else {
        format!("({name} {})", dep_args.join(" "))
    })
}

fn manual_recipe_call(cx: &Cx, out: &mut Vec<Finding>) {
    for (r, units) in linewise_by_recipe(cx) {
        if changes_directory(cx, r) {
            continue;
        }
        let calls: Vec<Option<String>> = units.iter().map(|&u| recipe_call(cx, &cx.units[u], r)).collect();
        let lead = calls.iter().take_while(|c| c.is_some()).count();
        let trail = if lead == calls.len() {
            0
        } else {
            calls.iter().rev().take_while(|c| c.is_some()).count()
        };
        let header_line = r.header_end_line;
        let header = cx.chars(header_line);
        let header_text: String = header.iter().collect();
        let simple_header = !header_text.contains('#');
        for (range, after) in [(0..lead, false), (calls.len() - trail..calls.len(), true)] {
            if range.is_empty() {
                continue;
            }
            let deps: Vec<String> = range.clone().map(|k| calls[k].clone().unwrap()).collect();
            let first = &cx.units[units[range.start]];
            let Some(cmd_gi) = command_lines(first).first().map(|(g, _)| *g) else {
                continue;
            };
            let lines_text = if deps.len() == 1 {
                "this line calls"
            } else {
                "these lines call"
            };
            let Some(mut f) = finding(
                units[range.start],
                first,
                cmd_gi,
                0,
                first.lines[cmd_gi].text.chars().count(),
                "JS009",
                format!("{lines_text} another recipe with `just`; use a dependency"),
            ) else {
                continue;
            };
            let deps_text = deps.join(" ");
            f.help = Some(if after {
                format!("run it after the recipe: `{}: && {deps_text}`", r.name)
            } else {
                format!("run it first: `{}: {deps_text}`", r.name)
            });
            if simple_header {
                let mut fix: Vec<Replacement> = Vec::new();
                if after {
                    let end = header_text.trim_end().chars().count();
                    let sep = if header_text.contains("&&") { "" } else { " &&" };
                    fix.push(insert(header_line, end, format!("{sep} {deps_text}")));
                } else {
                    fix.push(insert(r.colon.0, r.colon.1 + 1, format!(" {deps_text}")));
                }
                for k in range {
                    fix.push(delete_line(cx.units[units[k]].command_line.unwrap()));
                }
                f.fix = fix;
                f.applicability = Applicability::MaybeIncorrect;
            }
            out.push(f);
        }
    }
}

fn manual_working_directory(cx: &Cx, out: &mut Vec<Finding>) {
    for (r, units) in linewise_by_recipe(cx) {
        if units.len() < 2 || changes_directory(cx, r) {
            continue;
        }
        // Every line must be `cd DIR && ...` with the same literal DIR.
        let mut dir: Option<String> = None;
        let mut cuts = Vec::new();
        let ok = units.iter().all(|&u| {
            let unit = &cx.units[u];
            let toks = tokens(&command_lines(unit));
            let (
                Some(Tok::Word { text: cd, line, col }),
                Some(Tok::Word {
                    text: d,
                    line: l2,
                    col: dcol,
                }),
                Some(and),
                Some(Tok::Word {
                    line: l3, col: next, ..
                }),
            ) = (toks.first(), toks.get(1), toks.get(2), toks.get(3))
            else {
                return false;
            };
            if cd != "cd" || !and.is_op("&&") || line != l2 || line != l3 {
                return false;
            }
            // `&` in `2>&1` and `&>` is a redirection, not a background job.
            let runs_on_failure = toks.iter().enumerate().skip(3).any(|(k, t)| match t {
                Tok::Op(o) if o == "&" => {
                    !(toks[k - 1].is_op(">") || toks[k - 1].is_op("<") || toks.get(k + 1).is_some_and(|t| t.is_op(">")))
                }
                Tok::Op(o) => matches!(o.as_str(), "||" | ";" | ";;"),
                _ => false,
            });
            if runs_on_failure {
                return false;
            }
            if src_text(cx, unit, *l2, *dcol, dcol + d.chars().count()).is_none_or(|t| t.contains("{{")) {
                return false;
            }
            let Some(v) = literal_word(d) else { return false };
            if v.is_empty() || v.starts_with('-') || dir.as_ref().is_some_and(|x| *x != v) {
                return false;
            }
            dir = Some(v);
            cuts.push((u, *line, *col, *next));
            true
        });
        let (true, Some(dir)) = (ok, dir) else { continue };
        let (u0, l0, c0, _) = cuts[0];
        let Some(mut f) = finding(
            u0,
            &cx.units[u0],
            l0,
            c0,
            2,
            "JS010",
            format!("every line of `{}` starts with `cd {dir} &&`", r.name),
        ) else {
            continue;
        };
        f.help = Some(format!(
            "use `[working-directory({})]` on the recipe",
            just_string(&dir)
        ));
        let mut fix = vec![insert(
            r.line,
            0,
            format!("[working-directory({})]\n", just_string(&dir)),
        )];
        for &(u, l, c, next) in &cuts {
            match replace_gen(&cx.units[u], l, c, next, "") {
                Some(e) => fix.push(e),
                None => {
                    fix.clear();
                    break;
                }
            }
        }
        f.fix = fix;
        f.applicability = if dir.starts_with(['/', '.']) {
            Applicability::MachineApplicable
        } else {
            Applicability::MaybeIncorrect
        };
        out.push(f);
    }
}

/// Every command substitution in the unit's shell code: (gen line, start, end, inner).
fn substitutions(unit: &Unit) -> Vec<(usize, usize, usize, String, bool)> {
    let mut out = Vec::new();
    for (gi, gl) in source_lines(unit) {
        for e in expansions(&gl.text) {
            if let Expansion::Command {
                start,
                end,
                inner,
                quoted,
                ..
            } = e
            {
                out.push((gi, start, end, inner, quoted));
            }
        }
    }
    out
}

fn manual_os_detection(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        let mut found: Vec<(usize, usize, usize, bool)> = Vec::new(); // line, start, len, is_arch
        for (gi, start, end, inner, _) in substitutions(unit) {
            match simple_words(inner.trim()).as_deref() {
                Some([u]) if u == "uname" => found.push((gi, start, end - start, false)),
                Some([u, f]) if u == "uname" && (f == "-s" || f == "-o") => found.push((gi, start, end - start, false)),
                Some([u, f]) if u == "uname" && (f == "-m" || f == "-p") => found.push((gi, start, end - start, true)),
                _ => {}
            }
        }
        for (gi, gl) in source_lines(unit) {
            for e in expansions(&gl.text) {
                if let Expansion::Param { start, end, name, .. } = e {
                    if name == "OSTYPE" {
                        found.push((gi, start, end - start, false));
                    }
                }
            }
        }
        for (gi, start, len, arch) in found {
            let text = src_text(cx, unit, gi, start, start + len).unwrap_or_default();
            let Some(mut f) = finding(
                ui,
                unit,
                gi,
                start,
                len,
                "JS011",
                format!("`{text}` detects the platform in the shell"),
            ) else {
                continue;
            };
            f.help = Some(if arch {
                "use just's `arch()` (\"x86_64\", \"aarch64\", ...)".into()
            } else {
                "use just's `os()` (\"linux\", \"macos\", \"windows\", ...) or `os_family()`, or OS attributes like `[linux]` and `[macos]` on separate recipes".into()
            });
            out.push(f);
        }
    }
}

/// The just expression for a shell operand: a `{{expr}}`, or a literal.
fn operand_expr(cx: &Cx, unit: &Unit, gi: usize, start: usize, end: usize, word: &str) -> Option<String> {
    if let Some(expr) = interpolation(cx, unit, gi, start, end) {
        return Some(expr);
    }
    let src = src_text(cx, unit, gi, start, end)?;
    if src.contains("{{") {
        return None;
    }
    let v = literal_word(word)?;
    (!v.is_empty()).then(|| just_string(&v))
}

fn manual_path_function(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if let Some(bt) = whole_backtick(cx, unit) {
            if let Some(call) = backtick_path_call(cx, &bt.3) {
                out.extend(backtick_finding(cx, ui, bt, "JS012", call));
            }
            continue;
        }
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(r) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        let cds = tokens(&source_lines(unit))
            .iter()
            .any(|t| matches!(t.word(), Some("cd" | "pushd" | "popd")));
        let here = if r.has_attribute("no-cd") {
            "invocation_directory()"
        } else {
            "justfile_directory()"
        };
        let pwd_ok = !cds && !r.has_attribute("working-directory") && cx.settings.working_directory.is_none();
        // `canonicalize()` resolves relative paths against the justfile's
        // directory, whatever directory the recipe runs in.
        let in_justfile_dir = pwd_ok && !r.has_attribute("no-cd");

        let mut found: Vec<(usize, usize, usize, String, String)> = Vec::new(); // line, start, end, function, expr
        for (gi, start, end, inner, _) in substitutions(unit) {
            let lead = inner.chars().take_while(|c| c.is_whitespace()).count();
            let trimmed = inner.trim();
            let words = simple_words(trimmed);
            // Position of the operand: after the command and its flags.
            let operand = |skip: &str| -> Option<(usize, usize, String)> {
                let rest_start = trimmed.find(skip)? + skip.len();
                let rest = &trimmed[rest_start..];
                let ws = rest.chars().take_while(|c| c.is_whitespace()).count();
                let word: String = rest.chars().skip(ws).collect();
                let word = word.trim_end().to_string();
                let s = start + 2 + lead + trimmed[..rest_start].chars().count() + ws;
                Some((s, s + word.chars().count(), word))
            };
            let (func, op) = match words.as_deref() {
                Some([c]) if c == "pwd" && pwd_ok => {
                    found.push((gi, start, end, here.to_string(), String::new()));
                    continue;
                }
                Some([c, _]) if c == "basename" => ("file_name", operand("basename")),
                Some([c, _]) if c == "dirname" => ("parent_directory", operand("dirname")),
                Some([c, _]) if c == "realpath" => ("canonicalize", operand("realpath")),
                Some([c, f, _]) if c == "readlink" && f == "-f" => ("canonicalize", operand("-f")),
                None if trimmed.starts_with("basename ") => ("file_name", operand("basename")),
                None if trimmed.starts_with("dirname ") => ("parent_directory", operand("dirname")),
                None if trimmed.starts_with("realpath ") => ("canonicalize", operand("realpath")),
                _ => continue,
            };
            let Some((s, e, word)) = op else { continue };
            if func == "canonicalize" && !in_justfile_dir {
                continue;
            }
            // Backticks have no `$(` prefix: skip them for operand positions.
            if !src_text(cx, unit, gi, start, start + 2).is_some_and(|t| t == "$(") {
                continue;
            }
            let Some(expr) = operand_expr(cx, unit, gi, s, e, &word) else {
                continue;
            };
            found.push((gi, start, end, func.to_string(), expr));
        }
        if pwd_ok {
            for (gi, gl) in source_lines(unit) {
                for e in expansions(&gl.text) {
                    if let Expansion::Param {
                        start, end, name, op, ..
                    } = e
                    {
                        if name == "PWD" && op.is_empty() {
                            found.push((gi, start, end, here.to_string(), String::new()));
                        }
                    }
                }
            }
        }
        for (gi, start, end, func, expr) in found {
            let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
            let call = if func.ends_with("()") {
                func.clone()
            } else {
                format!("{func}({expr})")
            };
            let Some(mut f) = finding(
                ui,
                unit,
                gi,
                start,
                end - start,
                "JS012",
                format!("`{text}` computes a path just can compute"),
            ) else {
                continue;
            };
            f.help = Some(format!("use `{{{{{call}}}}}`"));
            if let Some(e) = replace_gen(unit, gi, start, end, format!("{{{{{call}}}}}")) {
                f.fix = vec![e];
                f.applicability = Applicability::MaybeIncorrect;
            }
            out.push(f);
        }
    }
}

/// `date` format characters that mean the same to chrono (used by just's
/// `datetime`) and to `date`.
fn same_strftime(fmt: &str) -> bool {
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some(
                    'Y' | 'm' | 'd' | 'H' | 'M' | 'S' | 'y' | 'j' | 'F' | 'T' | 's' | 'b' | 'B' | 'a' | 'A' | 'e' | 'u'
                    | 'z' | '%',
                ) => {}
                _ => return false,
            }
        } else if !(c.is_ascii_alphanumeric() || " -_:./T".contains(c)) {
            return false;
        }
    }
    true
}

fn manual_builtin_value(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if let Some(bt) = whole_backtick(cx, unit) {
            if let Some(call) = backtick_value_call(&bt.3) {
                out.extend(backtick_finding(cx, ui, bt, "JS013", call));
            }
            continue;
        }
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        for (gi, start, end, inner, _) in substitutions(unit) {
            if !src_text(cx, unit, gi, start, start + 2).is_some_and(|t| t == "$(") {
                continue;
            }
            let Some(words) = simple_words(inner.trim()) else {
                // Pipelines: hashes and case conversion, read from the source
                // so that `{{...}}` operands are kept.
                let src = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let body = src.strip_prefix("$(").and_then(|b| b.strip_suffix(')')).unwrap_or("");
                let stages: Option<Vec<Vec<SrcWord>>> = pipeline_stages(body).iter().map(|s| src_words(s)).collect();
                let Some(call) = stages.as_deref().and_then(pipeline_call) else {
                    continue;
                };
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS013",
                    format!("`{src}` computes a value just has a function for"),
                ) else {
                    continue;
                };
                f.help = Some(format!("use `{{{{{call}}}}}`"));
                if let Some(e) = replace_gen(unit, gi, start, end, format!("{{{{{call}}}}}")) {
                    f.fix = vec![e];
                    f.applicability = Applicability::MaybeIncorrect;
                }
                out.push(f);
                continue;
            };
            let w: Vec<&str> = words.iter().map(String::as_str).collect();
            let call = match w.as_slice() {
                ["nproc"] | ["getconf", "_NPROCESSORS_ONLN"] | ["sysctl", "-n", "hw.ncpu"] => "num_cpus()".to_string(),
                ["uuidgen"] => "uuid()".to_string(),
                ["date", fmt] if fmt.starts_with('+') && same_strftime(&fmt[1..]) => {
                    format!("datetime({})", just_string(&fmt[1..]))
                }
                ["date", "-u", fmt] if fmt.starts_with('+') && same_strftime(&fmt[1..]) => {
                    format!("datetime_utc({})", just_string(&fmt[1..]))
                }
                _ => continue,
            };
            let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
            let Some(mut f) = finding(
                ui,
                unit,
                gi,
                start,
                end - start,
                "JS013",
                format!("`{text}` computes a value just has a function for"),
            ) else {
                continue;
            };
            f.help = Some(format!("use `{{{{{call}}}}}`"));
            if let Some(e) = replace_gen(unit, gi, start, end, format!("{{{{{call}}}}}")) {
                f.fix = vec![e];
                f.applicability = Applicability::MaybeIncorrect;
            }
            out.push(f);
        }
    }
}

fn manual_confirm(cx: &Cx, out: &mut Vec<Finding>) {
    const WORDS: [&str; 9] = [
        "y/n", "[y", "(y", "yes/no", "sure", "continue", "proceed", "confirm", "really",
    ];
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let toks = tokens(&source_lines(unit));
        for (i, t) in toks.iter().enumerate() {
            let Tok::Word { text, line, col } = t else { continue };
            let command_position = i == 0 || matches!(toks[i - 1], Tok::Op(_));
            if text != "read" || !command_position {
                continue;
            }
            // The prompt follows `-p` (possibly combined, as in `-rp`).
            let mut prompt = None;
            for (k, w) in toks[i + 1..].iter().enumerate() {
                let Some(w) = w.word() else { break };
                if w.starts_with('-') && w.ends_with('p') {
                    prompt = toks
                        .get(i + 2 + k)
                        .and_then(|t| t.word())
                        .map(|p| literal_word(p).unwrap_or_else(|| p.to_string()));
                    break;
                }
            }
            let Some(prompt) = prompt else { continue };
            let lower = prompt.to_lowercase();
            if !WORDS.iter().any(|w| lower.contains(w)) {
                continue;
            }
            let Some(mut f) = finding(ui, unit, *line, *col, 4, "JS014", "a yes/no prompt in the shell".into()) else {
                continue;
            };
            let clean = prompt.trim().trim_end_matches([' ', ':']).to_string();
            let lower_clean = clean.to_lowercase();
            let suffix = ["[y/n]", "(y/n)", "y/n", "[yes/no]", "(yes/no)", "yes/no"]
                .iter()
                .find(|sfx| lower_clean.ends_with(*sfx))
                .map_or(0, |sfx| sfx.len());
            let clean = clean[..clean.len() - suffix].trim().to_string();
            f.help = Some(format!(
                "use `[confirm({})]` on the recipe; `just --yes` answers it",
                just_string(&clean)
            ));
            out.push(f);
        }
    }
}

/// The recipe parameter a shell word stands for: `{{name}}`, `"$1"` (with
/// positional arguments), or `"$name"` / `"${name}"` (exported).
pub(super) fn param_of_word<'a>(
    cx: &Cx,
    unit: &Unit,
    r: &'a Recipe,
    gi: usize,
    col: usize,
    word: &str,
) -> Option<&'a Param> {
    let end = col + word.chars().count();
    if let Some(expr) = interpolation(cx, unit, gi, col, end) {
        return r.params.iter().find(|p| p.name == expr.trim());
    }
    if src_text(cx, unit, gi, col, end)?.contains("{{") {
        return None;
    }
    let v = unquote(word);
    let name = v
        .strip_prefix("${")
        .and_then(|v| v.strip_suffix('}'))
        .or_else(|| v.strip_prefix('$'))?;
    param_for(cx, unit, r, name).map(|(_, p)| p)
}

/// A word of shell source: plain text, or exactly one `{{expr}}`.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SrcWord {
    Lit(String),
    Expr(String),
}

impl SrcWord {
    /// The just expression for the word.
    pub(super) fn expr(&self) -> String {
        match self {
            SrcWord::Lit(v) => just_string(v),
            SrcWord::Expr(e) => e.clone(),
        }
    }
}

/// Split shell source (with `{{...}}` still in it) into simple words. `None`
/// for anything but plain words, quotes and whole-word interpolations.
pub(super) fn src_words(src: &str) -> Option<Vec<SrcWord>> {
    const MARK: char = '\u{E000}';
    let mut exprs = Vec::new();
    let mut text = String::new();
    let mut rest = src;
    while let Some(open) = rest.find("{{") {
        if rest[open..].starts_with("{{{{") {
            return None;
        }
        let close = rest[open..].find("}}")? + open;
        text.push_str(&rest[..open]);
        text.push(MARK);
        text.push(char::from_u32(0xE100 + exprs.len() as u32)?);
        exprs.push(rest[open + 2..close].trim().to_string());
        rest = &rest[close + 2..];
    }
    text.push_str(rest);
    let words = simple_words(&text)?;
    words
        .into_iter()
        .map(|w| {
            let mut chars = w.chars();
            match (chars.next(), chars.next(), chars.next()) {
                (Some(MARK), Some(n), None) => Some(SrcWord::Expr(exprs[(n as u32 - 0xE100) as usize].clone())),
                _ if w.contains(MARK) => None,
                _ => Some(SrcWord::Lit(w)),
            }
        })
        .collect()
}

/// The stages of a simple pipeline, split on `|` outside quotes.
pub(super) fn pipeline_stages(src: &str) -> Vec<String> {
    let mut stages = vec![String::new()];
    let mut quote = None;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '|') if chars.peek() == Some(&'|') => {
                chars.next();
                stages.last_mut().unwrap().push_str("||");
                continue;
            }
            (None, '|') => {
                stages.push(String::new());
                continue;
            }
            _ => {}
        }
        stages.last_mut().unwrap().push(c);
    }
    stages
}

/// A top-level backtick on one line: (source line, column of the opening
/// backtick, column after the closing one, command text).
pub(crate) fn whole_backtick(cx: &Cx, unit: &Unit) -> Option<(usize, usize, usize, String)> {
    if unit.kind != UnitKind::Backtick {
        return None;
    }
    let lines = command_lines(unit);
    let [(_, gl)] = lines.as_slice() else { return None };
    let o = gl.origin.as_ref()?;
    let start = o.src_col(0);
    let end = o.src_col(gl.text.chars().count());
    let src = cx.chars(o.line);
    let opens = start >= 1 && src.get(start - 1) == Some(&'`') && (start < 2 || src[start - 2] != '`');
    if !opens || src.get(end) != Some(&'`') {
        return None;
    }
    Some((o.line, start - 1, end + 1, gl.text.clone()))
}

/// Report a top-level backtick that a just function computes.
fn backtick_finding(
    cx: &Cx,
    ui: usize,
    (line, start, end, cmd): (usize, usize, usize, String),
    lint: &'static str,
    call: String,
) -> Option<Finding> {
    let unit = &cx.units[ui];
    // Point at the command inside the backticks.
    let mut f = finding(
        ui,
        unit,
        command_lines(unit)[0].0,
        0,
        cmd.chars().count(),
        lint,
        String::new(),
    )?;
    f.column = start;
    f.end_column = end;
    let what = if lint == "JS012" { "a path" } else { "a value" };
    f.message = format!("`` `{cmd}` `` computes {what} just has a function for");
    f.help = Some(format!("use `{call}`"));
    f.fix = vec![replace(line, start, end, call)];
    f.applicability = Applicability::MaybeIncorrect;
    Some(f)
}

/// Words of a pipeline stage when they are all literals.
fn literal_stage(stage: &[SrcWord]) -> Option<Vec<&str>> {
    stage
        .iter()
        .map(|w| match w {
            SrcWord::Lit(s) => Some(s.as_str()),
            SrcWord::Expr(_) => None,
        })
        .collect()
}

/// `cut -d' ' -f1` or `awk '{print $1}'`: the first field.
fn first_field(stage: &[SrcWord]) -> bool {
    let Some(words) = literal_stage(stage) else {
        return false;
    };
    match words.as_slice() {
        ["awk", "{print $1}"] | ["head", "-c", "64"] | ["head", "-c64"] => true,
        ["cut", args @ ..] => {
            // `-d' '` and `-f1`, in either order, each as one word or two;
            // or `-c1-64` (the hash is 64 characters).
            let (mut delim, mut field, mut chars) = (false, false, false);
            let mut i = 0;
            while i < args.len() {
                match (args[i], args.get(i + 1)) {
                    ("-d ", _) => delim = true,
                    ("-d", Some(&" ")) => (delim, i) = (true, i + 1),
                    ("-f1", _) => field = true,
                    ("-f", Some(&"1")) => (field, i) = (true, i + 1),
                    ("-c1-64", _) => chars = true,
                    ("-c", Some(&"1-64")) => (chars, i) = (true, i + 1),
                    _ => return false,
                }
                i += 1;
            }
            (delim && field && !chars) || (chars && !delim && !field)
        }
        _ => false,
    }
}

/// `sha256sum [FILE]` or `shasum -a 256 [FILE]`: the operand, if any.
fn sha_stage(stage: &[SrcWord]) -> Option<Option<&SrcWord>> {
    match stage {
        [SrcWord::Lit(c)] if c == "sha256sum" => Some(None),
        [SrcWord::Lit(c), f] if c == "sha256sum" => Some(Some(f)),
        [SrcWord::Lit(c), SrcWord::Lit(a), SrcWord::Lit(n)] if c == "shasum" && a == "-a" && n == "256" => Some(None),
        [SrcWord::Lit(c), SrcWord::Lit(a), SrcWord::Lit(n), f] if c == "shasum" && a == "-a" && n == "256" => {
            Some(Some(f))
        }
        _ => None,
    }
}

/// The value a stage prints: `echo W` (W and a newline), `echo -n W` or
/// `printf %s W` (W), `printf '%s\n' W` (W and a newline).
fn printed(stage: &[SrcWord]) -> Option<(String, bool)> {
    let lit = |w: &SrcWord, s: &str| matches!(w, SrcWord::Lit(v) if v == s);
    match stage {
        // dash's `echo` interprets backslashes.
        [e, w] if lit(e, "echo") && !matches!(w, SrcWord::Lit(v) if v.contains('\\')) => Some((w.expr(), true)),
        [e, n, w] if lit(e, "echo") && lit(n, "-n") && !matches!(w, SrcWord::Lit(v) if v.contains('\\')) => {
            Some((w.expr(), false))
        }
        [p, f, w] if lit(p, "printf") && lit(f, "%s") => Some((w.expr(), false)),
        [p, f, w] if lit(p, "printf") && lit(f, "%s\\n") => Some((w.expr(), true)),
        _ => None,
    }
    .filter(|(e, _)| !e.starts_with("'-"))
}

/// A pipeline just has a function for: hashes and case conversion.
fn pipeline_call(stages: &[Vec<SrcWord>]) -> Option<String> {
    match stages {
        // sha256sum FILE | cut -d' ' -f1
        [sha, cut] if first_field(cut) => {
            let file = sha_stage(sha)??;
            Some(format!("sha256_file({})", file.expr()))
        }
        // echo -n VALUE | sha256sum | cut -d' ' -f1
        [value, sha, cut] if first_field(cut) && sha_stage(sha) == Some(None) => {
            let (v, newline) = printed(value)?;
            Some(if newline {
                format!("sha256({v} + \"\\n\")")
            } else {
                format!("sha256({v})")
            })
        }
        // echo VALUE | tr a-z A-Z
        [value, tr] => {
            let (v, _) = printed(value)?;
            match literal_stage(tr).as_deref()? {
                ["tr", "a-z", "A-Z"] | ["tr", "[:lower:]", "[:upper:]"] => Some(format!("uppercase({v})")),
                ["tr", "A-Z", "a-z"] | ["tr", "[:upper:]", "[:lower:]"] => Some(format!("lowercase({v})")),
                _ => None,
            }
        }
        _ => None,
    }
}

/// What JS013 suggests for a backtick's command.
fn backtick_value_call(cmd: &str) -> Option<String> {
    // just does not interpolate backticks: `{{x}}` there is literal text.
    if cmd.contains("{{") {
        return None;
    }
    let stages: Vec<Vec<SrcWord>> = pipeline_stages(cmd)
        .iter()
        .map(|s| src_words(s))
        .collect::<Option<_>>()?;
    if let [stage] = stages.as_slice() {
        let w = literal_stage(stage)?;
        return Some(match w.as_slice() {
            ["nproc"] | ["getconf", "_NPROCESSORS_ONLN"] | ["sysctl", "-n", "hw.ncpu"] => "num_cpus()".into(),
            ["uuidgen"] => "uuid()".into(),
            ["date", fmt] if fmt.starts_with('+') && same_strftime(&fmt[1..]) => {
                format!("datetime({})", just_string(&fmt[1..]))
            }
            ["date", "-u", fmt] if fmt.starts_with('+') && same_strftime(&fmt[1..]) => {
                format!("datetime_utc({})", just_string(&fmt[1..]))
            }
            ["cat", f] if !f.starts_with('-') => format!("trim_end_match(read({}), \"\\n\")", just_string(f)),
            _ => return None,
        });
    }
    pipeline_call(&stages)
}

/// What JS012 suggests for a backtick's command.
fn backtick_path_call(cx: &Cx, cmd: &str) -> Option<String> {
    if cmd.contains("{{") {
        return None;
    }
    let words = simple_words(cmd.trim())?;
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let moved = cx.settings.working_directory.is_some();
    let operand = |f: &str| (!f.is_empty() && !f.starts_with('-')).then(|| just_string(f));
    Some(match w.as_slice() {
        ["pwd"] if !moved => "justfile_directory()".into(),
        ["basename", f] => format!("file_name({})", operand(f)?),
        ["dirname", f] => format!("parent_directory({})", operand(f)?),
        ["realpath", f] | ["readlink", "-f", f] if !moved => format!("canonicalize({})", operand(f)?),
        _ => return None,
    })
}
