//! A small, position-preserving justfile parser.
//!
//! This is *not* a full implementation of the `just` grammar. It extracts just
//! enough structure to find every piece of shell code a justfile contains
//! (recipe bodies and backtick expressions), together with the settings that
//! decide which shell runs them. Every fragment keeps its exact line and column
//! in the source file, so shellcheck diagnostics can be mapped back.
//!
//! Lines and columns are 0-based character indices internally.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// `set shell := [...]`
    pub shell: Option<Vec<String>>,
    /// `set script-interpreter := [...]`
    pub script_interpreter: Option<Vec<String>>,
    pub positional_arguments: bool,
    pub export: bool,
    pub quiet: bool,
    pub dotenv_load: bool,
    pub dotenv_filename: Option<String>,
    pub dotenv_path: Option<String>,
    pub working_directory: Option<String>,
    pub windows_shell: bool,
}

impl Settings {
    /// Overlay settings from `other` (an imported file) onto `self`.
    pub fn merge(&mut self, other: &Settings) {
        if self.shell.is_none() {
            self.shell.clone_from(&other.shell);
        }
        if self.script_interpreter.is_none() {
            self.script_interpreter.clone_from(&other.script_interpreter);
        }
        if self.dotenv_filename.is_none() {
            self.dotenv_filename.clone_from(&other.dotenv_filename);
        }
        if self.dotenv_path.is_none() {
            self.dotenv_path.clone_from(&other.dotenv_path);
        }
        if self.working_directory.is_none() {
            self.working_directory.clone_from(&other.working_directory);
        }
        self.positional_arguments |= other.positional_arguments;
        self.export |= other.export;
        self.quiet |= other.quiet;
        self.dotenv_load |= other.dotenv_load;
        self.windows_shell |= other.windows_shell;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    /// Declared with `$`: passed to the shell as an environment variable.
    pub exported: bool,
    /// `*` (zero or more) or `+` (one or more) for variadic parameters.
    pub variadic: Option<char>,
    /// The default value's source text (`"release"`), if any.
    pub default: Option<String>,
    /// Where the parameter is, when the recipe header is on one line.
    pub span: Option<ParamSpan>,
}

/// Columns (0-based, in characters) of a parameter on the header line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamSpan {
    /// First character, including any `$`, `*` or `+`.
    pub start: usize,
    /// Just after the name.
    pub name_end: usize,
    /// Just after the default value (or the name).
    pub end: usize,
}

/// A raw source line belonging to a recipe body.
#[derive(Debug, Clone)]
pub struct BodyLine {
    pub line: usize,
    pub text: String,
}

/// A comment line in the justfile that holds a `# shellcheck ...` directive.
#[derive(Debug, Clone)]
pub struct Directive {
    pub line: usize,
    /// Column where the `#` starts.
    pub col: usize,
    /// The comment text, starting at `#`.
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Recipe {
    pub name: String,
    pub line: usize,
    /// `@name:`: the recipe's lines are not echoed.
    pub quiet: bool,
    pub attributes: Vec<Attribute>,
    pub params: Vec<Param>,
    /// `# shellcheck ...` comments directly above the recipe header.
    pub directives: Vec<Directive>,
    /// Line and column of the `:` that ends the parameters.
    pub colon: (usize, usize),
    /// Last line of the header (dependencies can continue it).
    pub header_end_line: usize,
    pub body: Vec<BodyLine>,
}

impl Recipe {
    pub fn attribute(&self, name: &str) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.name == name)
    }
    pub fn has_attribute(&self, name: &str) -> bool {
        self.attribute(name).is_some()
    }
}

