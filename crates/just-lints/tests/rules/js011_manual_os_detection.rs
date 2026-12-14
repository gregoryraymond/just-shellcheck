//! JS011 manual-os-detection: `$(uname)` / `$OSTYPE` instead of `os()` and
//! `arch()`. Help only, no fix.

use crate::require_just;
use crate::support::*;

const CODE: &str = "JS011";

#[test]
fn flags_platform_detection() {
    for (body, text, arch) in [
        ("echo $(uname)", "$(uname)", false),
        ("echo \"$(uname -s)\"", "$(uname -s)", false),
        ("echo $(uname -o)", "$(uname -o)", false),
        ("echo `uname`", "`uname`", false),
        ("echo $( uname )", "$( uname )", false),
        ("echo $(uname -m)", "$(uname -m)", true),
        ("echo $(uname -p)", "$(uname -p)", true),
        ("echo $OSTYPE", "$OSTYPE", false),
        ("echo \"${OSTYPE}\"", "${OSTYPE}", false),
    ] {
        let src = jf(&format!("r:\n    {body}\n"));
        let d = one(&src, CODE);
        assert_eq!(marked(&src, &d), text, "{body}");
        assert_eq!(d.message, format!("`{text}` detects the platform in the shell"));
        assert_eq!(d.help.unwrap().contains("arch()"), arch, "{body}");
        assert!(d.fix.is_empty());
    }
}

#[test]
fn flags_in_scripts_and_case_statements() {
    one(
        &jf("r:\n    #!/bin/sh\n    case \"$(uname -s)\" in Linux) echo l;; esac\n"),
        CODE,
    );
    one(
        &jf("[script]\nr:\n    if [ \"$(uname)\" = Darwin ]; then echo mac; fi\n"),
        CODE,
    );
}

#[test]
fn ignores_other_uname_uses() {
    for body in [
        "echo $(uname -r)",
        "echo $(uname -a)",
        "echo $(uname -n)",
        "uname -s",
        "echo '$(uname)'",
        "echo hi # $(uname)",
        "echo $(uname | tr A-Z a-z)",
    ] {
        none(&jf(&format!("r:\n    {body}\n")), CODE);
    }
}

#[test]
fn just_reports_the_same_platform_as_uname() {
    require_just!();
    // The equivalences the help text relies on.
    let src = jf("r:\n    @echo \"$(uname -s) {{os()}} {{os_family()}}\"\n    @echo \"$(uname -m) {{arch()}}\"\n");
    let o = run(&src, &[], &args(&["r"]));
    assert!(o.ok(), "{o:?}");
    let lines: Vec<Vec<&str>> = o.stdout.lines().map(|l| l.split(' ').collect()).collect();
    let (kernel, os, family) = (lines[0][0], lines[0][1], lines[0][2]);
    let (expected_os, expected_family) = match kernel {
        "Linux" => ("linux", "unix"),
        "Darwin" => ("macos", "unix"),
        "FreeBSD" => ("freebsd", "unix"),
        "OpenBSD" => ("openbsd", "unix"),
        "NetBSD" => ("netbsd", "unix"),
        "DragonFly" => ("dragonfly", "unix"),
        // Git Bash, MSYS2 and Cygwin on Windows: MINGW64_NT-10.0-26100 and so on.
        k if ["MINGW", "MSYS", "CYGWIN"].iter().any(|p| k.starts_with(p)) => ("windows", "windows"),
        other => panic!("unexpected kernel {other}"),
    };
    assert_eq!(os, expected_os);
    assert_eq!(family, expected_family);
    let (machine, arch) = (lines[1][0], lines[1][1]);
    let expected_arch = match machine {
        "arm64" => "aarch64",
        "amd64" => "x86_64",
        m => m,
    };
    assert_eq!(arch, expected_arch);
}

#[test]
fn os_attributes_select_a_recipe() {
    require_just!();
    let src = jf("[linux]\nr:\n    @echo linux\n\n[macos]\nr:\n    @echo macos\n\n[windows]\nr:\n    @echo windows\n");
    let o = run(&src, &[], &args(&["r"]));
    let os = run(&jf("r:\n    @echo {{os()}}\n"), &[], &args(&["r"]));
    assert_eq!(o.stdout, os.stdout);
}
