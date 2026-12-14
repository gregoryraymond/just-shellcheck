//! JS013 manual-builtin-value: `$(nproc)`, `$(uuidgen)`, `$(date +FMT)`
//! where just has `num_cpus()`, `uuid()`, `datetime()`.

use crate::require_just;
use crate::support::*;
use just_lints::diagnostic::Applicability::MaybeIncorrect;

const CODE: &str = "JS013";

#[test]
fn flags_values_just_has_functions_for() {
    for (sub, call) in [
        ("$(nproc)", "num_cpus()"),
        ("$( nproc )", "num_cpus()"),
        ("$(getconf _NPROCESSORS_ONLN)", "num_cpus()"),
        ("$(sysctl -n hw.ncpu)", "num_cpus()"),
        ("$(uuidgen)", "uuid()"),
        ("$(date +%Y-%m-%d)", "datetime('%Y-%m-%d')"),
        ("$(date +%F)", "datetime('%F')"),
        ("$(date '+%Y%m%d %H:%M')", "datetime('%Y%m%d %H:%M')"),
        ("$(date -u +%Y-%m-%dT%H:%M:%SZ)", "datetime_utc('%Y-%m-%dT%H:%M:%SZ')"),
        ("$(date +%s)", "datetime('%s')"),
    ] {
        let src = jf(&format!("r:\n    echo \"{sub}\"\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), sub);
        assert_eq!(d.message, format!("`{sub}` computes a value just has a function for"));
        assert_eq!(d.help, Some(format!("use `{{{{{call}}}}}`")), "{sub}");
    }
}

#[test]
fn ignores_formats_that_differ_and_other_commands() {
    for sub in [
        "$(date)",
        "$(date +%N)",
        "$(date +%Z)",
        "$(date +%c)",
        "$(date +%x)",
        "$(date '+%Y\"')",
        "$(date -d yesterday +%F)",
        "$(date -r file +%F)",
        "$(nproc --all)",
        "$(uuidgen -t)",
        "$(getconf PAGESIZE)",
        // Backticks are left alone.
        "`nproc`",
    ] {
        none(&jf(&format!("r:\n    echo \"{sub}\"\n")), CODE);
    }
    none(&jf("r:\n    echo '$(nproc)'\n"), CODE);
    none(&jf("r:\n    nproc\n"), CODE);
}

#[test]
fn fix_replaces_the_substitution() {
    let src = jf("build:\n    make -j\"$(nproc)\" VERSION=\"$(date -u +%Y%m%d)\"\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("build:\n    make -j\"{{num_cpus()}}\" VERSION=\"{{datetime_utc('%Y%m%d')}}\"\n")
    );
}

#[test]
fn fix_works_in_scripts() {
    let src = jf("r:\n    #!/bin/sh\n    n=$(nproc)\n");
    assert_eq!(
        fixed(&src, CODE, MaybeIncorrect),
        jf("r:\n    #!/bin/sh\n    n={{num_cpus()}}\n")
    );
}

// ---- behaviour -----------------------------------------------------------

#[test]
fn cpu_counts_match() {
    require_just!();
    for cmd in ["nproc", "getconf _NPROCESSORS_ONLN"] {
        if !have(cmd.split(' ').next().unwrap()) {
            continue;
        }
        let src = jf(&format!("r:\n    @echo \"$({cmd})\"\n"));
        let out = fixed(&src, CODE, MaybeIncorrect);
        same(&src, &out, &[], &[args(&["r"])]);
    }
}

#[test]
fn nproc_honours_omp_variables_and_num_cpus_does_not() {
    require_just!();
    // Why the fix is maybe-incorrect.
    if !have("nproc") {
        return;
    }
    let src = jf("r:\n    @echo \"$(nproc)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let normal = run(&out, &[], &args(&["r"]));
    let (a, b) = both(&src, &out, &[], &args(&["r"]).env("OMP_NUM_THREADS", "1"));
    assert_eq!(a.stdout, "1\n");
    assert_eq!(b.stdout, normal.stdout);
}

/// Run the pair a few times: a second can tick over between the two runs.
fn same_time(src: &str, env: &[(&str, &str)]) {
    let out = fixed(src, CODE, MaybeIncorrect);
    let mut case = args(&["r"]);
    for (k, v) in env {
        case = case.env(k, v);
    }
    for attempt in 0..3 {
        let (a, b) = both(src, &out, &[], &case);
        assert!(a.ok() && b.ok(), "{a:?} {b:?}");
        if a.stdout == b.stdout {
            return;
        }
        assert!(attempt < 2, "date and datetime disagree:\n{src}\n{a:?}\n{b:?}");
    }
}

#[test]
fn dates_match_in_every_whitelisted_format() {
    require_just!();
    let fmt = "%Y-%m-%d %H:%M:%S %y %j %F %T %b %B %a %A %e %u %z %%";
    same_time(&jf(&format!("r:\n    @echo \"$(date '+{fmt}')\"\n")), &[]);
    same_time(&jf(&format!("r:\n    @echo \"$(date -u '+{fmt}')\"\n")), &[]);
    same_time(&jf("r:\n    @echo \"$(date +%s)\"\n"), &[]);
}

#[test]
fn dates_follow_the_tz_variable() {
    require_just!();
    if !std::path::Path::new("/usr/share/zoneinfo/Asia/Tokyo").exists() {
        eprintln!("note: no tz database; skipping");
        return;
    }
    for tz in ["UTC", "Asia/Tokyo", "America/St_Johns", "EST5EDT"] {
        same_time(&jf("r:\n    @echo \"$(date '+%F %H:%M %z')\"\n"), &[("TZ", tz)]);
        same_time(&jf("r:\n    @echo \"$(date -u '+%F %H:%M %z')\"\n"), &[("TZ", tz)]);
    }
}

#[test]
fn uuids_have_the_same_shape() {
    require_just!();
    let src = jf("r:\n    @echo \"$(uuidgen)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    let id = b.stdout.trim_end();
    assert_eq!(id.len(), 36, "{id}");
    assert!(
        id.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase() || c == '-'),
        "{id}"
    );
    assert_eq!(id.chars().nth(14), Some('4'), "version 4: {id}");
    let theirs = a.stdout.trim_end();
    if theirs.is_empty() {
        // No `uuidgen` here: the failed substitution was silently empty.
        assert!(a.ok() && a.stderr.contains("uuidgen"), "{a:?}");
    } else {
        assert_eq!(theirs.len(), 36);
    }
}

#[test]
fn linewise_recipes_evaluate_each_line_when_it_runs() {
    require_just!();
    let src = jf("r:\n    @echo \"$(date +%s)\"\n    @sleep 1.1\n    @echo \"$(date +%s)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    let lines = |o: &Outcome| o.stdout.lines().map(String::from).collect::<Vec<_>>();
    assert_ne!(lines(&a)[0], lines(&a)[1]);
    assert_ne!(lines(&b)[0], lines(&b)[1]);
}

#[test]
fn scripts_are_evaluated_before_they_start() {
    require_just!();
    // Why the fix is maybe-incorrect: one value for the whole script.
    let src = jf("r:\n    #!/bin/sh\n    echo \"$(date +%s)\"\n    sleep 1.1\n    echo \"$(date +%s)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r"]));
    let lines = |o: &Outcome| o.stdout.lines().map(String::from).collect::<Vec<_>>();
    assert_ne!(lines(&a)[0], lines(&a)[1]);
    assert_eq!(lines(&b)[0], lines(&b)[1]);
}

// ---- just backticks and pipelines ------------------------------------------

#[test]
fn flags_just_backticks() {
    for (bt, call) in [
        ("`nproc`", "num_cpus()"),
        ("`uuidgen`", "uuid()"),
        ("`date +%F`", "datetime('%F')"),
        ("`date -u '+%Y%m%d'`", "datetime_utc('%Y%m%d')"),
        ("`cat VERSION`", "trim_end_match(read('VERSION'), \"\\n\")"),
        ("`sha256sum Cargo.lock | cut -d' ' -f1`", "sha256_file('Cargo.lock')"),
        (
            "`shasum -a 256 Cargo.lock | awk '{print $1}'`",
            "sha256_file('Cargo.lock')",
        ),
        ("`echo -n hi | sha256sum | cut -d ' ' -f 1`", "sha256('hi')"),
        ("`echo hi | sha256sum | cut -d' ' -f1`", "sha256('hi' + \"\\n\")"),
        ("`echo Hi | tr a-z A-Z`", "uppercase('Hi')"),
        (
            "`printf %s 'Hi there' | tr '[:upper:]' '[:lower:]'`",
            "lowercase('Hi there')",
        ),
        ("`sha256sum f | cut -f1 -d ' '`", "sha256_file('f')"),
        ("`sha256sum f | head -c 64`", "sha256_file('f')"),
        ("`sha256sum f | cut -c1-64`", "sha256_file('f')"),
    ] {
        let src = jf(&format!("name := 'x'\nv := {bt}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), bt);
        let cmd = &bt[1..bt.len() - 1];
        assert_eq!(
            d.message,
            format!("`` `{cmd}` `` computes a value just has a function for")
        );
        assert_eq!(d.help, Some(format!("use `{call}`")), "{bt}");
        assert_eq!(
            fixed(&src, CODE, MaybeIncorrect),
            jf(&format!("name := 'x'\nv := {call}\n"))
        );
    }
    // Parameter defaults and interpolations, too.
    one(&jf("r n=`nproc`:\n    make -j{{n}}\n"), CODE);
    one(&jf("r:\n    echo {{`uuidgen`}}\n"), CODE);
}

#[test]
fn ignores_other_backticks() {
    for bt in [
        "`date`",
        "`cat -A VERSION`",
        "`cat a b`",
        "`sha256sum a b | cut -d' ' -f1`",
        "`sha256sum a | cut -d' ' -f2`",
        "`md5sum a | cut -d' ' -f1`",
        "`echo hi | tr a-z B-Z`",
        "`echo $HOME | tr a-z A-Z`",
        "`echo -e hi | sha256sum | cut -d' ' -f1`",
        "`echo 'a\\tb' | sha256sum | cut -d' ' -f1`",
        "`sha256sum f | cut -d' ' -f1 -c1-64`",
        // just does not interpolate backticks: this hashes the text `{{name}}`.
        "`echo {{name}} | tr a-z A-Z`",
        "`cat {{file}}`",
        "```\nnproc\n```",
    ] {
        none(&jf(&format!("v := {bt}\n")), CODE);
    }
}

#[test]
fn flags_pipelines_in_recipes() {
    for (sub, call) in [
        ("$(sha256sum dist/app | cut -d' ' -f1)", "sha256_file('dist/app')"),
        ("$(echo -n {{v}} | sha256sum | cut -d' ' -f1)", "sha256(v)"),
        ("$(echo \"{{v}}\" | tr '[:lower:]' '[:upper:]')", "uppercase(v)"),
    ] {
        let src = jf(&format!("r v:\n    echo \"{sub}\"\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), sub);
        assert_eq!(d.help, Some(format!("use `{{{{{call}}}}}`")), "{sub}");
    }
}

#[test]
fn backtick_values_match() {
    require_just!();
    let files = [("VERSION", "1.2.3\n"), ("data", "some bytes\n"), ("sub/keep", "")];
    let mut backticks = vec!["`cat VERSION`", "`date +%Y`"];
    if have("nproc") {
        backticks.push("`nproc`");
    }
    if have("sha256sum") {
        backticks.extend([
            "`sha256sum data | cut -d' ' -f1`",
            "`echo 'MiXed  Case' | sha256sum | cut -d' ' -f1`",
            "`sha256sum data | head -c 64`",
        ]);
        if echo_takes_n() {
            backticks.push("`echo -n 'MiXed-Case 1' | sha256sum | cut -d' ' -f1`");
        }
    }
    backticks.extend([
        "`echo MiXed-Case-1 | tr a-z A-Z`",
        "`printf %s 'MiXed Case' | tr A-Z a-z`",
    ]);
    for bt in backticks {
        let src = jf(&format!("v := {bt}\n\nr:\n    @echo '{{{{v}}}}'\n"));
        let out = fixed(&src, CODE, MaybeIncorrect);
        same(&src, &out, &files, &[args(&["r"]), args(&["r"]).from("sub")]);
    }
}

#[test]
fn backtick_values_match_under_a_working_directory_setting() {
    require_just!();
    let src = jf("set working-directory := 'sub'\nv := `cat VERSION`\n\nr:\n    @echo '{{v}}'\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(
        &src,
        &out,
        &[("VERSION", "top\n"), ("sub/VERSION", "sub\n")],
        &[args(&["r"])],
    );
}

#[test]
fn a_backtick_strips_one_newline_and_read_none() {
    require_just!();
    // Why `cat` becomes `trim_end_match(read(F), "\n")`, and why it is only
    // maybe-incorrect: a backtick also strips "\r\n", the expression does not.
    // The value's carriage return is shown as <CR>: a shell may drop a raw one
    // (Git Bash does) before it reaches the output.
    let src = jf("v := `cat VERSION`\n\nr:\n    @printf '[%s]' '{{replace(v, \"\\r\", \"<CR>\")}}'\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    same(&src, &out, &[("VERSION", "1.0\n\n")], &[args(&["r"])]);
    let (a, b) = both(&src, &out, &[("VERSION", "1.0\r\n")], &args(&["r"]));
    assert_eq!(a.stdout, "[1.0]");
    assert_eq!(b.stdout, "[1.0<CR>]");
}

#[test]
fn recipe_pipelines_match_for_ascii() {
    require_just!();
    let mut subs = vec![
        "$(echo {{v}} | tr a-z A-Z)",
        "$(echo \"{{v}}\" | tr '[:upper:]' '[:lower:]')",
    ];
    if have("sha256sum") {
        subs.extend([
            "$(sha256sum data | cut -d' ' -f1)",
            "$(printf '%s\\n' \"{{v}}\" | sha256sum | cut -d' ' -f1)",
        ]);
        if echo_takes_n() {
            subs.push("$(echo -n \"{{v}}\" | sha256sum | cut -d' ' -f1)");
        }
    }
    for sub in subs {
        let src = jf(&format!("r v:\n    @echo \"{sub}\"\n"));
        let out = fixed(&src, CODE, MaybeIncorrect);
        same(
            &src,
            &out,
            &[("data", "x\n")],
            &[args(&["r", "abc"]), args(&["r", "Hello World 9"]), args(&["r", "a-Z_"])],
        );
    }
}

#[test]
fn case_conversion_differs_outside_ascii() {
    require_just!();
    // `tr a-z A-Z` only knows ASCII; `uppercase()` knows Unicode.
    let src = jf("r v:\n    @echo \"$(echo {{v}} | tr a-z A-Z)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r", "café"]));
    assert_eq!(b.stdout, "CAFÉ\n");
    assert_ne!(a.stdout, b.stdout);
}

#[test]
fn an_interpolated_value_with_backslashes_differs_with_dash_echo() {
    require_just!();
    // A literal with a backslash is refused; an interpolated value can still
    // hold one, which is why these fixes are maybe-incorrect.
    if !std::fs::read_link("/bin/sh").is_ok_and(|t| t.to_string_lossy().contains("dash")) {
        return;
    }
    let src = jf("r v:\n    @echo \"$(echo {{v}} | tr a-z A-Z)\"\n");
    let out = fixed(&src, CODE, MaybeIncorrect);
    let (a, b) = both(&src, &out, &[], &args(&["r", "a\\tb"]));
    assert_eq!(b.stdout, "A\\TB\n");
    assert_ne!(a.stdout, b.stdout);
}
