//! The lints themselves. See `mod.rs` for how to add one.

use super::{Cx, Finding, Group, Lint};
use crate::diagnostic::Replacement;
use crate::script::{GenLine, Unit, UnitKind};

pub static LINTS: &[Lint] = &[
    Lint {
        code: "JS001",
        name: "line-state-lost",
        group: Group::Correctness,
        summary: "A recipe line changes shell state (`cd`, `export`, `VAR=x`) that the next line cannot see",
        explanation: r#"
**What it does:** flags a line of a linewise recipe that only changes shell
state: `cd`, `pushd`, `export`, `source`, `set`, `VAR=value`, ...

**Why is this bad?** just runs every line of a linewise recipe in a new shell,
so the change is lost before the next line runs.

**Example:**

```just
build:
    cd frontend
    npm run build      # runs in the justfile's directory, not frontend/
```

Use instead:

```just
build:
    cd frontend && npm run build
```

or `[working-directory('frontend')]`, or a shebang or `[script]` recipe.
"#,
        check: line_state_lost,
    },
    Lint {
        code: "JS002",
        name: "positional-without-setting",
        group: Group::Correctness,
        summary: "`$1`, `$@`, ... used in a recipe that does not receive positional arguments",
        explanation: r#"
**What it does:** flags positional parameters (`$1`, `$@`, `$*`, `$#`) in a
linewise recipe when neither `set positional-arguments` nor the
`[positional-arguments]` attribute is in effect.

**Why is this bad?** without that setting just does not pass the recipe's
arguments to the shell, so `$1` is empty (and an error under `set -u`, which
is just's default shell `sh -cu`).

**Example:**

```just
greet name:
    echo "hello $1"
```

Use instead:

```just
[positional-arguments]
greet name:
    echo "hello $1"
```

or `echo "hello {{name}}"`.
"#,
        check: positional_without_setting,
    },
    Lint {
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
"#,
        check: unquoted_interpolation,
    },
    Lint {
        code: "JS004",
        name: "noisy-echo",
        group: Group::Style,
        summary: "`echo` line that just also echoes, printing the text twice",
        explanation: r#"
**What it does:** flags `echo` and `printf` lines that just prints before it
runs them.

**Why is this bad?** just echoes each recipe line to stderr before running it,
so the message is printed twice: once as the command and once as its output.

**Example:**

```just
deploy:
    echo "Deploying..."
```

Use instead:

```just
deploy:
    @echo "Deploying..."
```
"#,
        check: noisy_echo,
    },
    Lint {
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
"#,
        check: missing_strict_mode,
    },
    Lint {
        code: "JS006",
        name: "parameter-not-exported",
        group: Group::Correctness,
        summary: "`$name` used for a recipe parameter that is not exported",
        explanation: r#"
**What it does:** flags `$name` and `${name}` where `name` is a parameter of
the recipe that is not exported to the environment.

**Why is this bad?** recipe parameters are just variables, not shell
variables. Unless the parameter is declared with `$` (or `set export` is on),
`$name` is empty in the shell.

**Example:**

```just
clean dir:
    rm -rf "$dir"
```

Use instead:

```just
clean $dir:
    rm -rf "$dir"
```

or `rm -rf {{quote(dir)}}`.
"#,
        check: parameter_not_exported,
    },
];

/// Find `$name` / `${name}` outside single quotes; returns (gen col, len, name).
fn shell_vars(text: &str, quote: &mut Option<char>) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if *quote == Some('\'') {
            if c == '\'' {
                *quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                i += 2;
                continue;
            }
            '\'' if quote.is_none() => *quote = Some('\''),
            '"' => *quote = if *quote == Some('"') { None } else { Some('"') },
            '#' if quote.is_none() && (i == 0 || chars[i - 1].is_whitespace()) => break,
            '$' => {
                let braced = chars.get(i + 1) == Some(&'{');
                let start = if braced { i + 2 } else { i + 1 };
                let name: String = chars[start.min(chars.len())..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .collect();
                if !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) {
                    let len = name.chars().count() + if braced { 3 } else { 1 };
                    out.push((i, len, name));
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word { text: String, line: usize, col: usize },
    Op,
}

/// Split shell code into words, quote-aware; enough for these lints.
fn tokens(lines: &[(usize, &GenLine)]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = (0, 0);
    let mut quote: Option<char> = None;
    let push = |cur: &mut String, start: (usize, usize), out: &mut Vec<Tok>| {
        if !cur.is_empty() {
            out.push(Tok::Word {
                text: std::mem::take(cur),
                line: start.0,
                col: start.1,
            });
        }
    };
    for &(li, gl) in lines {
        let chars: Vec<char> = gl.text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = quote {
                cur.push(c);
                if c == '\\' && q == '"' && i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if cur.is_empty() {
                start = (li, i);
            }
            match c {
                '\\' if i + 1 == chars.len() => {}
                '\\' => {
                    cur.push(c);
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                '\'' | '"' | '`' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '#' if cur.is_empty() => break,
                ';' | '&' | '|' | '(' | ')' | '<' | '>' => {
                    push(&mut cur, start, &mut out);
                    out.push(Tok::Op);
                }
                c if c.is_whitespace() => push(&mut cur, start, &mut out),
                _ => cur.push(c),
            }
            i += 1;
        }
        if quote.is_none() && !gl.text.ends_with('\\') {
            push(&mut cur, start, &mut out);
        }
    }
    push(&mut cur, start, &mut out);
    out
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// The command lines of a linewise or backtick unit (no header, no directives),
/// with their indices in `unit.lines`.
fn command_lines(unit: &Unit) -> Vec<(usize, &GenLine)> {
    let Some(first) = unit.command_line else { return vec![] };
    unit.lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.origin.as_ref().is_some_and(|o| o.line >= first))
        .collect()
}

/// Lines that came from the justfile (the body of a script unit).
fn source_lines(unit: &Unit) -> Vec<(usize, &GenLine)> {
    unit.lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.origin.is_some() && !l.text.trim_start().starts_with("# shellcheck"))
        .collect()
}

/// Build a finding for generated chars `col..col+len` of `unit.lines[gen_line]`.
fn finding(
    unit_idx: usize,
    unit: &Unit,
    gen_line: usize,
    col: usize,
    len: usize,
    lint: &'static str,
    message: String,
) -> Option<Finding> {
    let o = unit.lines[gen_line].origin.as_ref()?;
    Some(Finding {
        lint,
        line: o.line,
        column: o.src_col(col),
        end_line: o.line,
        end_column: o.src_col(col + len),
        message,
        help: None,
        fix: vec![],
        recipe: unit.recipe.clone(),
        unit: Some(unit_idx),
    })
}

fn insert(line: usize, column: usize, text: impl Into<String>) -> Replacement {
    Replacement {
        line,
        column,
        end_line: line,
        end_column: column,
        replacement: text.into(),
    }
}

/// Index of the next linewise unit of the same recipe.
fn next_in_recipe(cx: &Cx, i: usize) -> Option<usize> {
    let u = &cx.units[i];
    let n = cx.units.get(i + 1)?;
    (n.kind == UnitKind::Linewise && n.recipe == u.recipe).then_some(i + 1)
}

fn line_state_lost(cx: &Cx, out: &mut Vec<Finding>) {
    for (i, unit) in cx.units.iter().enumerate() {
        if unit.kind != UnitKind::Linewise {
            continue;
        }
        let Some(next) = next_in_recipe(cx, i) else { continue };
        let lines = command_lines(unit);
        let toks = tokens(&lines);
        if toks.contains(&Tok::Op) {
            continue;
        }
        let Some(Tok::Word { text, line, col }) = toks.first() else {
            continue;
        };
        let all_assignments = toks
            .iter()
            .all(|t| matches!(t, Tok::Word { text, .. } if is_assignment(text)));
        let what = match text.as_str() {
            "cd" | "pushd" | "popd" => format!("`{text}` only changes the directory for this line"),
            "set" if toks.len() == 1 => continue,
            "export" | "unset" | "source" | "." | "shopt" | "alias" | "set" | "ulimit" | "umask" | "declare"
            | "typeset" | "readonly" => format!("`{text}` only affects this line"),
            _ if all_assignments => "this assignment only affects this line".to_string(),
            _ => continue,
        };
        let len = if all_assignments && !matches!(text.as_str(), "cd" | "pushd" | "popd") {
            text.split('=').next().unwrap().chars().count()
        } else {
            text.chars().count()
        };
        let Some(mut f) = finding(
            i,
            unit,
            *line,
            *col,
            len,
            "JS001",
            format!("{what}: just runs each recipe line in a new shell"),
        ) else {
            continue;
        };

        // Suggest joining this line with the next one using `&&`.
        let next_unit = &cx.units[next];
        let next_lines = command_lines(next_unit);
        let joinable = lines.len() == 1
            && next_lines.len() == 1
            && next_unit.lines.len() == unit.lines.len()
            && next_unit.command_line.is_some_and(|l| {
                let t = cx.lines.get(l).map(|s| s.trim_start()).unwrap_or("");
                !t.starts_with(['@', '-'])
            });
        let this_src = unit.command_line.and_then(|l| cx.lines.get(l)).copied().unwrap_or("");
        let next_src = next_unit
            .command_line
            .and_then(|l| cx.lines.get(l))
            .copied()
            .unwrap_or("");
        let this_cmd = this_src.trim();
        let next_cmd = next_src.trim();
        if joinable {
            let l1 = unit.command_line.unwrap();
            let l2 = next_unit.command_line.unwrap();
            let end1 = this_src.trim_end().chars().count();
            let start2 = next_src.chars().take_while(|c| c.is_whitespace()).count();
            f.fix = vec![Replacement {
                line: l1,
                column: end1,
                end_line: l2,
                end_column: start2,
                replacement: " && ".into(),
            }];
            f.help = Some(format!("run both in one shell: `{this_cmd} && {next_cmd}`"));
        } else {
            f.help = Some(
                "chain the commands with `&&`, use `[working-directory]`, or make this a shebang or `[script]` recipe"
                    .into(),
            );
        }
        out.push(f);
    }
}

fn positional_without_setting(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind != UnitKind::Linewise || unit.positional {
            continue;
        }
        let lines = command_lines(unit);
        // A function definition has positional parameters of its own.
        if lines.iter().any(|(_, l)| l.text.contains("()")) {
            continue;
        }
        let mut quote: Option<char> = None;
        for &(li, gl) in &lines {
            let chars: Vec<char> = gl.text.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let c = chars[i];
                if quote == Some('\'') {
                    if c == '\'' {
                        quote = None;
                    }
                    i += 1;
                    continue;
                }
                match c {
                    '\\' => {
                        i += 2;
                        continue;
                    }
                    '\'' if quote.is_none() => quote = Some('\''),
                    '"' => quote = if quote == Some('"') { None } else { Some('"') },
                    '#' if quote.is_none() && (i == 0 || chars[i - 1].is_whitespace()) => break,
                    '$' => {
                        let next = chars.get(i + 1).copied();
                        let (param, len) = match next {
                            Some(d @ '1'..='9') => (d.to_string(), 2),
                            Some(s @ ('@' | '*' | '#')) => (s.to_string(), 2),
                            Some('{') => {
                                let inner: String = chars[i + 2..].iter().take_while(|&&c| c != '}').collect();
                                let ok = inner.chars().all(|c| c.is_ascii_digit()) && !inner.is_empty() && inner != "0"
                                    || matches!(inner.as_str(), "@" | "*" | "#");
                                if !ok {
                                    i += 1;
                                    continue;
                                }
                                let n = inner.chars().count() + 3;
                                (inner, n)
                            }
                            _ => {
                                i += 1;
                                continue;
                            }
                        };
                        if let Some(mut f) = finding(
                            ui,
                            unit,
                            li,
                            i,
                            len,
                            "JS002",
                            format!("`${param}` is empty: recipe arguments are not passed as positional parameters"),
                        ) {
                            f.help = Some("add `[positional-arguments]` to the recipe (or `set positional-arguments`), or use `{{param}}`".into());
                            if let Some(rl) = unit.recipe_line {
                                f.fix = vec![insert(rl, 0, "[positional-arguments]\n")];
                            }
                            out.push(f);
                        }
                        i += len;
                        continue;
                    }
                    _ => {}
                }
                i += 1;
            }
        }
    }
}

fn unquoted_interpolation(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        // Quote state carries across continuation lines and script lines.
        let mut quote: Option<char> = None;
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
                                out.push(f);
                            }
                        }
                    }
                    i = pe;
                    continue;
                }
                let c = chars[i];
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
            }
        }
    }
}

