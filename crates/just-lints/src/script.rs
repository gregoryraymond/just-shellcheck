//! Turns the shell code found in a justfile into standalone scripts ("units")
//! that shellcheck can analyse. Every generated line remembers which source
//! line and columns it came from.

use crate::justfile::{Directive, Justfile, Recipe, Settings};

/// What a generated line maps back to.
#[derive(Debug, Clone)]
pub struct Origin {
    /// 0-based source line.
    pub line: usize,
    /// `map[i]` is the source column of generated char `i`; it has one extra
    /// entry for the end of the line.
    pub map: Vec<usize>,
    /// Generated char ranges that stand in for `{{...}}` interpolations.
    pub placeholders: Vec<(usize, usize)>,
}

impl Origin {
    pub fn src_col(&self, gen_col: usize) -> usize {
        let i = gen_col.min(self.map.len().saturating_sub(1));
        self.map.get(i).copied().unwrap_or(0)
    }

    pub fn in_placeholder(&self, start: usize, end: usize) -> bool {
        self.placeholders
            .iter()
            .any(|&(ps, pe)| start < pe && end > ps || (start == end && start > ps && start < pe))
    }

    /// True if `col` lies strictly inside an interpolation placeholder.
    pub fn splits_placeholder(&self, col: usize) -> bool {
        self.placeholders.iter().any(|&(ps, pe)| col > ps && col < pe)
    }
}

#[derive(Debug, Clone)]
pub struct GenLine {
    pub text: String,
    pub origin: Option<Origin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    /// One logical line of a linewise recipe; just runs each in its own shell.
    Linewise,
    /// A recipe whose body starts with `#!`.
    Shebang,
    /// A `[script]` recipe.
    Script,
    /// A backtick expression.
    Backtick,
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub kind: UnitKind,
    pub recipe: Option<String>,
    pub shell: String,
    pub lines: Vec<GenLine>,
    /// Source line above which a `# shellcheck disable` comment silences
    /// diagnostics in this unit, keyed by generated line index; filled for
    /// linewise units where it is the first line of the logical line.
    pub command_line: Option<usize>,
    /// Source line where a recipe-wide directive can be inserted.
    pub recipe_directive_line: Option<usize>,
    /// Indentation of the recipe body.
    pub indent: String,
    /// Prefix (`@`) to put before inserted comments so just does not echo them.
    pub comment_prefix: String,
    /// 0-based line of the recipe header.
    pub recipe_line: Option<usize>,
    /// Recipe arguments are available as `$1`, `$@`, ...
    pub positional: bool,
    /// just echoes this (linewise) line before running it.
    pub echoed: bool,
}

