//! Argument validation and flags written in the shell, which `[arg(...)]`
//! does in just.

use super::{conditions, param_of_word};
use crate::engine::{Cx, Finding, Group, Lint};
use crate::justfile::{Param, Recipe};
use crate::rules::util::*;
use crate::script::{Unit, UnitKind};
use crate::shell::*;

pub const MANUAL_ARGUMENT_PATTERN: Lint = Lint {
    code: "JS019",
    name: "manual-argument-pattern",
    group: Group::Complexity,
    summary: "a shell check that an argument matches a pattern, instead of `[arg(..., pattern=...)]`",
    explanation: r#"
**What it does:** flags shell code that rejects a recipe argument unless it
matches a pattern, then exits:

- `case {{env}} in dev|staging|prod) ;; *) echo "bad env"; exit 1;; esac`
- `[[ {{n}} =~ ^[0-9]+$ ]] || exit 1`
- `echo "{{n}}" | grep -Eq '^[0-9]+$' || { echo "not a number"; exit 1; }`

**Why is this bad?** `[arg('env', pattern='dev|staging|prod')]` makes just
check the argument before anything runs, names the parameter and the
pattern in its error, and shows the pattern in `just --usage`.

**Example:**

```just
deploy env:
    case {{env}} in dev|prod) ;; *) echo "unknown env"; exit 1;; esac
    ./deploy.sh {{env}}
```

Use instead:

```just
[arg('env', pattern='dev|prod')]
deploy env:
    ./deploy.sh {{env}}
```

There is no automatic fix; the help shows the attribute. `case` patterns are
translated from globs, and `=~` / `grep -E` patterns are anchored the way
just anchors (`^(?:...)$`). Regular expression dialects differ in corners
(POSIX classes like `[[:digit:]]` work in both; back-references do not).
The error message and exit status become just's.
"#,
    check: manual_argument_pattern,
};

pub const MANUAL_FLAG: Lint = Lint {
    code: "JS020",
    name: "manual-flag",
    group: Group::Complexity,
    summary: "an argument compared with `--flag` in the shell, instead of `[arg(..., long=..., value=...)]`",
    explanation: r#"
**What it does:** flags a test of a recipe parameter against a literal that
looks like an option, such as `[ "{{force}}" = "--force" ]`.

**Why is this bad?** the parameter is really a flag. With
`[arg('force', long='force', value='true')]` (and a default, to make it
optional) just accepts `--force` anywhere in the arguments, lists it in
`just --usage`, and rejects misspellings; the recipe tests the value just
gives it.

**Example:**

```just
clean force='':
    if [ "{{force}}" = "--force" ]; then rm -rf build; else echo "dry run"; fi
```

Use instead:

```just
[arg('force', long='force', value='--force')]
clean force='':
    if [ "{{force}}" = "--force" ]; then rm -rf build; else echo "dry run"; fi
```

There is no automatic fix. With the attribute, the flag can no longer be
passed positionally (`just clean --force` still works; `just clean x`
does not).
"#,
    check: manual_flag,
};

fn recipe_lines(unit: &Unit) -> Vec<(usize, &crate::script::GenLine)> {
    if unit.kind == UnitKind::Linewise {
        command_lines(unit)
    } else {
        source_lines(unit)
    }
}

fn regex_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A `case` pattern as a regular expression: globs translated, quoted parts
/// literal. `None` for patterns with expansions.
fn case_pattern_regex(p: &str) -> Option<String> {
    if p.contains('$') || p.contains('`') || p.contains("{{") {
        return None;
    }
    let chars: Vec<char> = p.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            q @ ('\'' | '"') => {
                let end = (i + 1..chars.len()).find(|&k| chars[k] == q)?;
                out.push_str(&regex_escape(&chars[i + 1..end].iter().collect::<String>()));
                i = end + 1;
                continue;
            }
            '\\' => {
                out.push_str(&regex_escape(&chars.get(i + 1)?.to_string()));
                i += 2;
                continue;
            }
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '[' => {
                let end = (i + 2..chars.len()).find(|&k| chars[k] == ']')?;
                let mut class: String = chars[i + 1..end].iter().collect();
                if let Some(rest) = class.strip_prefix('!') {
                    class = format!("^{rest}");
                }
                out.push('[');
                out.push_str(&class);
                out.push(']');
                i = end + 1;
                continue;
            }
            c => out.push_str(&regex_escape(&c.to_string())),
        }
        i += 1;
    }
    Some(out)
}

/// An `=~` / `grep -E` regex as a pattern just anchors at both ends.
fn anchored(re: &str) -> String {
    let start = re.starts_with('^');
    let end = re.ends_with('$') && !re.ends_with("\\$");
    let core = &re[usize::from(start)..re.len() - usize::from(end)];
    match (start, end) {
        (true, true) => core.to_string(),
        (true, false) => format!("(?:{core}).*"),
        (false, true) => format!(".*(?:{core})"),
        (false, false) => format!(".*(?:{core}).*"),
    }
}