/// A piece of a backtick expression on one source line.
#[derive(Debug, Clone)]
pub struct Fragment {
    pub line: usize,
    pub col: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Backtick {
    pub fragments: Vec<Fragment>,
}

#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    pub optional: bool,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub name: String,
    pub path: Option<String>,
    pub optional: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Justfile {
    pub path: PathBuf,
    pub source: String,
    pub settings: Settings,
    pub recipes: Vec<Recipe>,
    /// Names of variables exported with `export name := ...`.
    pub exports: Vec<String>,
    /// Names of every variable assignment (exported when `set export`).
    pub assignments: Vec<String>,
    /// Variables assigned a single string literal, with its value.
    pub literals: std::collections::HashMap<String, String>,
    pub backticks: Vec<Backtick>,
    pub imports: Vec<Import>,
    pub modules: Vec<Module>,
    /// Top-level `# shellcheck ...` comments that are not attached to a recipe.
    /// They apply to every recipe in the file.
    pub directives: Vec<Directive>,
}

impl Justfile {
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }
}

pub fn is_directive_comment(text: &str) -> bool {
    let t = text.trim_start();
    let Some(rest) = t.strip_prefix('#') else {
        return false;
    };
    let rest = rest.trim_start();
    rest.starts_with("shellcheck ") || rest.starts_with("shellcheck\t") || rest.starts_with("just-shellcheck:")
}

/// Parse a `# just-shellcheck: allow(a, b) deny(c)` comment into
/// `(level, lint)` pairs.
pub fn lint_attributes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let t = text.trim_start().trim_start_matches(['@', '-']).trim_start();
    let Some(rest) = t.strip_prefix('#') else { return out };
    let Some(rest) = rest.trim_start().strip_prefix("just-shellcheck:") else {
        return out;
    };
    let mut rest = rest.trim();
    while let Some(open) = rest.find('(') {
        let level = rest[..open].trim().trim_start_matches(',').trim().to_string();
        let Some(close) = rest[open..].find(')') else { break };
        for name in rest[open + 1..open + close].split(',') {
            let name = name.trim();
            if !name.is_empty() {
                out.push((level.clone(), name.to_string()));
            }
        }
        rest = &rest[open + close + 1..];
    }
    out
}

/// Backticks inside the `{{...}}` interpolations of a recipe line.
fn interpolation_backticks(chars: &[char], line: usize) -> Vec<Backtick> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '{' && chars[i + 1] == '{' {
            // `{{{{` is an escaped `{{`.
            if chars.get(i + 2) == Some(&'{') && chars.get(i + 3) == Some(&'{') {
                i += 4;
                continue;
            }
            let mut k = i + 2;
            let mut quote: Option<char> = None;
            while k < chars.len() {
                let c = chars[k];
                match quote {
                    Some(q) if c == q => quote = None,
                    Some('"') if c == '\\' => k += 1,
                    Some(_) => {}
                    None if c == '\'' || c == '"' => quote = Some(c),
                    None if c == '`' => {
                        let Some(end) = (k + 1..chars.len()).find(|&e| chars[e] == '`') else {
                            return out;
                        };
                        // Not a ```...``` block (those span lines).
                        if end > k + 1 {
                            out.push(Backtick {
                                fragments: vec![Fragment {
                                    line,
                                    col: k + 1,
                                    text: chars[k + 1..end].iter().collect(),
                                }],
                            });
                        }
                        k = end;
                    }
                    None if c == '}' && chars.get(k + 1) == Some(&'}') => break,
                    None => {}
                }
                k += 1;
            }
            i = k + 2;
            continue;
        }
        i += 1;
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Results of scanning a (possibly multi-line) top-level expression.
#[derive(Debug, Default)]
struct Scan {
    /// Index of the last line that belongs to the item.
    end_line: usize,
    /// Position of the recipe-header colon, if requested and found.
    colon: Option<(usize, usize)>,
    strings: Vec<String>,
    backticks: Vec<Backtick>,
}

struct Scanner<'a> {
    lines: &'a [Vec<char>],
}