/// A recipe or backtick that was skipped, and why.
#[derive(Debug, Clone)]
pub struct Skipped {
    pub what: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Units {
    pub units: Vec<Unit>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Force this shell dialect for every unit.
    pub shell: Option<String>,
    /// Extra `# shellcheck ...` directive lines for every unit (from .shellcheckrc).
    pub rc_directives: Vec<String>,
    /// Variable names that come from the environment (e.g. a .env file).
    pub env_names: Vec<String>,
}

/// Map an interpreter command (`["bash", "-c"]`, `/usr/bin/env -S bash -e`)
/// to a shell dialect shellcheck supports.
pub fn shell_dialect(cmd: &[String]) -> Result<String, String> {
    let mut words = cmd.iter().flat_map(|w| w.split_whitespace());
    let Some(first) = words.next() else {
        return Err("empty interpreter".into());
    };
    let mut prog = basename(first);
    if prog == "env" {
        prog = words
            .find(|w| !w.starts_with('-') && !w.contains('='))
            .map(basename)
            .unwrap_or_default();
    }
    let stem = prog.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    let stem = stem.strip_suffix(".exe").unwrap_or(stem);
    match stem {
        "sh" | "posix" | "ash" | "busybox" => Ok("sh".into()),
        "bash" => Ok("bash".into()),
        "dash" => Ok("dash".into()),
        "ksh" | "mksh" | "pdksh" | "oksh" => Ok("ksh".into()),
        "" => Err("could not determine the interpreter".into()),
        other => Err(format!("`{other}` is not a shell shellcheck supports")),
    }
}

fn basename(s: &str) -> &str {
    s.rsplit(['/', '\\']).next().unwrap_or(s)
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Replace `{{...}}` interpolations with same-length placeholder words and
/// unescape `{{{{`. `src` is a slice of a source line starting at column `off`.
pub fn interpolate(src: &[char], off: usize, line: usize) -> GenLine {
    let mut text = String::new();
    let mut out_chars: Vec<char> = Vec::new();
    let mut map = Vec::new();
    let mut placeholders = Vec::new();
    let starts = |i: usize, p: &str| (i..).zip(p.chars()).all(|(k, c)| src.get(k) == Some(&c));
    let mut i = 0;
    while i < src.len() {
        if starts(i, "{{{{") {
            out_chars.extend(['{', '{']);
            map.extend([off + i, off + i + 1]);
            i += 4;
            continue;
        }
        if starts(i, "{{") {
            // Find the closing braces, skipping string literals inside the expression.
            let mut k = i + 2;
            let mut quote: Option<char> = None;
            let mut end = None;
            while k < src.len() {
                let c = src[k];
                if let Some(q) = quote {
                    if c == '\\' && q == '"' {
                        k += 2;
                        continue;
                    }
                    if c == q {
                        quote = None;
                    }
                } else if c == '"' || c == '\'' || c == '`' {
                    quote = Some(c);
                } else if starts(k, "}}") {
                    end = Some(k + 2);
                    break;
                }
                k += 1;
            }
            if let Some(end) = end {
                let len = end - i;
                let prev_ident = out_chars.last().is_some_and(|&c| is_ident_char(c));
                let word = if prev_ident { ".JUST" } else { "JUST" };
                let start = out_chars.len();
                for (n, c) in word.chars().chain(std::iter::repeat('_')).take(len).enumerate() {
                    out_chars.push(c);
                    map.push(off + i + n);
                }
                placeholders.push((start, out_chars.len()));
                i = end;
                continue;
            }
        }
        out_chars.push(src[i]);
        map.push(off + i);
        i += 1;
    }
    map.push(off + src.len());
    text.extend(out_chars.iter());
    GenLine {
        text,
        origin: Some(Origin {
            line,
            map,
            placeholders,
        }),
    }
}

fn plain(text: impl Into<String>) -> GenLine {
    GenLine {
        text: text.into(),
        origin: None,
    }
}

fn directive_line(d: &Directive) -> GenLine {
    let chars: Vec<char> = d.text.chars().collect();
    let start = chars.iter().position(|&c| c == '#').unwrap_or(0);
    let mut g = interpolate(&chars[start..], d.col + start, d.line);
    if let Some(o) = &mut g.origin {
        o.placeholders.clear();
    }
    g
}

/// Strip the recipe indentation from a body line; returns the remaining chars
/// and the column where they start.
fn dedent(text: &str, indent: &str) -> (Vec<char>, usize) {
    let chars: Vec<char> = text.chars().collect();
    let ind: Vec<char> = indent.chars().collect();
    if chars.starts_with(&ind) {
        (chars[ind.len()..].to_vec(), ind.len())
    } else {
        let n = chars.iter().take_while(|c| c.is_whitespace()).count();
        (chars[n..].to_vec(), n)
    }
}

struct Ctx<'a> {
    jf: &'a Justfile,
    settings: &'a Settings,
    opts: &'a Options,
}

impl Ctx<'_> {
    /// Names of the variables just puts in the environment of `recipe`.
    fn exported(&self, recipe: Option<&Recipe>) -> Vec<String> {
        let mut names: Vec<String> = self.jf.exports.clone();
        if self.settings.export {
            names.extend(self.jf.assignments.iter().cloned());
        }
        if let Some(r) = recipe {
            for p in &r.params {
                if p.exported || self.settings.export {
                    names.push(p.name.clone());
                }
            }
        }
        names.extend(self.opts.env_names.iter().cloned());
        names.retain(|n| !n.is_empty() && n.chars().all(is_ident_char) && !n.starts_with(|c: char| c.is_ascii_digit()));
        names.sort();
        names.dedup();
        names
    }