/// Whether an `exit` follows within the next few tokens, before the end of
/// the statement group.
fn exits_soon(toks: &[Tok]) -> bool {
    toks.iter()
        .take(16)
        .take_while(|t| !t.is_op(";;") && t.word() != Some("fi") && t.word() != Some("esac"))
        .any(|t| t.word() == Some("exit"))
}

struct Check<'a> {
    param: &'a Param,
    line: usize,
    col: usize,
    len: usize,
    pattern: String,
}

/// `case W in a|b) ;; ... *) ... exit ...;; esac`
fn case_checks<'a>(cx: &Cx, unit: &Unit, r: &'a Recipe, toks: &[Tok], out: &mut Vec<Check<'a>>) {
    for i in 0..toks.len() {
        let Tok::Word { text, line, col } = &toks[i] else {
            continue;
        };
        if text != "case" || toks.get(i + 2).and_then(Tok::word) != Some("in") {
            continue;
        }
        let Some(Tok::Word {
            text: w,
            line: wl,
            col: wc,
        }) = toks.get(i + 1)
        else {
            continue;
        };
        let Some(param) = param_of_word(cx, unit, r, *wl, *wc, w) else {
            continue;
        };
        let mut alternatives = Vec::new();
        let mut k = i + 3;
        let mut rejects = false;
        loop {
            if toks.get(k).is_some_and(|t| t.is_op("(")) {
                k += 1;
            }
            let mut patterns = Vec::new();
            while let Some(Tok::Word { text, .. }) = toks.get(k) {
                patterns.push(text.clone());
                k += 1;
                if toks.get(k).is_some_and(|t| t.is_op("|")) {
                    k += 1;
                } else {
                    break;
                }
            }
            if patterns.is_empty() || !toks.get(k).is_some_and(|t| t.is_op(")")) {
                break;
            }
            k += 1;
            let body_start = k;
            while k < toks.len() && !toks[k].is_op(";;") && toks[k].word() != Some("esac") {
                k += 1;
            }
            let body = &toks[body_start..k];
            if body.is_empty() {
                let Some(res) = patterns
                    .iter()
                    .map(|p| case_pattern_regex(p))
                    .collect::<Option<Vec<_>>>()
                else {
                    break;
                };
                alternatives.extend(res);
            } else {
                rejects = patterns == ["*"] && body.iter().any(|t| t.word() == Some("exit"));
                break;
            }
            if toks.get(k).is_some_and(|t| t.is_op(";;")) {
                k += 1;
            } else {
                break;
            }
        }
        if rejects && !alternatives.is_empty() {
            out.push(Check {
                param,
                line: *line,
                col: *col,
                len: 4,
                pattern: alternatives.join("|"),
            });
        }
    }
}

/// `[[ W =~ RE ]] || ... exit` and `! [[ W =~ RE ]] ... exit`
fn regex_checks<'a>(cx: &Cx, unit: &Unit, r: &'a Recipe, toks: &[Tok], out: &mut Vec<Check<'a>>) {
    for i in 0..toks.len() {
        let Tok::Word { text, line, col } = &toks[i] else {
            continue;
        };
        if text != "[[" {
            continue;
        }
        let (
            Some(Tok::Word {
                text: w,
                line: wl,
                col: wc,
            }),
            Some("=~"),
            Some(Tok::Word {
                text: re,
                line: rl,
                col: rc,
            }),
            Some("]]"),
        ) = (
            toks.get(i + 1),
            toks.get(i + 2).and_then(Tok::word),
            toks.get(i + 3),
            toks.get(i + 4).and_then(Tok::word),
        )
        else {
            continue;
        };
        let re_src = src_text(cx, unit, *rl, *rc, rc + re.chars().count()).unwrap_or_default();
        // `$` only as the closing anchor; no quotes, expansions or `{{...}}`.
        let body = re.strip_suffix('$').unwrap_or(re);
        if re.contains(['\'', '"', '`']) || body.contains('$') || re_src.contains("{{") {
            continue;
        }
        let negated = i > 0 && toks[i - 1].word() == Some("!");
        let after = &toks[i + 5..];
        let fails = if negated {
            exits_soon(after)
        } else {
            after.first().is_some_and(|t| t.is_op("||")) && exits_soon(after)
        };
        if !fails {
            continue;
        }
        let Some(param) = param_of_word(cx, unit, r, *wl, *wc, w) else {
            continue;
        };
        out.push(Check {
            param,
            line: *line,
            col: *col,
            len: 2,
            pattern: anchored(re),
        });
    }
}

