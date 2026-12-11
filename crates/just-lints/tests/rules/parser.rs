//! The recipe-header parsing the fixes depend on: parameter spans, defaults
//! and the colon, checked against what just itself accepts.

use crate::require_just;
use crate::support::*;
use just_lints::justfile::{self, ParamSpan, Recipe};

fn recipe(src: &str, name: &str) -> Recipe {
    let jf = justfile::parse("justfile", src);
    jf.recipes.into_iter().find(|r| r.name == name).expect("recipe")
}

/// (name, exported, variadic, default, text of the span)
type P = (String, bool, Option<char>, Option<String>, String);

fn params(header: &str) -> Vec<P> {
    let src = format!("{header}\n    true\n");
    let r = recipe(&src, header.split([' ', ':']).next().unwrap());
    let chars: Vec<char> = header.chars().collect();
    r.params
        .iter()
        .map(|p| {
            let ParamSpan { start, end, name_end } = p.span.expect("span");
            let text: String = chars[start..end].iter().collect();
            let name: String = chars[start..name_end].iter().collect();
            assert!(name.ends_with(&p.name), "{name} / {}", p.name);
            (p.name.clone(), p.exported, p.variadic, p.default.clone(), text)
        })
        .collect()
}

fn p(name: &str, exported: bool, variadic: Option<char>, default: Option<&str>, text: &str) -> P {
    (name.into(), exported, variadic, default.map(String::from), text.into())
}

const HEADERS: &[&str] = &[
    "a:",
    "a x:",
    "a x y='1':",
    "a x='1' y=\"two words\":",
    "a x = '1':",
    "a $x *rest:",
    "a +$files:",
    "a x=('p' + 'q'):",
    "a x=(env('HOME') / 'bin') y='b:c':",
    "a x='#': dep",
    "a x=\"a\\\"b\":",
];

#[test]
fn parameters_and_spans() {
    assert_eq!(params("a:"), vec![]);
    assert_eq!(
        params("a x y='1':"),
        vec![
            p("x", false, None, None, "x"),
            p("y", false, None, Some("'1'"), "y='1'")
        ]
    );
    assert_eq!(params("a x = '1':"), vec![p("x", false, None, Some("'1'"), "x = '1'")]);
    assert_eq!(
        params("a $x *rest:"),
        vec![
            p("x", true, None, None, "$x"),
            p("rest", false, Some('*'), None, "*rest")
        ]
    );
    assert_eq!(params("a +$files:"), vec![p("files", true, Some('+'), None, "+$files")]);
    assert_eq!(
        params("a x=('p' + 'q'):"),
        vec![p("x", false, None, Some("('p' + 'q')"), "x=('p' + 'q')")]
    );
    assert_eq!(
        params("a x=(env('HOME') / 'bin') y='b:c':"),
        vec![
            p(
                "x",
                false,
                None,
                Some("(env('HOME') / 'bin')"),
                "x=(env('HOME') / 'bin')"
            ),
            p("y", false, None, Some("'b:c'"), "y='b:c'")
        ]
    );
    assert_eq!(
        params("a x=\"two words\":"),
        vec![p("x", false, None, Some("\"two words\""), "x=\"two words\"")]
    );
    assert_eq!(
        params("a x=\"a\\\"b\":"),
        vec![p("x", false, None, Some("\"a\\\"b\""), "x=\"a\\\"b\"")]
    );
}

#[test]
fn colon_is_found_past_defaults() {
    for header in HEADERS {
        let src = format!("dep:\n\n{header}\n    true\n");
        let r = recipe(&src, "a");
        let line: Vec<char> = src.lines().nth(r.line).unwrap().chars().collect();
        assert_eq!(r.colon.0, r.line, "{header}");
        assert_eq!(line[r.colon.1], ':', "{header}");
        // Nothing after the colon is a parameter.
        let last_end = r.params.last().and_then(|p| p.span).map_or(0, |s| s.end);
        assert!(r.colon.1 >= last_end, "{header}");
    }
}

#[test]
fn just_accepts_the_same_headers() {
    require_just!();
    for header in HEADERS {
        let src = format!("dep:\n\n{header}\n    @echo ok\n");
        let o = run(&src, &[], &args(&["--summary"]));
        assert!(o.ok(), "just rejects {header}: {}", o.stderr);
    }
}

#[test]
fn defaults_hold_the_values_just_uses() {
    require_just!();
    // The parsed default text, used as a just expression, is the value just
    // gives the parameter.
    for header in ["a x='1':", "a x = \"two words\":", "a x=('p' + 'q'):", "a x=\"it's\":"] {
        let r = recipe(&format!("{header}\n    true\n"), "a");
        let default = r.params[0].default.clone().unwrap();
        let src = format!("{header}\n    @echo {{{{quote(x)}}}}\n\nb:\n    @echo {{{{quote({default})}}}}\n");
        let a = run(&src, &[], &args(&["a"]));
        let b = run(&src, &[], &args(&["b"]));
        assert!(a.ok() && b.ok(), "{header}: {a:?} {b:?}");
        assert_eq!(a.stdout, b.stdout, "{header}");
    }
}

#[test]
fn header_end_line_covers_continued_dependencies() {
    let src = jf("a: \\\n  b \\\n  c\n    true\n\nb:\n\nc:\n");
    let r = recipe(&src, "a");
    // 0-based line numbers.
    assert_eq!(r.line, 0);
    assert_eq!(r.header_end_line, 2);
    assert_eq!(r.body.iter().map(|b| b.line).collect::<Vec<_>>(), vec![3]);
}
