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