/// `echo W | grep -Eq RE || ... exit` (also `printf '%s' W`, `-qE`, `-E -q`).
fn grep_checks<'a>(cx: &Cx, unit: &Unit, r: &'a Recipe, toks: &[Tok], out: &mut Vec<Check<'a>>) {
    for i in 0..toks.len() {
        let Tok::Word { text, line, col } = &toks[i] else {
            continue;
        };
        if text != "grep" || i < 2 || !toks[i - 1].is_op("|") {
            continue;
        }
        // The value piped in: `echo W` or `printf '%s' W` (or `%s\n`).
        let (w, wl, wc) = match &toks[..i - 1] {
            [.., Tok::Word { text: e, .. }, Tok::Word { text: w, line, col }] if e == "echo" => (w, *line, *col),
            [
                ..,
                Tok::Word { text: p, .. },
                Tok::Word { text: f, .. },
                Tok::Word { text: w, line, col },
            ] if p == "printf" && matches!(literal_word(f).as_deref(), Some("%s" | "%s\\n")) => (w, *line, *col),
            _ => continue,
        };
        let mut flags = String::new();
        let mut k = i + 1;
        while let Some(f) = toks
            .get(k)
            .and_then(Tok::word)
            .filter(|f| f.starts_with('-') && f.len() > 1)
        {
            flags.push_str(&f[1..]);
            k += 1;
        }
        if !(flags.contains('E') && flags.contains('q')) || flags.chars().any(|c| !"Eqsx".contains(c)) {
            continue;
        }
        let Some(re) = toks.get(k).and_then(Tok::word).and_then(literal_word) else {
            continue;
        };
        let after = &toks[k + 1..];
        if !(after.first().is_some_and(|t| t.is_op("||")) && exits_soon(after)) {
            continue;
        }
        let Some(param) = param_of_word(cx, unit, r, wl, wc, w) else {
            continue;
        };
        let pattern = if flags.contains('x') { re } else { anchored(&re) };
        out.push(Check {
            param,
            line: *line,
            col: *col,
            len: 4,
            pattern,
        });
    }
}

fn manual_argument_pattern(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(r) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        let toks = tokens(&recipe_lines(unit));
        let mut checks = Vec::new();
        case_checks(cx, unit, r, &toks, &mut checks);
        regex_checks(cx, unit, r, &toks, &mut checks);
        grep_checks(cx, unit, r, &toks, &mut checks);
        for c in checks {
            let Some(mut f) = finding(
                ui,
                unit,
                c.line,
                c.col,
                c.len,
                "JS019",
                format!("this checks `{}` against a pattern in the shell", c.param.name),
            ) else {
                continue;
            };
            f.help = Some(format!(
                "use `[arg({}, pattern={})]` on the recipe; just rejects other values before anything runs",
                just_string(&c.param.name),
                just_string(&c.pattern)
            ));
            out.push(f);
        }
    }
}

fn is_option_literal(v: &str) -> bool {
    let body = v.strip_prefix("--").or_else(|| v.strip_prefix('-'));
    body.is_some_and(|b| {
        b.starts_with(|c: char| c.is_ascii_alphanumeric()) && b.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) && (v.starts_with("--") || v.chars().count() == 2)
}

fn manual_flag(cx: &Cx, out: &mut Vec<Finding>) {
    // One finding per parameter, across the lines of a recipe.
    let mut seen: Vec<(String, String)> = Vec::new();
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        let Some(r) = unit.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        for cond in conditions(&tokens(&recipe_lines(unit))) {
            let [a, (op, _, _), b] = cond.as_slice() else { continue };
            if !matches!(op.as_str(), "=" | "==" | "!=") {
                continue;
            }
            let (param, (lit, _, _), (w, wl, wc)) = match (literal_word(&a.0), literal_word(&b.0)) {
                (_, Some(v)) if is_option_literal(&v) => (
                    param_of_word(cx, unit, r, a.1, a.2, &a.0),
                    (v, b.1, b.2),
                    (a.0.clone(), a.1, a.2),
                ),
                (Some(v), _) if is_option_literal(&v) => (
                    param_of_word(cx, unit, r, b.1, b.2, &b.0),
                    (v, a.1, a.2),
                    (b.0.clone(), b.1, b.2),
                ),
                _ => continue,
            };
            let Some(param) = param else { continue };
            let key = (r.name.clone(), param.name.clone());
            if seen.contains(&key) || param.variadic.is_some() {
                continue;
            }
            seen.push(key);
            let Some(mut f) = finding(
                ui,
                unit,
                wl,
                wc,
                w.chars().count(),
                "JS020",
                format!("`{}` is compared with `{lit}`: it is used as a flag", param.name),
            ) else {
                continue;
            };
            let option = match lit.strip_prefix("--") {
                Some(long) => format!("long={}", just_string(long)),
                None => format!("short={}", just_string(&lit[1..])),
            };
            let default = if param.default.is_none() {
                format!(", and a default (`{}=''`) to make it optional", param.name)
            } else {
                String::new()
            };
            f.help = Some(format!(
                "make it a flag: `[arg({}, {option}, value={})]`{default}",
                just_string(&param.name),
                just_string(&lit)
            ));
            out.push(f);
        }
    }
}