    fn header(&self, shell: &str, recipe: Option<&Recipe>) -> Vec<GenLine> {
        let mut out = vec![plain(format!("# shellcheck shell={shell}"))];
        out.extend(
            self.opts
                .rc_directives
                .iter()
                .map(|d| plain(format!("# shellcheck {d}"))),
        );
        out.extend(self.jf.directives.iter().map(directive_line));
        if let Some(r) = recipe {
            out.extend(r.directives.iter().map(directive_line));
        }
        out
    }

    fn footer(&self, recipe: Option<&Recipe>) -> Vec<GenLine> {
        // Declared at the end so leading directives stay file-wide.
        let names = self.exported(recipe);
        if names.is_empty() {
            vec![]
        } else {
            vec![plain(format!("export {}", names.join(" ")))]
        }
    }

    fn positional(&self, r: &Recipe) -> bool {
        self.settings.positional_arguments || r.has_attribute("positional-arguments")
    }

    fn linewise_shell(&self) -> Result<String, String> {
        if let Some(s) = &self.opts.shell {
            return Ok(s.clone());
        }
        match &self.settings.shell {
            Some(cmd) => shell_dialect(cmd).map_err(|e| format!("`set shell`: {e}")),
            None => Ok("sh".into()),
        }
    }

    fn recipe_units(&self, r: &Recipe, out: &mut Units) {
        let what = format!("recipe `{}`", r.name);
        if r.body.is_empty() {
            return;
        }
        // Recipes that only run on Windows use `windows-shell`, which is not
        // something shellcheck can check.
        let os: Vec<&str> = r
            .attributes
            .iter()
            .map(|a| a.name.as_str())
            .filter(|n| {
                matches!(
                    *n,
                    "windows"
                        | "linux"
                        | "macos"
                        | "unix"
                        | "openbsd"
                        | "freebsd"
                        | "netbsd"
                        | "dragonfly"
                        | "android"
                        | "ios"
                )
            })
            .collect();
        if !os.is_empty() && os.iter().all(|n| *n == "windows") && self.settings.windows_shell {
            out.skipped.push(Skipped {
                what,
                reason: "Windows-only recipe run with `windows-shell`".into(),
            });
            return;
        }

        let first_idx = r.body.iter().position(|b| !b.text.trim().is_empty());
        let Some(first_idx) = first_idx else { return };
        let indent: String = r.body[first_idx]
            .text
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        let first_text = r.body[first_idx].text.trim_start();
        let quiet_recipe = r.quiet || (self.settings.quiet && !r.has_attribute("no-quiet"));

        if let Some(interpreter) = first_text.strip_prefix("#!") {
            let shebang: Vec<String> = interpreter.split_whitespace().map(String::from).collect();
            let shell = match &self.opts.shell {
                Some(s) => Ok(s.clone()),
                None => shell_dialect(&shebang),
            };
            match shell {
                Ok(shell) => self.script_unit(r, UnitKind::Shebang, shell, &indent, first_idx, out),
                Err(e) => out.skipped.push(Skipped { what, reason: e }),
            }
            return;
        }

        if let Some(attr) = r.attribute("script") {
            let shell = match (&self.opts.shell, attr.args.is_empty()) {
                (Some(s), _) => Ok(s.clone()),
                (None, false) => shell_dialect(&attr.args),
                (None, true) => match &self.settings.script_interpreter {
                    Some(cmd) => shell_dialect(cmd),
                    None => Ok("sh".into()),
                },
            };
            match shell {
                Ok(shell) => self.script_unit(r, UnitKind::Script, shell, &indent, first_idx, out),
                Err(e) => out.skipped.push(Skipped { what, reason: e }),
            }
            return;
        }

        let shell = match self.linewise_shell() {
            Ok(s) => s,
            Err(e) => {
                out.skipped.push(Skipped { what, reason: e });
                return;
            }
        };
        self.linewise_units(r, shell, &indent, quiet_recipe, out);
    }