impl Scanner<'_> {
    fn at(&self, line: usize, col: usize) -> Option<char> {
        self.lines.get(line).and_then(|l| l.get(col)).copied()
    }

    fn starts_with(&self, line: usize, col: usize, pat: &str) -> bool {
        let Some(l) = self.lines.get(line) else {
            return false;
        };
        (col..).zip(pat.chars()).all(|(i, p)| l.get(i) == Some(&p))
    }

    /// Scan from (line, col) to the end of the item: the end of the line on
    /// which every bracket is closed and no string or backtick is open.
    fn scan(&self, mut line: usize, mut col: usize, want_colon: bool) -> Scan {
        let mut out = Scan::default();
        let mut depth: i32 = 0;
        loop {
            let Some(chars) = self.lines.get(line) else {
                out.end_line = line.saturating_sub(1);
                return out;
            };
            if col >= chars.len() {
                if depth <= 0 || line + 1 >= self.lines.len() {
                    out.end_line = line;
                    return out;
                }
                line += 1;
                col = 0;
                continue;
            }
            let c = chars[col];
            match c {
                '#' => {
                    col = chars.len();
                }
                // A line continuation (`a: \` then `  b`).
                '\\' if col + 1 == chars.len() && line + 1 < self.lines.len() => {
                    line += 1;
                    col = 0;
                    continue;
                }
                '"' | '\'' if self.starts_with(line, col, &c.to_string().repeat(3)) => {
                    let delim = c.to_string().repeat(3);
                    let (l, cc, s) = self.triple(line, col + 3, &delim, c == '"');
                    out.strings.push(s);
                    line = l;
                    col = cc;
                }
                '"' | '\'' => {
                    let mut s = String::new();
                    let mut i = col + 1;
                    while i < chars.len() && chars[i] != c {
                        if c == '"' && chars[i] == '\\' && i + 1 < chars.len() {
                            s.push(unescape(chars[i + 1]));
                            i += 2;
                            continue;
                        }
                        s.push(chars[i]);
                        i += 1;
                    }
                    out.strings.push(s);
                    col = i + 1;
                }
                '`' if self.starts_with(line, col, "```") => {
                    let mut fragments = Vec::new();
                    let mut l = line;
                    let mut start = col + 3;
                    loop {
                        let Some(lc) = self.lines.get(l) else {
                            line = l;
                            col = 0;
                            break;
                        };
                        let end = (start..lc.len()).find(|&i| self.starts_with(l, i, "```"));
                        let stop = end.unwrap_or(lc.len());
                        fragments.push(Fragment {
                            line: l,
                            col: start,
                            text: lc[start.min(stop)..stop].iter().collect(),
                        });
                        if let Some(e) = end {
                            line = l;
                            col = e + 3;
                            break;
                        }
                        l += 1;
                        start = 0;
                    }
                    // Drop the empty first fragment of "```\n".
                    if fragments.len() > 1 && fragments[0].text.trim().is_empty() {
                        fragments.remove(0);
                    }
                    out.backticks.push(Backtick { fragments });
                }
                '`' => {
                    let end = (col + 1..chars.len()).find(|&i| chars[i] == '`');
                    let stop = end.unwrap_or(chars.len());
                    out.backticks.push(Backtick {
                        fragments: vec![Fragment {
                            line,
                            col: col + 1,
                            text: chars[col + 1..stop].iter().collect(),
                        }],
                    });
                    col = stop + 1;
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    col += 1;
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    col += 1;
                }
                ':' if want_colon && out.colon.is_none() && depth <= 0 && self.at(line, col + 1) != Some('=') => {
                    out.colon = Some((line, col));
                    col += 1;
                }
                _ => col += 1,
            }
        }
    }

    /// Scan a triple-quoted string; returns the position after the closing delimiter.
    fn triple(&self, mut line: usize, mut col: usize, delim: &str, escapes: bool) -> (usize, usize, String) {
        let mut s = String::new();
        loop {
            let Some(chars) = self.lines.get(line) else {
                return (line, 0, s);
            };
            while col < chars.len() {
                if self.starts_with(line, col, delim) {
                    return (line, col + 3, s);
                }
                if escapes && chars[col] == '\\' && col + 1 < chars.len() {
                    s.push(unescape(chars[col + 1]));
                    col += 2;
                    continue;
                }
                s.push(chars[col]);
                col += 1;
            }
            s.push('\n');
            line += 1;
            col = 0;
        }
    }
}

