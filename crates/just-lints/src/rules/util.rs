//! Helpers shared by the rules.

use crate::diagnostic::Replacement;
use crate::engine::{Cx, Finding};
use crate::script::{GenLine, Unit, UnitKind};

/// The command lines of a linewise or backtick unit (no header, no directives),
/// with their indices in `unit.lines`.
pub(crate) fn command_lines(unit: &Unit) -> Vec<(usize, &GenLine)> {
    let Some(first) = unit.command_line else { return vec![] };
    unit.lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.origin.as_ref().is_some_and(|o| o.line >= first))
        .collect()
}

/// Lines that came from the justfile (the body of a script unit).
pub(crate) fn source_lines(unit: &Unit) -> Vec<(usize, &GenLine)> {
    unit.lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.origin.is_some() && !l.text.trim_start().starts_with("# shellcheck"))
        .collect()
}

/// Build a finding for generated chars `col..col+len` of `unit.lines[gen_line]`.
pub(crate) fn finding(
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
        applicability: Default::default(),
        recipe: unit.recipe.clone(),
        unit: Some(unit_idx),
    })
}

pub(crate) fn insert(line: usize, column: usize, text: impl Into<String>) -> Replacement {
    Replacement {
        line,
        column,
        end_line: line,
        end_column: column,
        replacement: text.into(),
    }
}

/// Index of the next linewise unit of the same recipe.
pub(crate) fn next_in_recipe(cx: &Cx, i: usize) -> Option<usize> {
    let u = &cx.units[i];
    let n = cx.units.get(i + 1)?;
    (n.kind == UnitKind::Linewise && n.recipe == u.recipe).then_some(i + 1)
}

/// Source text (as written in the justfile) of generated chars `start..end`
/// on `unit.lines[gen_line]`.
pub(crate) fn src_text(cx: &Cx, unit: &Unit, gen_line: usize, start: usize, end: usize) -> Option<String> {
    let o = unit.lines.get(gen_line)?.origin.as_ref()?;
    let (s, e) = (o.src_col(start), o.src_col(end));
    let chars = cx.chars(o.line);
    Some(chars.get(s..e)?.iter().collect())
}

/// If generated chars `start..end` are exactly one `{{expr}}` interpolation
/// (optionally in shell quotes), the expression.
pub(crate) fn interpolation(cx: &Cx, unit: &Unit, gen_line: usize, start: usize, end: usize) -> Option<String> {
    let o = unit.lines.get(gen_line)?.origin.as_ref()?;
    let text: Vec<char> = unit.lines[gen_line].text.chars().collect();
    let (mut s, mut e) = (start, end);
    if e >= s + 2 && matches!(text.get(s), Some('"' | '\'')) && text.get(e - 1) == text.get(s) {
        s += 1;
        e -= 1;
    }
    o.placeholders.iter().find(|&&(ps, pe)| ps == s && pe == e)?;
    let src = src_text(cx, unit, gen_line, s, e)?;
    Some(src.strip_prefix("{{")?.strip_suffix("}}")?.trim().to_string())
}

/// Whether the shell code of `unit` assigns `name` itself.
pub(crate) fn assigns(unit: &Unit, name: &str) -> bool {
    unit.lines.iter().filter(|l| l.origin.is_some()).any(|l| {
        let t = l.text.as_str();
        t.contains(&format!("{name}=")) || t.contains(&format!("read {name}")) || t.contains(&format!("for {name} "))
    })
}

/// Replace source chars `start..end` on `line` (0-based).
pub(crate) fn replace(line: usize, start: usize, end: usize, text: impl Into<String>) -> Replacement {
    Replacement {
        line,
        column: start,
        end_line: line,
        end_column: end,
        replacement: text.into(),
    }
}

/// Replace generated chars `start..end` of `unit.lines[gen_line]`.
pub(crate) fn replace_gen(
    unit: &Unit,
    gen_line: usize,
    start: usize,
    end: usize,
    text: impl Into<String>,
) -> Option<Replacement> {
    let o = unit.lines.get(gen_line)?.origin.as_ref()?;
    if o.splits_placeholder(start) || o.splits_placeholder(end) {
        return None;
    }
    Some(replace(o.line, o.src_col(start), o.src_col(end), text))
}

/// Delete source line `line` (0-based) entirely.
pub(crate) fn delete_line(line: usize) -> Replacement {
    Replacement {
        line,
        column: 0,
        end_line: line + 1,
        end_column: 0,
        replacement: String::new(),
    }
}

/// The recipes' linewise units, by recipe name, in order.
pub(crate) fn linewise_by_recipe<'a>(cx: &Cx<'a>) -> Vec<(&'a crate::justfile::Recipe, Vec<usize>)> {
    let mut out: Vec<(&crate::justfile::Recipe, Vec<usize>)> = Vec::new();
    for (i, u) in cx.units.iter().enumerate() {
        if u.kind != UnitKind::Linewise {
            continue;
        }
        let Some(r) = u.recipe.as_deref().and_then(|n| cx.recipe(n)) else {
            continue;
        };
        match out.last_mut() {
            Some((last, v)) if last.name == r.name => v.push(i),
            _ => out.push((r, vec![i])),
        }
    }
    out
}

/// Whether the recipe runs somewhere other than the justfile's directory.
pub(crate) fn changes_directory(cx: &Cx, r: &crate::justfile::Recipe) -> bool {
    r.has_attribute("working-directory") || r.has_attribute("no-cd") || cx.settings.working_directory.is_some()
}