    fn script_unit(&self, r: &Recipe, kind: UnitKind, shell: String, indent: &str, first_idx: usize, out: &mut Units) {
        let mut lines = Vec::new();
        let mut body = r.body[first_idx..].iter();
        let mut directive_insert = r.body[first_idx].line;
        if kind == UnitKind::Shebang {
            let b = body.next().unwrap();
            let (chars, off) = dedent(&b.text, indent);
            lines.push(interpolate(&chars, off, b.line));
            directive_insert = b.line + 1;
        }
        lines.extend(self.header(&shell, Some(r)));
        for b in body {
            let (chars, off) = dedent(&b.text, indent);
            lines.push(interpolate(&chars, off, b.line));
        }
        lines.extend(self.footer(Some(r)));
        out.units.push(Unit {
            kind,
            recipe: Some(r.name.clone()),
            shell,
            lines,
            command_line: None,
            recipe_directive_line: Some(directive_insert),
            indent: indent.to_string(),
            comment_prefix: String::new(),
            recipe_line: Some(r.line),
            positional: self.positional(r),
            echoed: false,
        });
    }

    fn linewise_units(&self, r: &Recipe, shell: String, indent: &str, quiet: bool, out: &mut Units) {
        let first_line = r.body.iter().find(|b| !b.text.trim().is_empty()).map(|b| b.line);
        let prefix = if quiet { "" } else { "@" };
        let mut recipe_directives: Vec<GenLine> = Vec::new();
        let mut pending: Vec<GenLine> = Vec::new();
        let mut seen_command = false;
        let mut i = 0;
        let body = &r.body;
        while i < body.len() {
            let b = &body[i];
            if b.text.trim().is_empty() {
                i += 1;
                continue;
            }
            let (chars, mut off) = dedent(&b.text, indent);
            // Strip the `@` (quiet) and `-` (ignore errors) line prefixes.
            let mut k = 0;
            while k < chars.len() && (chars[k] == '@' || chars[k] == '-') && k < 2 {
                k += 1;
            }
            let line_at = chars[..k].contains(&'@');
            let rest = &chars[k..];
            off += k;
            if rest.first() == Some(&'#') {
                let s: String = rest.iter().collect();
                if crate::justfile::is_directive_comment(&s) {
                    let mut g = interpolate(rest, off, b.line);
                    if let Some(o) = &mut g.origin {
                        o.placeholders.clear();
                    }
                    if seen_command {
                        pending.push(g);
                    } else {
                        recipe_directives.push(g);
                    }
                }
                i += 1;
                continue;
            }
            seen_command = true;
            let start_line = b.line;
            let mut cmd = vec![interpolate(rest, off, b.line)];
            let mut continued = b.text.ends_with('\\');
            i += 1;
            while continued && i < body.len() {
                let c = &body[i];
                let (chars, off) = dedent(&c.text, indent);
                cmd.push(interpolate(&chars, off, c.line));
                continued = c.text.ends_with('\\');
                i += 1;
            }
            let mut lines = self.header(&shell, Some(r));
            lines.extend(recipe_directives.iter().cloned());
            lines.append(&mut pending);
            lines.extend(cmd);
            lines.extend(self.footer(Some(r)));
            out.units.push(Unit {
                kind: UnitKind::Linewise,
                recipe: Some(r.name.clone()),
                shell: shell.clone(),
                lines,
                command_line: Some(start_line),
                recipe_directive_line: first_line,
                indent: indent.to_string(),
                comment_prefix: prefix.to_string(),
                recipe_line: Some(r.line),
                positional: self.positional(r),
                echoed: quiet == line_at,
            });
        }
    }

