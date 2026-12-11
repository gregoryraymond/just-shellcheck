//! Correctness: code that does not do what it looks like it does.

use super::util::*;
use crate::diagnostic::Replacement;
use crate::engine::{Cx, Finding, Group, Lint};
use crate::script::UnitKind;
use crate::shell::*;

pub const LINE_STATE_LOST: Lint = Lint {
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
};

pub const POSITIONAL_WITHOUT_SETTING: Lint = Lint {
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
};

pub const PARAMETER_NOT_EXPORTED: Lint = Lint {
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
};

fn line_state_lost(cx: &Cx, out: &mut Vec<Finding>) {
    for (i, unit) in cx.units.iter().enumerate() {
        if unit.kind != UnitKind::Linewise {
            continue;
        }
        let Some(next) = next_in_recipe(cx, i) else { continue };
        let lines = command_lines(unit);
        let toks = tokens(&lines);
        if toks.iter().any(|t| matches!(t, Tok::Op(_))) {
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
