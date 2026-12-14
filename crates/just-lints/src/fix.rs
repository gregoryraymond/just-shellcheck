//! Applying suggested fixes (`--fix`).

use crate::diagnostic::{Applicability, Diagnostic, Replacement};

/// Byte offset of a 1-based (line, char column) position.
fn offset(line_starts: &[usize], src: &str, line: usize, col: usize) -> Option<usize> {
    if line == line_starts.len() + 1 && col == 1 {
        return Some(src.len());
    }
    let start = *line_starts.get(line.checked_sub(1)?)?;
    let rest = &src[start..];
    let line_len = rest.find('\n').unwrap_or(rest.len());
    let mut chars = rest[..line_len].char_indices();
    let n = col.checked_sub(1)?;
    match chars.nth(n) {
        Some((i, _)) => Some(start + i),
        None => {
            // Past the last char: clamp to the end of the line (or the newline).
            let count = rest[..line_len].chars().count();
            (n <= count).then_some(start + line_len)
        }
    }
}

/// Apply the fixes of `diags` (all for the same file) to `src`. Fixes that
/// overlap an earlier one are skipped, and `maybe-incorrect` ones unless
/// `unsafe_fixes`. Returns the new text and the number of fixes applied.
pub fn apply(src: &str, diags: &[&Diagnostic], unsafe_fixes: bool) -> (String, usize) {
    // just-shellcheck's own suggestions first: they know about just.
    let mut diags: Vec<&Diagnostic> = diags
        .iter()
        .copied()
        .filter(|d| unsafe_fixes || d.applicability == Applicability::MachineApplicable)
        .collect();
    diags.sort_by_key(|d| d.name.is_none());
    let mut line_starts = vec![0];
    line_starts.extend(src.match_indices('\n').map(|(i, _)| i + 1));

    let resolve = |r: &Replacement| -> Option<(usize, usize, String)> {
        let s = offset(&line_starts, src, r.line, r.column)?;
        let e = offset(&line_starts, src, r.end_line, r.end_column)?;
        (s <= e).then(|| (s, e, r.replacement.clone()))
    };

    let mut taken: Vec<(usize, usize)> = Vec::new();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut applied = 0;
    'diag: for d in &diags {
        if d.fix.is_empty() {
            continue;
        }
        let mut group = Vec::new();
        for r in &d.fix {
            let Some(e) = resolve(r) else { continue 'diag };
            group.push(e);
        }
        for (s, e, _) in &group {
            // Touching edits conflict too: their order would be ambiguous.
            let overlaps = taken.iter().any(|&(ts, te)| *s <= te && *e >= ts);
            if overlaps {
                continue 'diag;
            }
        }
        taken.extend(group.iter().map(|(s, e, _)| (*s, *e)));
        edits.extend(group);
        applied += 1;
    }
    // Apply from the end so earlier offsets stay valid; keep the order of
    // insertions at the same point stable.
    edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    // Keep the file's line endings: fixes are written with `\n`.
    let crlf = src.contains("\r\n");
    let mut out = src.to_string();
    for (s, e, text) in edits {
        if crlf {
            out.replace_range(s..e, &text.replace("\r\n", "\n").replace('\n', "\r\n"));
        } else {
            out.replace_range(s..e, &text);
        }
    }
    (out, applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Applicability;
    use crate::diagnostic::Level;

    fn diag(fix: Vec<Replacement>) -> Diagnostic {
        Diagnostic {
            file: "justfile".into(),
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
            level: Level::Warning,
            code: "SC2086".into(),
            name: None,
            group: None,
            message: String::new(),
            help: None,
            recipe: None,
            fix,
            applicability: Applicability::MachineApplicable,
            suppress: None,
            url: String::new(),
        }
    }

    fn rep(line: usize, column: usize, end_line: usize, end_column: usize, s: &str) -> Replacement {
        Replacement {
            line,
            column,
            end_line,
            end_column,
            replacement: s.into(),
        }
    }

    #[test]
    fn quotes_a_variable() {
        let src = "a:\n    echo $x ä\n";
        let d = diag(vec![rep(2, 10, 2, 10, "\""), rep(2, 12, 2, 12, "\"")]);
        let (out, n) = apply(src, &[&d], false);
        assert_eq!(n, 1);
        assert_eq!(out, "a:\n    echo \"$x\" ä\n");
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let src = "a:\r\n    echo hi\r\n";
        let d = diag(vec![rep(1, 1, 1, 1, "[positional-arguments]\n")]);
        let (out, n) = apply(src, &[&d], false);
        assert_eq!(n, 1);
        assert_eq!(out, "[positional-arguments]\r\na:\r\n    echo hi\r\n");
    }

    #[test]
    fn joins_lines_and_skips_overlaps() {
        let src = "a:\n    cd x\n    make\n";
        let d1 = diag(vec![rep(2, 9, 3, 5, " && ")]);
        let d2 = diag(vec![rep(2, 9, 3, 5, ";")]);
        let (out, n) = apply(src, &[&d1, &d2], false);
        assert_eq!(n, 1);
        assert_eq!(out, "a:\n    cd x && make\n");
    }
}
