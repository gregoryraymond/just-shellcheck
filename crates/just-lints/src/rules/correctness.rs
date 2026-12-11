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

pub const SCRIPT_PATH_IN_RECIPE: Lint = Lint {
    code: "JS016",
    name: "script-path-in-recipe",
    group: Group::Correctness,
    summary: "`$0` or `BASH_SOURCE` in a shebang or `[script]` recipe names a temporary file",
    explanation: r#"
**What it does:** flags `$0`, `${0...}` and `BASH_SOURCE` in shebang and
`[script]` recipes, for example the "directory of this script" idiom
`$(dirname "$0")` or `$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)`.

**Why is this bad?** just writes the recipe body to a temporary file such as
`/tmp/just-Xf3k/build` and runs that, so `$0` is the temporary file and its
directory is a temporary directory, not the one the justfile is in. Files
looked up "next to the script" are not found.

**Example:**

```just
build:
    #!/usr/bin/env bash
    here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    "$here/scripts/build.sh"
```

Use instead:

```just
build:
    #!/usr/bin/env bash
    here="{{source_directory()}}"
    "$here/scripts/build.sh"
```

`source_directory()` is the directory of the file the recipe is written in
(the justfile, or the imported file); `justfile_directory()` is the root
justfile's.

**Fix:** machine-applicable for the directory idioms (`dirname`, optionally
inside `cd ... && pwd`, `realpath` or `readlink -f`): they become
`{{source_directory()}}`. Other uses of `$0` are only reported. Linewise
recipes are not flagged: there `$0` is the shell's name (`sh`), and
`dirname "$0"` happens to be `.`, the working directory.
"#,
    check: script_path_in_recipe,
};

/// Positions of `$0`, `${0...}`, `$BASH_SOURCE` and `${BASH_SOURCE...}` in
/// shell text, outside single quotes and comments.
fn script_path_refs(text: &str) -> Vec<(usize, usize)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut dq = false;
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '\\' => {
                i += 2;
                continue;
            }
            '\'' if !dq => {
                i = (i + 1..c.len()).find(|&k| c[k] == '\'').map_or(c.len(), |k| k + 1);
                continue;
            }
            '"' => dq = !dq,
            '#' if !dq && (i == 0 || c[i - 1].is_whitespace()) => break,
            '$' => {
                let rest: String = c[i + 1..].iter().collect();
                let len = if rest.starts_with('0') && !rest[1..].starts_with(|ch: char| ch.is_ascii_digit()) {
                    Some(2)
                } else if rest.starts_with("BASH_SOURCE")
                    && !rest["BASH_SOURCE".len()..].starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
                {
                    Some(1 + "BASH_SOURCE".len())
                } else if rest.starts_with("{0") || rest.starts_with("{BASH_SOURCE") {
                    let close = (i + 2..c.len()).find(|&k| c[k] == '}');
                    close.map(|k| k + 1 - i)
                } else {
                    None
                };
                if let Some(len) = len {
                    out.push((i, i + len));
                    i += len;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Whether `inner` (a command substitution's text) only computes the
/// directory of the script: `dirname "$0"`, `cd "$(dirname "$0")" && pwd`,
/// `dirname "$(realpath "$0")"`, ...
fn is_script_dir_idiom(inner: &str) -> bool {
    let refs = script_path_refs(inner);
    if refs.is_empty() || !inner.contains("dirname") {
        return false;
    }
    let chars: Vec<char> = inner.chars().collect();
    let mut text = String::new();
    let mut last = 0;
    for (s, e) in refs {
        text.extend(&chars[last..s]);
        text.push_str(" SELF ");
        last = e;
    }
    text.extend(&chars[last..]);
    const ALLOWED: [&str; 16] = [
        "SELF",
        "dirname",
        "cd",
        "pwd",
        "realpath",
        "readlink",
        "-f",
        "-P",
        "-L",
        "-e",
        "-m",
        "--",
        "/dev/null",
        "2",
        "1",
        "-q",
    ];
    text.replace(|ch: char| "\"$(){}&;|<>".contains(ch), " ")
        .split_whitespace()
        .all(|w| ALLOWED.contains(&w))
}

fn script_path_in_recipe(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if !matches!(unit.kind, UnitKind::Shebang | UnitKind::Script) {
            continue;
        }
        let body = source_lines(unit);
        // The shebang line itself is not shell code.
        let skip = usize::from(unit.kind == UnitKind::Shebang);
        for &(gi, gl) in body.iter().skip(skip) {
            let mut covered: Vec<(usize, usize)> = Vec::new();
            for e in expansions(&gl.text) {
                let Expansion::Command { start, end, inner, .. } = e else {
                    continue;
                };
                if !is_script_dir_idiom(&inner) {
                    continue;
                }
                let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS016",
                    format!("`{text}` is a temporary directory: just runs this recipe from a temporary file"),
                ) else {
                    continue;
                };
                f.help = Some("use `{{source_directory()}}`, the directory of the file this recipe is in".into());
                if let Some(edit) = replace_gen(unit, gi, start, end, "{{source_directory()}}") {
                    f.fix = vec![edit];
                }
                covered.push((start, end));
                out.push(f);
            }
            for (start, end) in script_path_refs(&gl.text) {
                if covered.iter().any(|&(s, e)| start >= s && end <= e) {
                    continue;
                }
                let text = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS016",
                    format!("`{text}` is a temporary file: just runs this recipe from a temporary file"),
                ) else {
                    continue;
                };
                f.help = Some(
                    "use `{{source_directory()}}` or `{{justfile_directory()}}` for directories, and `{{recipe_name()}}` for the name"
                        .into(),
                );
                out.push(f);
            }
        }
    }
}

