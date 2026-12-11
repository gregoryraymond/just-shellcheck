//! Small, quote-aware helpers for reading shell code.

use crate::script::GenLine;

pub(crate) fn shell_vars(text: &str, quote: &mut Option<char>) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if *quote == Some('\'') {
            if c == '\'' {
                *quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                i += 2;
                continue;
            }
            '\'' if quote.is_none() => *quote = Some('\''),
            '"' => *quote = if *quote == Some('"') { None } else { Some('"') },
            '#' if quote.is_none() && (i == 0 || chars[i - 1].is_whitespace()) => break,
            '$' => {
                let braced = chars.get(i + 1) == Some(&'{');
                let start = if braced { i + 2 } else { i + 1 };
                let name: String = chars[start.min(chars.len())..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                    .collect();
                if !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) {
                    let after = start + name.chars().count();
                    let len = if braced {
                        // Up to the matching `}`, past any `:-word`.
                        let mut depth = 0;
                        let close = (after..chars.len()).find(|&k| match chars[k] {
                            '{' => {
                                depth += 1;
                                false
                            }
                            '}' if depth == 0 => true,
                            '}' => {
                                depth -= 1;
                                false
                            }
                            _ => false,
                        });
                        close.map_or(after - i, |k| k + 1 - i)
                    } else {
                        after - i
                    };
                    out.push((i, len, name));
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// A shell word (with its generated line index and column) or an operator
/// (`&&`, `||`, `;`, `|`, `&`, `(`, `)`, `<`, `>`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
    Word { text: String, line: usize, col: usize },
    Op(String),
}

impl Tok {
    pub(crate) fn word(&self) -> Option<&str> {
        match self {
            Tok::Word { text, .. } => Some(text),
            Tok::Op(_) => None,
        }
    }
    pub(crate) fn is_op(&self, op: &str) -> bool {
        matches!(self, Tok::Op(o) if o == op)
    }
}

/// Split shell code into words, quote-aware; enough for these lints.
pub(crate) fn tokens(lines: &[(usize, &GenLine)]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = (0, 0);
    let mut quote: Option<char> = None;
    let push = |cur: &mut String, start: (usize, usize), out: &mut Vec<Tok>| {
        if !cur.is_empty() {
            out.push(Tok::Word {
                text: std::mem::take(cur),
                line: start.0,
                col: start.1,
            });
        }
    };
    for &(li, gl) in lines {
        let chars: Vec<char> = gl.text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = quote {
                cur.push(c);
                if c == '\\' && q == '"' && i + 1 < chars.len() {
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if cur.is_empty() {
                start = (li, i);
            }
            match c {
                '\\' if i + 1 == chars.len() => {}
                '\\' => {
                    cur.push(c);
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                '\'' | '"' | '`' => {
                    quote = Some(c);
                    cur.push(c);
                }
                '#' if cur.is_empty() => break,
                ';' | '&' | '|' | '(' | ')' | '<' | '>' => {
                    push(&mut cur, start, &mut out);
                    let mut op = c.to_string();
                    if matches!(c, '&' | '|' | ';') && chars.get(i + 1) == Some(&c) {
                        op.push(c);
                        i += 1;
                    }
                    out.push(Tok::Op(op));
                }
                c if c.is_whitespace() => push(&mut cur, start, &mut out),
                _ => cur.push(c),
            }
            i += 1;
        }
        if quote.is_none() && !gl.text.ends_with('\\') {
            push(&mut cur, start, &mut out);
        }
    }
    push(&mut cur, start, &mut out);
    out
}

pub(crate) fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// A parameter expansion or command substitution in a line of shell code.
/// Positions are char indices into the line; `end` is exclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expansion {
    /// `$name`, `${name}` (op `""`), or `${name<op>word}` with op one of
    /// `:-` `-` `:=` `=` `:?` `?` `:+` `+`.
    Param {
        start: usize,
        end: usize,
        name: String,
        op: String,
        word: String,
        /// Whether it was written `${...}`.
        braced: bool,
        /// Inside double quotes.
        quoted: bool,
    },
    /// `$(...)` or `` `...` ``.
    Command {
        start: usize,
        end: usize,
        inner: String,
        inner_start: usize,
        quoted: bool,
    },
}

const PARAM_OPS: [&str; 8] = [":-", ":=", ":?", ":+", "-", "=", "?", "+"];

/// Find the index just after the `close` that matches an opening bracket at
/// `open_end - 1`, skipping quoted text and nested brackets.
fn matching(c: &[char], open_end: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 1;
    let mut i = open_end;
    let mut quote: Option<char> = None;
    while i < c.len() {
        let ch = c[i];
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                }
            }
            Some(q) => {
                if ch == '\\' {
                    i += 2;
                    continue;
                }
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\\' => {
                    i += 2;
                    continue;
                }
                '\'' | '"' | '`' => quote = Some(ch),
                _ if ch == open => depth += 1,
                _ if ch == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// Every parameter expansion and command substitution in `text`, outermost
/// only (call again on `inner` for nested ones). Single-quoted text and
/// comments are skipped; arithmetic `$((...))` is skipped.
pub(crate) fn expansions(text: &str) -> Vec<Expansion> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut dq = false;
    while i < c.len() {
        let ch = c[i];
        match ch {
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
            '`' => {
                let end = (i + 1..c.len()).find(|&k| c[k] == '`' && c[k - 1] != '\\');
                let Some(end) = end else { break };
                out.push(Expansion::Command {
                    start: i,
                    end: end + 1,
                    inner: c[i + 1..end].iter().collect(),
                    inner_start: i + 1,
                    quoted: dq,
                });
                i = end + 1;
                continue;
            }
            '$' => match c.get(i + 1) {
                Some('(') if c.get(i + 2) == Some(&'(') => {
                    i = matching(&c, i + 2, '(', ')').unwrap_or(c.len());
                    continue;
                }
                Some('(') => {
                    let Some(end) = matching(&c, i + 2, '(', ')') else {
                        break;
                    };
                    out.push(Expansion::Command {
                        start: i,
                        end,
                        inner: c[i + 2..end - 1].iter().collect(),
                        inner_start: i + 2,
                        quoted: dq,
                    });
                    i = end;
                    continue;
                }
                Some('{') => {
                    let Some(end) = matching(&c, i + 2, '{', '}') else {
                        break;
                    };
                    let body: String = c[i + 2..end - 1].iter().collect();
                    let name_len = if body.starts_with(|ch: char| ch.is_ascii_digit()) {
                        body.chars().take_while(|ch| ch.is_ascii_digit()).count()
                    } else if body.starts_with(['@', '*', '#', '?', '$', '!']) && body.len() == 1 {
                        1
                    } else {
                        body.chars()
                            .take_while(|&ch| ch.is_ascii_alphanumeric() || ch == '_')
                            .count()
                    };
                    let name: String = body.chars().take(name_len).collect();
                    let rest: String = body.chars().skip(name_len).collect();
                    let op = if rest.is_empty() {
                        Some("")
                    } else {
                        PARAM_OPS.iter().copied().find(|op| rest.starts_with(op))
                    };
                    if let (false, Some(op)) = (name.is_empty(), op) {
                        out.push(Expansion::Param {
                            start: i,
                            end,
                            name,
                            op: op.to_string(),
                            word: rest[op.len()..].to_string(),
                            braced: true,
                            quoted: dq,
                        });
                    }
                    i = end;
                    continue;
                }
                Some(&n) if n.is_ascii_alphabetic() || n == '_' => {
                    let len = c[i + 1..]
                        .iter()
                        .take_while(|&&ch| ch.is_ascii_alphanumeric() || ch == '_')
                        .count();
                    out.push(Expansion::Param {
                        start: i,
                        end: i + 1 + len,
                        name: c[i + 1..i + 1 + len].iter().collect(),
                        op: String::new(),
                        word: String::new(),
                        braced: false,
                        quoted: dq,
                    });
                    i += 1 + len;
                    continue;
                }
                Some(&n) if n.is_ascii_digit() || "@*#?$!".contains(n) => {
                    out.push(Expansion::Param {
                        start: i,
                        end: i + 2,
                        name: n.to_string(),
                        op: String::new(),
                        word: String::new(),
                        braced: false,
                        quoted: dq,
                    });
                    i += 2;
                    continue;
                }
                _ => {}
            },
            _ => {}
        }
        i += 1;
    }
    out
}

/// Split simple shell code into words, removing quotes; `None` if it uses
/// anything but plain words and quotes (operators, expansions, globs).
pub(crate) fn simple_words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        x => cur.push(x),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' | '\\' => return None,
                        x => cur.push(x),
                    }
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '$' | '`' | '\\' | ';' | '&' | '|' | '(' | ')' | '<' | '>' | '*' | '?' | '[' | '{' | '}' | '~' | '#' => {
                return None;
            }
            x => {
                in_word = true;
                cur.push(x);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    Some(words)
}

/// The value of a shell word that is a plain literal: `abc`, `'a b'`, `"a b"`.
pub(crate) fn literal_word(word: &str) -> Option<String> {
    match simple_words(word)?.as_slice() {
        [w] => Some(w.clone()),
        [] if word.trim().is_empty() => Some(String::new()),
        _ => None,
    }
}

/// The value of the `word` in `${x:-word}` when it is plain text. Quotes,
/// `$`, backslashes, backticks, braces and a leading `~` are refused: shells
/// disagree on quotes there, and the rest expand. Spaces and glob characters
/// are fine, since `${x}` in the same place is split and globbed the same way.
pub(crate) fn param_word_literal(word: &str) -> Option<String> {
    let plain = !word.contains(['\'', '"', '\\', '$', '`', '{', '}']) && !word.starts_with('~');
    plain.then(|| word.to_string())
}

/// Write `value` as a just string literal.
pub(crate) fn just_string(value: &str) -> String {
    if !value.contains(['\'', '\n']) {
        format!("'{value}'")
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(text: &str) -> Vec<(String, String, String)> {
        expansions(text)
            .into_iter()
            .filter_map(|e| match e {
                Expansion::Param { name, op, word, .. } => Some((name, op, word)),
                _ => None,
            })
            .collect()
    }

    fn p(n: &str, o: &str, w: &str) -> (String, String, String) {
        (n.into(), o.into(), w.into())
    }

    #[test]
    fn parameter_words() {
        assert_eq!(param_word_literal("hello world").as_deref(), Some("hello world"));
        assert_eq!(param_word_literal("").as_deref(), Some(""));
        assert_eq!(param_word_literal("*.txt").as_deref(), Some("*.txt"));
        for w in ["'a'", "\"a\"", "$HOME", "a\\b", "`x`", "~/x", "${y}"] {
            assert_eq!(param_word_literal(w), None, "{w}");
        }
    }

    #[test]
    fn parameter_expansions() {
        assert_eq!(
            params("echo ${1:-release} $x \"${HOME}\""),
            vec![p("1", ":-", "release"), p("x", "", ""), p("HOME", "", "")]
        );
        assert_eq!(
            params("${A-}${B:?need B}${C+set}"),
            vec![p("A", "-", ""), p("B", ":?", "need B"), p("C", "+", "set")]
        );
        assert_eq!(params("${X:-${Y:-z}}"), vec![p("X", ":-", "${Y:-z}")]);
        assert_eq!(
            params("$1 $@ $# ${10}"),
            vec![p("1", "", ""), p("@", "", ""), p("#", "", ""), p("10", "", "")]
        );
        // Not expansions: single quotes, escapes, comments, arithmetic, length and pattern forms.
        assert!(params("echo '$x' \\$y # $z").is_empty());
        assert!(params("$(( x + 1 )) ${#x} ${x%.txt}").is_empty());
    }

    #[test]
    fn command_substitutions() {
        let e = expansions("a=\"$(basename \"$f\")\" b=`pwd` c=$(echo $(date))");
        let inner: Vec<_> = e
            .iter()
            .filter_map(|e| match e {
                Expansion::Command { inner, quoted, .. } => Some((inner.as_str(), *quoted)),
                _ => None,
            })
            .collect();
        assert_eq!(
            inner,
            vec![("basename \"$f\"", true), ("pwd", false), ("echo $(date)", false)]
        );
        let Expansion::Command {
            start,
            end,
            inner_start,
            ..
        } = &e[0]
        else {
            panic!()
        };
        assert_eq!((*start, *end, *inner_start), (3, 19, 5));
    }

    #[test]
    fn words_and_literals() {
        assert_eq!(
            simple_words("date -u '+%Y %m'"),
            Some(vec!["date".into(), "-u".into(), "+%Y %m".into()])
        );
        assert_eq!(simple_words("echo $x"), None);
        assert_eq!(simple_words("ls *.txt"), None);
        assert_eq!(literal_word("\"a b\""), Some("a b".into()));
        assert_eq!(literal_word("release"), Some("release".into()));
        assert_eq!(literal_word(""), Some(String::new()));
        assert_eq!(literal_word("a b"), None);
        assert_eq!(literal_word("$HOME"), None);
        assert_eq!(just_string("it's"), "\"it's\"");
        assert_eq!(just_string("a\"b"), "'a\"b'");
    }
}