fn noisy_echo(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind != UnitKind::Linewise || !unit.echoed {
            continue;
        }
        let lines = command_lines(unit);
        let Some(Tok::Word { text, line, col }) = tokens(&lines).into_iter().next() else {
            continue;
        };
        if text != "echo" && text != "printf" {
            continue;
        }
        let Some(mut f) = finding(
            ui,
            unit,
            line,
            col,
            text.chars().count(),
            "JS004",
            format!("just prints this line before running it, so the `{text}` output appears twice"),
        ) else {
            continue;
        };
        let src_line = unit.command_line.unwrap_or(f.line);
        let src = cx.chars(src_line);
        let indent = src.iter().take_while(|c| c.is_whitespace()).count();
        let prefix: String = src[indent..].iter().take_while(|&&c| c == '@' || c == '-').collect();
        if let Some(at) = prefix.find('@') {
            // In a quiet recipe `@` turns echoing back on.
            f.help = Some("remove the `@`, which turns echoing back on in a quiet recipe".into());
            f.fix = vec![Replacement {
                line: src_line,
                column: indent + at,
                end_line: src_line,
                end_column: indent + at + 1,
                replacement: String::new(),
            }];
        } else {
            f.help = Some(format!(
                "prefix the line with `@`: `@{}`",
                src[indent..].iter().collect::<String>()
            ));
            f.fix = vec![insert(src_line, indent, "@")];
        }
        out.push(f);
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
        }
        out.push(f);
    }
}

