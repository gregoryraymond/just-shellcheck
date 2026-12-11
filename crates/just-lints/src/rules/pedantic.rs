//! Pedantic: stricter checks, off by default.

use super::util::*;
use crate::diagnostic::{Applicability, Replacement};
use crate::engine::{Cx, Finding, Group, Lint};
use crate::script::UnitKind;
use crate::shell::*;

pub const UNQUOTED_INTERPOLATION: Lint = Lint {
    code: "JS003",
    name: "unquoted-interpolation",
    group: Group::Pedantic,
    summary: "`{{...}}` interpolated into shell code without quoting",
    explanation: r#"
**What it does:** flags `{{expr}}` interpolations that are not inside shell
quotes.

**Why is this bad?** just pastes the value into the script as text before the
shell runs it. A value with spaces, quotes or `*` is split, globbed or even
executed. It is the just version of shellcheck's SC2086.

Variables assigned a plain string that needs no quoting (`dir := "build/out"`)
are not flagged.

**Example:**

```just
clean dir:
    rm -rf {{dir}}
```

Use instead:

```just
clean dir:
    rm -rf {{quote(dir)}}
```

**Fix:** maybe-incorrect. A value that was meant to be several words
(`cargo build {{flags}}` with `flags := '--release --locked'`) becomes one.
"#,
    check: unquoted_interpolation,
};

pub const MISSING_STRICT_MODE: Lint = Lint {
    code: "JS005",
    name: "missing-strict-mode",
    group: Group::Pedantic,
    summary: "Shebang or `[script]` recipe that does not stop on errors",
    explanation: r#"
**What it does:** flags shebang and `[script]` recipes run by a shell without
`-e` (`set -e`, `set -euo pipefail`, or `-e` on the interpreter line).

**Why is this bad?** linewise recipes stop at the first failing line, but a
script recipe keeps going after a command fails unless the script asks it not
to. The recipe can then report success after a failure.

**Example:**

```just
release:
    #!/usr/bin/env bash
    cargo build --release
    cp target/release/app dist/
```

Use instead:

```just
release:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --release
    cp target/release/app dist/
```

**Fix:** maybe-incorrect, on purpose: the script now stops at the first
failure, and `-u` also makes an unset variable an error.
"#,
    check: missing_strict_mode,
};

fn unquoted_interpolation(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        // Quote state carries across continuation lines and script lines.
        // `$(` starts a new quoting context; `stack` holds the outer ones
        // with the count of `(` open inside each substitution.
        let mut quote: Option<char> = None;
        let mut stack: Vec<(Option<char>, usize)> = Vec::new();
        for (gi, gl) in source_lines(unit) {
            let Some(o) = &gl.origin else { continue };
            let chars: Vec<char> = gl.text.chars().collect();
            let src = cx.chars(o.line);
            let mut i = 0;
            while i < chars.len() {
                if let Some(&(ps, pe)) = o.placeholders.iter().find(|p| p.0 == i) {
                    if quote.is_none() {
                        let (s, e) = (o.src_col(ps), o.src_col(pe));
                        let text: String = src.get(s..e).map(|c| c.iter().collect()).unwrap_or_default();
                        let expr = text.trim_start_matches('{').trim_end_matches('}').trim();
                        // A variable holding a constant that needs no quoting is fine.
                        let safe_constant = cx.justfile.literals.get(expr).is_some_and(|v| {
                            !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || "_./-+:=,@%".contains(c))
                        });
                        let is_literal = expr.starts_with(['"', '\''])
                            || expr.chars().all(|c| c.is_ascii_digit())
                            || expr.starts_with("quote(")
                            || safe_constant;
                        if !is_literal {
                            if let Some(mut f) = finding(
                                ui,
                                unit,
                                gi,
                                ps,
                                pe - ps,
                                "JS003",
                                format!("`{text}` is interpolated without quoting"),
                            ) {
                                f.help = Some(format!("quote it: `{{{{quote({expr})}}}}`"));
                                f.fix = vec![Replacement {
                                    line: o.line,
                                    column: s,
                                    end_line: o.line,
                                    end_column: e,
                                    replacement: format!("{{{{quote({expr})}}}}"),
                                }];
                                f.applicability = Applicability::MaybeIncorrect;
                                out.push(f);
                            }
                        }
                    }
                    i = pe;
                    continue;
                }
                let c = chars[i];
                if quote != Some('\'') && c == '$' && chars.get(i + 1) == Some(&'(') && chars.get(i + 2) != Some(&'(') {
                    stack.push((quote, 0));
                    quote = None;
                    i += 2;
                    continue;
                }
                if quote.is_none() {
                    if let Some((outer, depth)) = stack.last_mut() {
                        match c {
                            '(' => *depth += 1,
                            ')' if *depth > 0 => *depth -= 1,
                            ')' => {
                                quote = *outer;
                                stack.pop();
                                i += 1;
                                continue;
                            }
                            _ => {}
                        }
                    }
                }
                match (quote, c) {
                    (Some('\''), '\'') => quote = None,
                    (Some('\''), _) => {}
                    (_, '\\') => {
                        i += 2;
                        continue;
                    }
                    (None, '\'') => quote = Some('\''),
                    (None, '"') => quote = Some('"'),
                    (Some('"'), '"') => quote = None,
                    (None, '#') if i == 0 || chars[i - 1].is_whitespace() => break,
                    _ => {}
                }
                i += 1;
            }
            if unit.kind == UnitKind::Linewise && !gl.text.ends_with('\\') {
                quote = None;
                stack.clear();
            }
        }
    }
}

