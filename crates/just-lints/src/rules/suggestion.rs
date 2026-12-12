//! Suggestions about the justfile as a whole, not about one recipe's code.

use super::util::*;
use crate::diagnostic::Applicability;
use crate::engine::{Cx, Finding, Group, Lint};

pub const MISSING_LINT_RECIPE: Lint = Lint {
    code: "JS024",
    name: "missing-lint-recipe",
    group: Group::Suggestion,
    summary: "the justfile has no recipe that runs just-shellcheck",
    explanation: r#"
**What it does:** reports a justfile (`justfile` or `.justfile`) whose
recipes never run `just-shellcheck`.

Suggestions are shown as info and do not make the command fail (its exit
status only counts other diagnostics), and `--deny all` leaves them alone.

**Why?** just has no plugin system, so nothing reminds people that the
justfile can be linted. A recipe does: it shows up in `just --list`, CI can
run it, and people who have not installed just-shellcheck see it too.

**Example:**

```just
build:
    cargo build
```

Use instead:

```just
build:
    cargo build

# Lint this justfile's recipes with just-shellcheck
lint-justfile:
    just-shellcheck '{{justfile()}}'
```

**Fix:** appends the recipe above (named `shellcheck-justfile` if
`lint-justfile` is taken). The default recipe does not change, since the new
one goes at the end. Like every suggestion it is applied only when picked on
its own (the editor's quick fix): `--fix` and "fix all" leave it out. It is
machine-applicable, unless the justfile imports other files, which could
already define the name.

Not reported for imported files and modules, for justfiles with no recipes,
or when an imported file runs just-shellcheck (the CLI checks the whole
import tree). To opt out, put `# just-shellcheck: allow(missing-lint-recipe)`
at the top of the justfile.
"#,
    check: missing_lint_recipe,
};

/// Whether a recipe body line runs just-shellcheck (comments do not count).
pub(crate) fn runs_just_shellcheck(text: &str) -> bool {
    let t = text.trim_start().trim_start_matches(['@', '-']);
    if t.starts_with('#') && !t.starts_with("#!") {
        return false;
    }
    // The command itself, not a longer name (`just-shellcheck-build`).
    let word_char = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    t.match_indices("just-shellcheck").any(|(i, m)| {
        let before = t[..i].chars().next_back();
        let after = t[i + m.len()..].chars().next();
        !before.is_some_and(|c| word_char(c) && c != '/') && !after.is_some_and(word_char)
    })
}

fn missing_lint_recipe(cx: &Cx, out: &mut Vec<Finding>) {
    let jf = cx.justfile;
    let name = cx
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(name.as_str(), "justfile" | ".justfile") {
        return;
    }
    let Some(first) = jf.recipes.first() else { return };
    if crate::runs_just_shellcheck(jf) {
        return;
    }
    let mut f = Finding {
        lint: "JS024",
        line: first.line,
        column: 0,
        end_line: first.line,
        end_column: first.name.chars().count() + usize::from(first.quiet),
        message: "this justfile has no recipe that runs just-shellcheck".into(),
        help: None,
        fix: vec![],
        applicability: Applicability::MachineApplicable,
        recipe: None,
        unit: None,
    };
    let taken = |n: &str| jf.recipes.iter().any(|r| r.name == n);
    let Some(recipe) = ["lint-justfile", "shellcheck-justfile"].into_iter().find(|n| !taken(n)) else {
        f.help = Some("add a recipe that runs `just-shellcheck '{{justfile()}}'`".into());
        out.push(f);
        return;
    };
    f.help = Some(format!(
        "add a `{recipe}` recipe that runs `just-shellcheck '{{{{justfile()}}}}'`, so it shows up in `just --list`"
    ));
    let src = &jf.source;
    // The very end of the file: the last line, after its last character.
    let last = src.matches('\n').count();
    let end_col = src.rsplit('\n').next().unwrap_or("").chars().count();
    let lead = if src.ends_with('\n') { "\n" } else { "\n\n" };
    let text = format!(
        "{lead}# Lint this justfile's recipes with just-shellcheck\n{recipe}:\n    just-shellcheck '{{{{justfile()}}}}'\n"
    );
    f.fix = vec![insert(last, end_col, text)];
    if !jf.imports.is_empty() {
        f.applicability = Applicability::MaybeIncorrect;
    }
    out.push(f);
}