fn unescape(c: char) -> char {
    match c {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        other => other,
    }
}

/// Parse a comma-separated attribute list such as `private, script("bash")`.
fn parse_attributes(text: &str) -> Vec<Attribute> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut quote: Option<char> = None;
    let mut cur = String::new();
    let mut items = Vec::new();
    for c in text.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => items.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    items.push(cur);
    for item in items {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let name_end = item.find(|c: char| !is_ident_char(c)).unwrap_or(item.len());
        let name = item[..name_end].to_string();
        let lines = [item[name_end..].chars().collect::<Vec<_>>()];
        let scan = Scanner { lines: &lines }.scan(0, 0, false);
        out.push(Attribute {
            name,
            args: scan.strings,
        });
    }
    out
}

/// Parse recipe parameters out of the text between the name and the colon.
/// Parse recipe parameters out of the text between the name and the colon.
/// `base` is the column where `text` starts, when the header is on one line.
fn parse_params(text: &str, base: Option<usize>) -> Vec<Param> {
    let c: Vec<char> = text.chars().collect();
    let mut params = Vec::new();
    let mut i = 0;
    let skip_ws = |mut i: usize| {
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        i
    };
    loop {
        i = skip_ws(i);
        if i >= c.len() {
            break;
        }
        let start = i;
        let mut exported = false;
        let mut variadic = None;
        while i < c.len() && matches!(c[i], '$' | '*' | '+') {
            match c[i] {
                '$' => exported = true,
                v => variadic = Some(v),
            }
            i += 1;
        }
        let name_start = i;
        while i < c.len() && is_ident_char(c[i]) {
            i += 1;
        }
        let name: String = c[name_start..i].iter().collect();
        let name_end = i;
        let mut end = i;
        let mut default = None;
        let after = skip_ws(i);
        if c.get(after) == Some(&'=') {
            // The value: up to whitespace outside quotes and parentheses.
            let vstart = skip_ws(after + 1);
            let mut k = vstart;
            let mut depth = 0;
            let mut quote: Option<char> = None;
            while k < c.len() {
                let ch = c[k];
                if let Some(q) = quote {
                    if ch == '\\' && q == '"' {
                        k += 2;
                        continue;
                    }
                    if ch == q {
                        quote = None;
                    }
                } else {
                    match ch {
                        '"' | '\'' | '`' => quote = Some(ch),
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        ch if ch.is_whitespace() && depth <= 0 => break,
                        _ => {}
                    }
                }
                k += 1;
            }
            default = Some(c[vstart..k.min(c.len())].iter().collect());
            end = k.min(c.len());
        }
        i = end.max(start + 1);
        if !name.is_empty() && name.starts_with(is_ident_start) {
            params.push(Param {
                name,
                exported,
                variadic,
                default,
                span: base.map(|b| ParamSpan {
                    start: b + start,
                    name_end: b + name_end,
                    end: b + end,
                }),
            });
        }
    }
    params
}

/// `set foo` or `set foo := true|false`.
fn bool_setting(rest: &str) -> bool {
    match rest.trim().strip_prefix(":=") {
        Some(value) => !value.trim().starts_with("false"),
        None => true,
    }
}

