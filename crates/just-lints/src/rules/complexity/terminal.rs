//! Terminal styling written as escape sequences, which just has constants
//! and `style()` for.

use crate::engine::{Cx, Finding, Group, Lint};
use crate::rules::util::*;
use crate::script::UnitKind;
use crate::shell::*;

pub const MANUAL_ANSI_COLOR: Lint = Lint {
    code: "JS022",
    name: "manual-ansi-color",
    group: Group::Complexity,
    summary: "ANSI escape codes or `tput` for colors instead of just's style constants",
    explanation: r#"
**What it does:** flags ANSI escape sequences written out in recipes
(`\033[31m`, `\e[1;32m`, `\x1b[0m`) and `$(tput setaf 1)`, `$(tput bold)`,
`$(tput sgr0)`.

**Why is this bad?** just has constants for them (`RED`, `BOLD`, `NORMAL`,
...) and `style()` for the rest (`style('dim')`, `style('208')`,
`style('bg:#ff8000')`), which are easier to read than numbers and do not
depend on how `echo` treats backslashes in the shell at hand. A combined
code such as `\033[1;32m` becomes `{{BOLD + GREEN}}`, which prints one
escape per style; the result looks the same.

**Example:**

```just
done:
    @printf '\033[1;32mdone\033[0m\n'
```

Use instead:

```just
done:
    @echo '{{BOLD + GREEN}}done{{NORMAL}}'
```

There is no automatic fix: whether the original escape is interpreted
depends on the command (`printf` formats and `echo -e` interpret it, `echo`
in bash does not), so the help shows the constants to use. Bright colors
(`\033[91m`) have no exact equivalent and get general help.
"#,
    check: manual_ansi_color,
};

/// The just expression for SGR parameters (`1;31`), if every code has a
/// constant or a `style()` name that prints exactly that code.
fn sgr_constants(params: &str) -> Option<String> {
    const COLORS: [&str; 8] = ["BLACK", "RED", "GREEN", "YELLOW", "BLUE", "MAGENTA", "CYAN", "WHITE"];
    let codes: Vec<u8> = params
        .split(';')
        .map(|p| if p.is_empty() { Some(0) } else { p.parse().ok() })
        .collect::<Option<_>>()?;
    let mut terms = Vec::new();
    let mut i = 0;
    while i < codes.len() {
        let term = match codes[i] {
            0 => "NORMAL".to_string(),
            1 => "BOLD".into(),
            2 => "style('dim')".into(),
            3 => "ITALIC".into(),
            4 => "UNDERLINE".into(),
            5 => "style('blink')".into(),
            7 => "INVERT".into(),
            8 => "HIDE".into(),
            9 => "STRIKETHROUGH".into(),
            n @ 30..=37 => COLORS[usize::from(n - 30)].into(),
            n @ 40..=47 => format!("BG_{}", COLORS[usize::from(n - 40)]),
            n @ (38 | 48) => {
                let bg = if n == 48 { "bg:" } else { "" };
                match codes.get(i + 1..)? {
                    [5, c, ..] => {
                        i += 2;
                        format!("style('{bg}{c}')")
                    }
                    [2, r, g, b, ..] => {
                        i += 4;
                        format!("style('{bg}#{r:02x}{g:02x}{b:02x}')")
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        terms.push(term);
        i += 1;
    }
    Some(terms.join(" + "))
}

/// Escape sequences in shell text: (start, end, SGR parameters).
fn escapes(text: &str) -> Vec<(usize, usize, String)> {
    const INTRODUCERS: [&str; 6] = ["\\033[", "\\e[", "\\E[", "\\x1b[", "\\x1B[", "\\u001b["];
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        if let Some(intro) = INTRODUCERS.iter().find(|p| rest.starts_with(*p)) {
            let p_start = i + intro.chars().count();
            let p_end = (p_start..chars.len()).find(|&k| !(chars[k].is_ascii_digit() || chars[k] == ';'));
            if let Some(p_end) = p_end.filter(|&k| chars[k] == 'm') {
                out.push((i, p_end + 1, chars[p_start..p_end].iter().collect()));
                i = p_end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn tput_constant(words: &[String]) -> Option<String> {
    const COLORS: [&str; 8] = ["BLACK", "RED", "GREEN", "YELLOW", "BLUE", "MAGENTA", "CYAN", "WHITE"];
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    Some(match w.as_slice() {
        ["tput", "sgr0"] => "NORMAL".into(),
        ["tput", "bold"] => "BOLD".into(),
        ["tput", "smul"] => "UNDERLINE".into(),
        ["tput", "rev"] => "INVERT".into(),
        ["tput", "sitm"] => "ITALIC".into(),
        ["tput", "setaf", n] => COLORS.get(n.parse::<usize>().ok()?)?.to_string(),
        ["tput", "setab", n] => format!("BG_{}", COLORS.get(n.parse::<usize>().ok()?)?),
        _ => return None,
    })
}

fn manual_ansi_color(cx: &Cx, out: &mut Vec<Finding>) {
    for (ui, unit) in cx.units.iter().enumerate() {
        if unit.kind == UnitKind::Backtick {
            continue;
        }
        for (gi, gl) in source_lines(unit) {
            let text = gl.text.as_str();
            // Not in comments.
            let code_end = expansions_comment_start(text);
            let mut found: Vec<(usize, usize, Option<String>)> = escapes(text)
                .into_iter()
                .filter(|(s, _, _)| *s < code_end)
                .map(|(s, e, p)| (s, e, sgr_constants(&p)))
                .collect();
            for e in expansions(text) {
                if let Expansion::Command { start, end, inner, .. } = e {
                    if let Some(c) = simple_words(inner.trim()).as_deref().and_then(tput_constant) {
                        found.push((start, end, Some(c)));
                    }
                }
            }
            for (start, end, constants) in found {
                let shown = src_text(cx, unit, gi, start, end).unwrap_or_default();
                let Some(mut f) = finding(
                    ui,
                    unit,
                    gi,
                    start,
                    end - start,
                    "JS022",
                    format!("`{shown}` is a terminal style code"),
                ) else {
                    continue;
                };
                f.help = Some(match constants {
                    Some(c) => format!("use `{{{{{c}}}}}`; just has constants for terminal styles"),
                    None => {
                        "use just's `style()` function or its style constants (`RED`, `BOLD`, `NORMAL`, ...)".into()
                    }
                });
                out.push(f);
            }
        }
    }
}

/// Where a shell comment starts on the line (or its length).
fn expansions_comment_start(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut quote: Option<char> = None;
    for (i, &c) in chars.iter().enumerate() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '#') if i == 0 || chars[i - 1].is_whitespace() => return i,
            _ => {}
        }
    }
    chars.len()
}