    fn backtick_units(&self, out: &mut Units) {
        let shell = match self.linewise_shell() {
            Ok(s) => s,
            Err(e) => {
                if !self.jf.backticks.is_empty() {
                    out.skipped.push(Skipped {
                        what: "backtick expressions".into(),
                        reason: e,
                    });
                }
                return;
            }
        };
        for bt in &self.jf.backticks {
            let mut lines = self.header(&shell, None);
            for f in &bt.fragments {
                let chars: Vec<char> = f.text.chars().collect();
                let mut g = interpolate(&chars, f.col, f.line);
                // Backticks are not interpolated by just; undo placeholders.
                g.text = f.text.clone();
                if let Some(o) = &mut g.origin {
                    o.map = (0..=chars.len()).map(|n| f.col + n).collect();
                    o.placeholders.clear();
                }
                lines.push(g);
            }
            lines.extend(self.footer(None));
            let first = bt.fragments.first().map(|f| f.line);
            out.units.push(Unit {
                kind: UnitKind::Backtick,
                recipe: None,
                shell: shell.clone(),
                lines,
                command_line: first,
                recipe_directive_line: None,
                indent: String::new(),
                comment_prefix: String::new(),
                recipe_line: None,
                positional: false,
                echoed: false,
            });
        }
    }
}

/// Build every unit for one justfile, using `settings` (which may include
/// settings merged from imports).
pub fn units(jf: &Justfile, settings: &Settings, opts: &Options) -> Units {
    let ctx = Ctx { jf, settings, opts };
    let mut out = Units::default();
    for r in &jf.recipes {
        ctx.recipe_units(r, &mut out);
    }
    ctx.backtick_units(&mut out);
    out
}

impl Unit {
    pub fn render(&self) -> String {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&l.text);
            s.push('\n');
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::justfile::parse;

    #[test]
    fn dialects() {
        let v = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(shell_dialect(&v("bash -uc")).unwrap(), "bash");
        assert_eq!(shell_dialect(&v("/usr/bin/env -S bash -eu")).unwrap(), "bash");
        assert_eq!(shell_dialect(&v("/bin/sh")).unwrap(), "sh");
        assert!(shell_dialect(&v("/usr/bin/env python3")).is_err());
        assert!(shell_dialect(&v("zsh -c")).is_err());
    }

    #[test]
    fn interpolation_placeholders_keep_columns() {
        let chars: Vec<char> = "echo {{name}} $x {{{{lit".chars().collect();
        let g = interpolate(&chars, 4, 0);
        assert_eq!(g.text, "echo JUST____ $x {{lit");
        let o = g.origin.unwrap();
        // `$x` is at generated column 14 and source column 4 + 14.
        assert_eq!(o.src_col(14), 18);
        // `lit` after the unescaped braces.
        assert_eq!(o.src_col(19), 4 + 21);
        assert_eq!(o.placeholders, vec![(5, 13)]);
    }

    #[test]
    fn placeholder_after_identifier() {
        let chars: Vec<char> = "$foo{{x}}".chars().collect();
        let g = interpolate(&chars, 0, 0);
        assert_eq!(g.text, "$foo.JUST");
    }

    #[test]
    fn linewise_units_split_per_line() {
        let src = "set shell := ['bash', '-c']\nexport A := 'x'\nfoo $p:\n    @echo $p \\\n      more\n    # shellcheck disable=SC2086\n    -echo $q\n";
        let jf = parse("justfile", src);
        let u = units(&jf, &jf.settings, &Options::default());
        assert_eq!(u.units.len(), 2);
        let first = u.units[0].render();
        assert_eq!(first, "# shellcheck shell=bash\necho $p \\\n  more\nexport A p\n");
        let second = u.units[1].render();
        assert!(second.contains("# shellcheck disable=SC2086\necho $q\n"), "{second}");
        assert_eq!(u.units[1].command_line, Some(6));
    }

    #[test]
    fn shebang_and_script_recipes() {
        let src = "a:\n  #!/usr/bin/env bash\n  set -eu\n  echo {{x}}\n\n[script('sh')]\nb:\n  echo hi\n\nc:\n  #!/usr/bin/env python3\n  print(1)\n";
        let jf = parse("justfile", src);
        let u = units(&jf, &jf.settings, &Options::default());
        assert_eq!(u.units.len(), 2);
        assert_eq!(u.units[0].kind, UnitKind::Shebang);
        assert_eq!(
            u.units[0].render(),
            "#!/usr/bin/env bash\n# shellcheck shell=bash\nset -eu\necho JUST_\n"
        );
        assert_eq!(u.units[1].kind, UnitKind::Script);
        assert_eq!(u.units[1].shell, "sh");
        assert_eq!(u.skipped.len(), 1);
    }
}