pub fn parse(path: impl Into<PathBuf>, source: impl Into<String>) -> Justfile {
    let source = source.into();
    let lines: Vec<Vec<char>> = source.lines().map(|l| l.chars().collect()).collect();
    let scanner = Scanner { lines: &lines };
    let mut jf = Justfile {
        path: path.into(),
        source: source.clone(),
        ..Default::default()
    };

    let mut pending_attrs: Vec<Attribute> = Vec::new();
    let mut pending_directives: Vec<Directive> = Vec::new();

    let mut i = 0;
    while i < lines.len() {
        let line: String = lines[i].iter().collect();
        if line.trim().is_empty() {
            // A blank line detaches comments from the next recipe.
            jf.directives.append(&mut pending_directives);
            i += 1;
            continue;
        }
        let first = lines[i][0];
        if first == '#' {
            if is_directive_comment(&line) {
                pending_directives.push(Directive {
                    line: i,
                    col: 0,
                    text: line.clone(),
                });
            }
            i += 1;
            continue;
        }
        if first.is_whitespace() {
            // Stray indented line outside a recipe body.
            i += 1;
            continue;
        }

        // Attributes, possibly followed by the item on the same line.
        let mut col = 0;
        while lines[i].get(col) == Some(&'[') {
            let scan_end = {
                let mut d = 0;
                let mut q: Option<char> = None;
                let mut end = None;
                for (k, &c) in lines[i].iter().enumerate().skip(col) {
                    if let Some(qc) = q {
                        if c == qc {
                            q = None;
                        }
                        continue;
                    }
                    match c {
                        '"' | '\'' => q = Some(c),
                        '[' => d += 1,
                        ']' => {
                            d -= 1;
                            if d == 0 {
                                end = Some(k);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                end
            };
            let Some(end) = scan_end else { break };
            let inner: String = lines[i][col + 1..end].iter().collect();
            pending_attrs.extend(parse_attributes(&inner));
            col = end + 1;
            while lines[i].get(col).is_some_and(|c| c.is_whitespace()) {
                col += 1;
            }
        }
        let rest: String = lines[i][col..].iter().collect();
        if rest.trim().is_empty() || rest.trim_start().starts_with('#') {
            i += 1;
            continue;
        }

        let word: String = rest.chars().take_while(|&c| is_ident_char(c)).collect();
        let after_word = &rest[word.len()..];
        let after_word_trim = after_word.trim_start();

        let keyword_follows = |kw: &str| {
            word == kw
                && (after_word.starts_with(char::is_whitespace) || after_word.starts_with('?'))
                && !after_word_trim.starts_with(":=")
                && !after_word_trim.starts_with(':')
        };

        if keyword_follows("set") {
            let scan = scanner.scan(i, col + word.len(), false);
            let body = after_word_trim;
            let name: String = body.chars().take_while(|&c| is_ident_char(c)).collect();
            let value_part = &body[name.len()..];
            let s = &mut jf.settings;
            match name.as_str() {
                "shell" => s.shell = Some(scan.strings.clone()),
                "script-interpreter" => s.script_interpreter = Some(scan.strings.clone()),
                "positional-arguments" => s.positional_arguments = bool_setting(value_part),
                "export" => s.export = bool_setting(value_part),
                "quiet" => s.quiet = bool_setting(value_part),
                "dotenv-load" => s.dotenv_load = bool_setting(value_part),
                "dotenv-filename" => {
                    s.dotenv_filename = scan.strings.first().cloned();
                    s.dotenv_load = true;
                }
                "dotenv-path" => {
                    s.dotenv_path = scan.strings.first().cloned();
                    s.dotenv_load = true;
                }
                "working-directory" => s.working_directory = scan.strings.first().cloned(),
                "windows-shell" => s.windows_shell = true,
                "windows-powershell" => s.windows_shell = bool_setting(value_part),
                _ => {}
            }
            jf.backticks.extend(scan.backticks);
            pending_attrs.clear();
            jf.directives.append(&mut pending_directives);
            i = scan.end_line + 1;
            continue;
        }

        if keyword_follows("import") {
            let scan = scanner.scan(i, col + word.len(), false);
            if let Some(p) = scan.strings.first() {
                jf.imports.push(Import {
                    path: p.clone(),
                    optional: after_word.starts_with('?'),
                    line: i,
                });
            }
            pending_attrs.clear();
            jf.directives.append(&mut pending_directives);
            i = scan.end_line + 1;
            continue;
        }

        if keyword_follows("mod") {
            let optional = after_word.starts_with('?');
            let t = after_word.trim_start_matches('?').trim_start();
            let name: String = t.chars().take_while(|&c| is_ident_char(c)).collect();
            let scan = scanner.scan(i, col + word.len(), false);
            jf.modules.push(Module {
                name,
                path: scan.strings.first().cloned(),
                optional,
                line: i,
            });
            pending_attrs.clear();
            jf.directives.append(&mut pending_directives);
            i = scan.end_line + 1;
            continue;
        }

        if keyword_follows("alias") || keyword_follows("unexport") {
            let scan = scanner.scan(i, col + word.len(), false);
            pending_attrs.clear();
            i = scan.end_line + 1;
            continue;
        }

        // `export name := value`
        if word == "export" && after_word.starts_with(char::is_whitespace) {
            let t = after_word_trim;
            let name: String = t.chars().take_while(|&c| is_ident_char(c)).collect();
            if !name.is_empty() && t[name.len()..].trim_start().starts_with(":=") {
                let scan = scanner.scan(i, col + word.len(), false);
                jf.exports.push(name.clone());
                jf.assignments.push(name);
                jf.backticks.extend(scan.backticks);
                pending_attrs.clear();
                jf.directives.append(&mut pending_directives);
                i = scan.end_line + 1;
                continue;
            }
        }

        // `name := value`
        if !word.is_empty() && after_word_trim.starts_with(":=") {
            let scan = scanner.scan(i, col + word.len(), false);
            let value = after_word_trim[2..].trim();
            let value = value.split(" #").next().unwrap_or(value).trim();
            if scan.end_line == i && scan.strings.len() == 1 && value.len() >= 2 {
                let q = value.chars().next().unwrap();
                if (q == '"' || q == '\'') && value.ends_with(q) && !value.starts_with("\"\"\"") {
                    jf.literals.insert(word.clone(), scan.strings[0].clone());
                }
            }
            jf.assignments.push(word.clone());
            jf.backticks.extend(scan.backticks);
            pending_attrs.clear();
            jf.directives.append(&mut pending_directives);
            i = scan.end_line + 1;
            continue;
        }

        // Recipe header: `[@]name params...: deps`
        let (quiet, name_col) = if rest.starts_with('@') {
            (true, col + 1)
        } else {
            (false, col)
        };
        let name: String = lines[i][name_col..].iter().take_while(|&&c| is_ident_char(c)).collect();
        let scan = scanner.scan(i, name_col + name.len(), true);
        let Some((cl, cc)) = scan
            .colon
            .filter(|_| !name.is_empty() && name.starts_with(is_ident_start))
        else {
            // Not something we understand; skip it.
            pending_attrs.clear();
            jf.directives.append(&mut pending_directives);
            i = scan.end_line.max(i) + 1;
            continue;
        };
        let header_text: String = if cl == i {
            lines[i][name_col + name.len()..cc].iter().collect()
        } else {
            let mut s: String = lines[i][name_col + name.len()..].iter().collect();
            for l in &lines[i + 1..cl] {
                s.push(' ');
                s.extend(l.iter());
            }
            s.push(' ');
            s.extend(lines[cl][..cc].iter());
            s
        };
        let params = parse_params(&header_text, (cl == i).then_some(name_col + name.len()));
        // Backticks in parameter defaults and dependency arguments.
        jf.backticks.extend(scan.backticks);

        let mut body = Vec::new();
        let mut j = scan.end_line + 1;
        while j < lines.len() {
            let l = &lines[j];
            let blank = l.iter().all(|c| c.is_whitespace());
            if !blank && !l[0].is_whitespace() {
                break;
            }
            body.push(BodyLine {
                line: j,
                text: l.iter().collect(),
            });
            j += 1;
        }
        while body.last().is_some_and(|b| b.text.trim().is_empty()) {
            body.pop();
        }
        for b in &body {
            jf.backticks.extend(interpolation_backticks(&lines[b.line], b.line));
        }
        let next = body.last().map_or(scan.end_line + 1, |b| b.line + 1);

        jf.recipes.push(Recipe {
            name,
            line: i,
            quiet,
            attributes: std::mem::take(&mut pending_attrs),
            params,
            directives: std::mem::take(&mut pending_directives),
            colon: (cl, cc),
            header_end_line: scan.end_line,
            body,
        });
        i = next.max(i + 1);
    }
    jf.directives.append(&mut pending_directives);
    jf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_recipes_settings_and_assignments() {
        let src = r#"
set shell := ["bash", "-euo", "pipefail", "-c"]
set positional-arguments
export FOO := "bar"
version := `git describe --tags`
multi := """
  a: b
"""

# Build it
[private]
[script("bash")]
@build target="a:b" $mode *args: dep (other "x")
    echo {{target}}
    echo $mode

test:
	cargo test
"#;
        let jf = parse("justfile", src);
        assert_eq!(jf.settings.shell.as_deref().unwrap()[0], "bash");
        assert!(jf.settings.positional_arguments);
        assert_eq!(jf.exports, vec!["FOO"]);
        assert_eq!(jf.assignments, vec!["FOO", "version", "multi"]);
        assert_eq!(jf.backticks.len(), 1);
        assert_eq!(jf.backticks[0].fragments[0].text, "git describe --tags");
        assert_eq!(jf.recipes.len(), 2);
        let b = &jf.recipes[0];
        assert_eq!(b.name, "build");
        assert!(b.quiet);
        assert!(b.has_attribute("private"));
        assert_eq!(b.attribute("script").unwrap().args, vec!["bash"]);
        let names: Vec<_> = b.params.iter().map(|p| (p.name.as_str(), p.exported)).collect();
        assert_eq!(names, vec![("target", false), ("mode", true), ("args", false)]);
        assert_eq!(b.body.len(), 2);
        assert_eq!(jf.recipes[1].name, "test");
        assert_eq!(jf.recipes[1].body[0].text, "\tcargo test");
    }

    #[test]
    fn backticks_in_recipe_interpolations() {
        let jf = parse(
            "justfile",
            "r:\n    echo {{`uuidgen`}} '{{x}}' `date` {{ 'a`b' + `pwd` }} {{{{`no`}}\n",
        );
        let texts: Vec<&str> = jf.backticks.iter().map(|b| b.fragments[0].text.as_str()).collect();
        assert_eq!(texts, ["uuidgen", "pwd"]);
        assert_eq!(
            (jf.backticks[0].fragments[0].line, jf.backticks[0].fragments[0].col),
            (1, 12)
        );
    }

    #[test]
    fn multiline_backticks_and_imports() {
        let src = "import? 'common.just'\nmod tools\nmod? ci 'ci/ci.just'\nx := ```\n  echo hi\n  echo $y\n```\n";
        let jf = parse("justfile", src);
        assert_eq!(jf.imports[0].path, "common.just");
        assert!(jf.imports[0].optional);
        assert_eq!(jf.modules.len(), 2);
        assert_eq!(jf.modules[1].path.as_deref(), Some("ci/ci.just"));
        assert!(jf.modules[1].optional);
        let frags = &jf.backticks[0].fragments;
        assert_eq!(frags.len(), 3);
        assert_eq!(frags[0].text, "  echo hi");
        assert_eq!(frags[1].line, 5);
    }

    #[test]
    fn directives_attach_to_recipe_or_file() {
        let src = "# shellcheck disable=SC2034\n\n# shellcheck disable=SC2086\nfoo:\n  echo $x\n";
        let jf = parse("justfile", src);
        assert_eq!(jf.directives.len(), 1);
        assert_eq!(jf.directives[0].line, 0);
        assert_eq!(jf.recipes[0].directives.len(), 1);
        assert_eq!(jf.recipes[0].directives[0].line, 2);
    }

    #[test]
    fn body_with_blank_lines() {
        let src = "a:\n  echo 1\n\n  echo 2\n\nb:\n  echo 3\n";
        let jf = parse("justfile", src);
        assert_eq!(jf.recipes[0].body.len(), 3);
        assert_eq!(jf.recipes[1].line, 5);
    }
}
