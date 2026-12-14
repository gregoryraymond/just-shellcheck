//! Builds `haskell/ShellcheckShim.hs` and the ShellCheck library into one
//! static archive with GHC, and links it.
//!
//! Where ShellCheck comes from, in order:
//!
//! 1. `SHELLCHECK_SHIM_LIB=/path/libshellcheck_shim.a`: a prebuilt archive
//!    (for example from an earlier build or a CI cache). No GHC needed.
//! 2. `SHELLCHECK_SHIM_SOURCE=/path/ShellCheck-x.y.z`: an unpacked ShellCheck
//!    source release, compiled against the packages GHC already knows
//!    (for instance the distribution's `libghc-*-dev` packages). No network.
//! 3. Otherwise `cabal install --lib ShellCheck-<version>` into a package
//!    environment inside OUT_DIR. Cabal downloads from Hackage and verifies
//!    the index signatures.
//!
//! Other variables: `GHC` and `CABAL` (programs), `SHELLCHECK_SHIM_VERSION`
//! (default below), `SHELLCHECK_SHIM_GHC_FLAGS` (extra flags for ghc), and
//! `SHELLCHECK_SHIM_LINK_LIBS` (comma-separated system libraries to link
//! instead of the defaults), `SHELLCHECK_SHIM_PIE=1` (your GHC libraries are
//! position-independent, so executables need not be linked with `-no-pie`).

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_VERSION: &str = "0.10.0";
const LIB: &str = "shellcheck_shim";
/// Packages `haskell/ShellcheckShim.hs` imports besides ShellCheck and base.
const SHIM_PACKAGES: [&str; 3] = ["aeson", "bytestring", "deepseq"];

fn var(name: &str) -> Option<String> {
    println!("cargo:rerun-if-env-changed={name}");
    env::var(name).ok().filter(|v| !v.is_empty())
}

fn run(cmd: &mut Command) {
    eprintln!("running {cmd:?}");
    let status = cmd
        .status()
        .unwrap_or_else(|e| fail(&format!("could not run {:?}: {e}", cmd.get_program())));
    if !status.success() {
        fail(&format!("{:?} failed with {status}", cmd.get_program()));
    }
}

fn fail(msg: &str) -> ! {
    panic!(
        "\n\nshellcheck-shim: {msg}\n\n\
         The `embedded` feature links the ShellCheck Haskell library, which needs GHC and cabal\n\
         at build time (https://www.haskell.org/ghcup/). Alternatives: set SHELLCHECK_SHIM_SOURCE\n\
         to an unpacked ShellCheck source release, or SHELLCHECK_SHIM_LIB to a prebuilt\n\
         libshellcheck_shim.a. Or build without the feature and use the shellcheck executable.\n\n"
    )
}

/// `version: 0.10.0` from a .cabal file.
fn cabal_version(dir: &Path) -> Option<String> {
    let cabal = std::fs::read_to_string(dir.join("ShellCheck.cabal")).ok()?;
    cabal.lines().find_map(|l| {
        let l = l.trim();
        let v = l.strip_prefix("Version:").or_else(|| l.strip_prefix("version:"))?;
        Some(v.trim().to_string())
    })
}

fn ghc_command(out: &Path) -> Command {
    let mut cmd = Command::new(var("GHC").unwrap_or_else(|| "ghc".into()));
    cmd.args(["-O", "-fPIC", "-staticlib", "-XHaskell98"])
        .arg("-outputdir")
        .arg(out.join("ghc-build"))
        .arg("-o")
        .arg(out.join(format!("lib{LIB}.a")));
    if let Some(flags) = var("SHELLCHECK_SHIM_GHC_FLAGS") {
        cmd.args(flags.split_whitespace());
    }
    cmd
}