fn has_errexit_flag(args: &[String]) -> bool {
    let words: Vec<&str> = args.iter().flat_map(|a| a.split_whitespace()).collect();
    words.iter().enumerate().any(|(i, w)| {
        (w.starts_with('-') && !w.starts_with("--") && w[1..].contains('e') && *w != "-S")
            || (*w == "-o" && words.get(i + 1) == Some(&"errexit"))
    })
}

fn missing_strict_mode(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if !matches!(unit.kind, UnitKind::Shebang | UnitKind::Script) {
            continue;
        }
        let Some(recipe) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        let body = source_lines(unit);
        let Some(&(first_gi, first)) = body.first() else {
            continue;
        };
        // Interpreter flags.
        let interp: Vec<String> = match unit.kind {
            UnitKind::Shebang => first.text[2..].split_whitespace().map(String::from).collect(),
            _ => match recipe.attribute("script") {
                Some(a) if !a.args.is_empty() => a.args.clone(),
                _ => cx
                    .settings
                    .script_interpreter
                    .clone()
                    .unwrap_or_else(|| vec!["sh".into(), "-eu".into()]),
            },
        };
        if has_errexit_flag(&interp[1.min(interp.len())..]) {
            continue;
        }
        let toks = tokens(&body);
        let mut has_set_e = false;
        for (i, t) in toks.iter().enumerate() {
            if let Tok::Word { text, .. } = t {
                if text == "set" {
                    let args: Vec<String> = toks[i + 1..]
                        .iter()
                        .map_while(|t| match t {
                            Tok::Word { text, .. } if text.starts_with(['-', '+']) || text == "errexit" => {
                                Some(text.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    if has_errexit_flag(&args) {
                        has_set_e = true;
                    }
                }
            }
        }
        if has_set_e {
            continue;
        }
        let (gi, len) = if unit.kind == UnitKind::Shebang {
            (first_gi, first.text.chars().count())
        } else {
            (first_gi, 0)
        };
        let message = match unit.kind {
            UnitKind::Shebang => "this script keeps running after a command fails",
            _ => "this `[script]` recipe keeps running after a command fails",
        };
        let Some(mut f) = finding(ui, unit, gi, 0, len, "JS005", message.to_string()) else {
            continue;
        };
        if unit.kind == UnitKind::Script {
            // Point at the recipe header instead of a body line.
            let header = cx.chars(recipe.line);
            f.line = recipe.line;
            f.end_line = recipe.line;
            f.column = 0;
            f.end_column = header.iter().take_while(|&&c| c != ':').count();
        }
        let set = if matches!(unit.shell.as_str(), "bash" | "ksh") {
            "set -euo pipefail"
        } else {
            "set -eu"
        };
        f.help = Some(format!("add `{set}` at the top of the script"));
        if let Some(insert_line) = unit.recipe_directive_line {
            f.fix = vec![insert(insert_line, 0, format!("{}{set}\n", unit.indent))];
            f.applicability = Applicability::MaybeIncorrect;
        }
        out.push(f);
    }
}

pub const MANUAL_ENV_DEFAULT: Lint = Lint {
    code: "JS015",
    name: "manual-env-default",
    group: Group::Pedantic,
    summary: "`${VAR:-default}` for an environment variable instead of `env()`",
    explanation: r#"
**What it does:** flags `${VAR:-word}`, `${VAR-word}`, `${VAR:?}` and
`${VAR?}` for an environment variable that the recipe does not set itself.

**Why is this bad?** just's `env("VAR", "word")` and `env("VAR")` read the
environment (including `.env` with `set dotenv-load`) in one place, and
`just --evaluate` shows the result.

**Example:**

```just
deploy:
    ./deploy.sh --region "${AWS_REGION:-eu-west-1}"
```

Use instead:

```just
region := env("AWS_REGION", "eu-west-1")

deploy:
    ./deploy.sh --region "{{region}}"
```

**Fix:** maybe-incorrect. `env()` keeps a variable that is set but empty
(`${VAR:-word}` and `${VAR:?}` do not); a missing variable for `env("VAR")`
stops just with its own message and exit status 1 (a script recipe before
it starts); and the value is pasted into the script as text, so quotes or
`$` in it are read by the shell.
"#,
    check: manual_env_default,
};

fn manual_env_default(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let recipe = unit.recipe.as_deref().and_then(|n| cx.recipe(n));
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
                if !matches!(op.as_str(), ":-" | "-" | ":?" | "?") {
                    continue;
                }
                let is_env_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
                let is_param = recipe.is_some_and(|r| r.params.iter().any(|p| p.name == name));
                let is_just_var = cx.justfile.exports.contains(&name)
                    || (cx.settings.export && cx.justfile.assignments.contains(&name));
                if !is_env_name || is_param || is_just_var || assigns(unit, &name) {
                    continue;
                }
                let word_start = start + 2 + name.chars().count() + op.chars().count();
                let src_word = src_text(cx, unit, gi, word_start, end - 1).unwrap_or_default();
                let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let call = if op.ends_with('?') {
                    Some(format!("env({})", just_string(&name)))
                } else if src_word.contains("{{") {
                    None
                } else {
                    param_word_literal(&word).map(|v| format!("env({}, {})", just_string(&name), just_string(&v)))
                };
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS015",
                    format!("`{text}` reads the environment in the shell"),
                ) else {
                    continue;
                };
                f.help = Some(match &call {
                    Some(c) => format!("use `{{{{{c}}}}}`, or a variable: `x := {c}`"),
                    None => format!("use just's `env({})`", just_string(&name)),
                });
                if let Some(c) = call {
                    if let Some(edit) = replace_gen(unit, gi, start, end, format!("{{{{{c}}}}}")) {
                        f.fix = vec![edit];
                        f.applicability = Applicability::MaybeIncorrect;
                    }
                }
                out.push(f);
            }
        }
    }
}
