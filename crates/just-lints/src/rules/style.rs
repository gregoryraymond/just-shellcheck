//! Style: code that works but reads or behaves untidily.

use super::util::*;
use crate::diagnostic::Replacement;
use crate::engine::{Cx, Finding, Group, Lint};
use crate::script::UnitKind;
use crate::shell::*;

pub const NOISY_ECHO: Lint = Lint {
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
};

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