fn build(out: &Path, shim: &Path) {
    let version = var("SHELLCHECK_SHIM_VERSION").unwrap_or_else(|| DEFAULT_VERSION.into());
    let mut ghc = ghc_command(out);

    if let Some(src) = var("SHELLCHECK_SHIM_SOURCE") {
        let src = PathBuf::from(src);
        println!("cargo:rerun-if-changed={}", src.display());
        let version = cabal_version(&src).unwrap_or(version);
        // Cabal normally generates this module.
        let stub = out.join("stub");
        std::fs::create_dir_all(&stub).unwrap();
        let parts = version.replace('.', ",");
        std::fs::write(
            stub.join("Paths_ShellCheck.hs"),
            format!(
                "module Paths_ShellCheck (version) where\n\
                 import Data.Version (Version, makeVersion)\n\
                 version :: Version\nversion = makeVersion [{parts}]\n"
            ),
        )
        .unwrap();
        ghc.arg(format!("-i{}", src.join("src").display()))
            .arg(format!("-i{}", stub.display()));
    } else {
        let envfile = out.join("ghc-env");
        let mut cabal = Command::new(var("CABAL").unwrap_or_else(|| "cabal".into()));
        // The shim imports these as well as ShellCheck; one install solves
        // them together, so they are the versions ShellCheck was built with.
        cabal
            .args(["install", "--lib"])
            .arg(format!("ShellCheck-{version}"))
            .args(SHIM_PACKAGES)
            .arg(format!("--package-env={}", envfile.display()))
            .arg("--force-reinstalls");
        if let Some(g) = var("GHC") {
            cabal.arg(format!("--with-compiler={g}"));
        }
        run(&mut cabal);
        ghc.arg(format!("-package-env={}", envfile.display()))
            .args(["-package", "ShellCheck"]);
        for p in SHIM_PACKAGES {
            ghc.args(["-package", p]);
        }
    }
    ghc.arg(shim);
    run(&mut ghc);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=haskell/ShellcheckShim.hs");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let shim = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("haskell/ShellcheckShim.hs");

    if env::var_os("DOCS_RS").is_some() {
        return;
    }

    let dir = match var("SHELLCHECK_SHIM_LIB") {
        Some(lib) => {
            let lib = PathBuf::from(lib);
            println!("cargo:rerun-if-changed={}", lib.display());
            let dest = out.join(format!("lib{LIB}.a"));
            std::fs::copy(&lib, &dest).unwrap_or_else(|e| fail(&format!("could not copy {}: {e}", lib.display())));
            out.clone()
        }
        None => {
            build(&out, &shim);
            out.clone()
        }
    };

    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static={LIB}");

    // System libraries the GHC runtime and integer library need.
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let libs: Vec<String> = match var("SHELLCHECK_SHIM_LINK_LIBS") {
        Some(l) => l
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        None => match os.as_str() {
            "macos" => ["gmp", "ffi", "iconv", "m", "c++", "framework=Security"]
                .map(String::from)
                .to_vec(),
            "windows" => ["gmp", "ffi", "ws2_32", "winmm", "dbghelp", "ucrt"]
                .map(String::from)
                .to_vec(),
            _ => ["gmp", "ffi", "pthread", "dl", "rt", "m"].map(String::from).to_vec(),
        },
    };
    for l in libs {
        println!("cargo:rustc-link-lib={l}");
    }
    println!("cargo:lib_dir={}", dir.display());

    // GHC's own libraries are usually built without -fPIC, so executables
    // that link them cannot be position-independent. Dependents read this as
    // DEP_SHELLCHECK_SHIM_NO_PIE (see just-shellcheck's build.rs). Set
    // SHELLCHECK_SHIM_PIE=1 if your GHC libraries are PIC.
    let pie_ok = var("SHELLCHECK_SHIM_PIE").is_some_and(|v| v == "1");
    if os == "linux" && !pie_ok {
        println!("cargo:no_pie=1");
        // Covers this crate's own test binaries.
        println!("cargo:rustc-link-arg=-no-pie");
    }
}