fn parameter_not_exported(cx: &Cx, out: &mut Vec<Finding>) {
    if cx.settings.export {
        return;
    }
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(recipe) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        let hidden: Vec<&str> = recipe
            .params
            .iter()
            .filter(|p| !p.exported && !cx.justfile.exports.contains(&p.name))
            .map(|p| p.name.as_str())
            .collect();
        if hidden.is_empty() {
            continue;
        }
        // Variables the script assigns itself are fine.
        let lines = source_lines(unit);
        let assigned = |name: &str| {
            lines.iter().any(|(_, l)| {
                let t = l.text.as_str();
                t.contains(&format!("{name}="))
                    || t.contains(&format!("read {name}"))
                    || t.contains(&format!("for {name} "))
            })
        };
        let mut quote = None;
        for &(gi, gl) in &lines {
            for (col, len, name) in shell_vars(&gl.text, &mut quote) {
                if !hidden.contains(&name.as_str()) || assigned(&name) {
                    continue;
                }
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    col,
                    len,
                    "JS006",
                    format!("`{name}` is a recipe parameter, but it is not exported to the shell"),
                ) else {
                    continue;
                };
                f.help = Some(format!(
                    "export it with `${name}` in the recipe header, or use `{{{{{name}}}}}`"
                ));
                // Insert `$` before the parameter name in the header.
                let header = cx.chars(recipe.line);
                let colon = header.iter().position(|&c| c == ':').unwrap_or(header.len());
                let name_chars: Vec<char> = name.chars().collect();
                let at = (recipe.name.chars().count()..colon).find(|&k| {
                    header[k..].starts_with(&name_chars)
                        && !header
                            .get(k + name_chars.len())
                            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                        && header
                            .get(k.wrapping_sub(1))
                            .is_some_and(|c| c.is_whitespace() || *c == '*' || *c == '+')
                });
                if let Some(at) = at {
                    f.fix = vec![insert(recipe.line, at, "$")];
                }
                out.push(f);
            }
        }
    }
}