pub const INTERPOLATION_IN_BACKTICK: Lint = Lint {
    code: "JS023",
    name: "interpolation-in-backtick",
    group: Group::Correctness,
    summary: "`{{...}}` inside a backtick is passed to the shell as text",
    explanation: r#"
**What it does:** flags `{{...}}` inside just backticks
(`` v := `git log {{branch}}` ``).

**Why is this bad?** just does not interpolate backticks: the shell gets the
characters `{{branch}}`, not the value of `branch`.

**Example:**

```just
branch := 'main'
log := `git log --oneline {{branch}}`
```

Use instead:

```just
branch := 'main'
log := shell('git log --oneline "$1"', branch)
```

`shell(command, args...)` runs `command` with the shell just uses for
backticks, with `args` as `$1`, `$2`, ...; the values are never parsed as
shell code.

**Fix:** maybe-incorrect (the command's output changes, which is the point):
single-line backticks whose `{{...}}` are outside single quotes become a
`shell()` call, each interpolation passed as an argument. Others are only
reported.
"#,
    check: interpolation_in_backtick,
};

/// `{{expr}}` in backtick text: (start, end, expr), outside `{{{{`.
fn backtick_interpolations(text: &str) -> Vec<(usize, usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < c.len() {
        if c[i] == '{' && c[i + 1] == '{' {
            if c.get(i + 2) == Some(&'{') && c.get(i + 3) == Some(&'{') {
                i += 4;
                continue;
            }
            let Some(close) = (i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '}' && c[k + 1] == '}') else {
                break;
            };
            out.push((
                i,
                close + 2,
                c[i + 2..close].iter().collect::<String>().trim().to_string(),
            ));
            i = close + 2;
            continue;
        }
        i += 1;
    }
    out
}

/// The `shell()` call for a backtick command, when every interpolation is
/// outside single quotes.
fn shell_call(cmd: &str, found: &[(usize, usize, String)]) -> Option<String> {
    let c: Vec<char> = cmd.chars().collect();
    let mut quote: Option<char> = None;
    let mut out = String::new();
    let mut i = 0;
    let mut n = 0;
    while i < c.len() {
        if let Some((_, end, _)) = found.iter().find(|(s, _, _)| *s == i) {
            n += 1;
            match quote {
                None => out += &format!("\"${n}\""),
                Some('"') => out += &format!("${n}"),
                _ => return None,
            }
            i = *end;
            continue;
        }
        let ch = c[i];
        match (quote, ch) {
            (None, '\'' | '"') => quote = Some(ch),
            (Some(q), _) if ch == q => quote = None,
            (Some('"') | None, '\\') if i + 1 < c.len() => {
                out.push(ch);
                out.push(c[i + 1]);
                i += 2;
                continue;
            }
            _ => {}
        }
        out.push(ch);
        i += 1;
    }
    let args: Vec<&str> = found.iter().map(|(_, _, e)| e.as_str()).collect();
    Some(format!("shell({}, {})", just_string(&out), args.join(", ")))
}

fn interpolation_in_backtick(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind != UnitKind::Backtick {
            continue;
        }
        let whole = crate::rules::complexity::whole_backtick(cx, unit);
        for (gi, gl) in command_lines(unit) {
            let found = backtick_interpolations(&gl.text);
            let call = whole
                .as_ref()
                .filter(|w| w.3 == gl.text)
                .and_then(|_| shell_call(&gl.text, &found));
            for (k, (start, end, expr)) in found.iter().enumerate() {
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    *start,
                    end - start,
                    "JS023",
                    format!("`{{{{{expr}}}}}` is not interpolated: just passes backticks to the shell as they are"),
                ) else {
                    continue;
                };
                match (&call, &whole) {
                    (Some(call), Some((line, s, e, _))) => {
                        f.help = Some(format!("use `{call}`, which passes the values as arguments"));
                        // One edit for the whole backtick, on the first finding.
                        if k == 0 {
                            f.fix = vec![replace(*line, *s, *e, call.clone())];
                            f.applicability = crate::diagnostic::Applicability::MaybeIncorrect;
                        }
                    }
                    _ => {
                        f.help = Some(
                            "use `shell('command \"$1\"', value)`, which passes values to the command as arguments"
                                .into(),
                        )
                    }
                }
                out.push(f);
            }
        }
    }
}
