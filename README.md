# just-shellcheck

Run [ShellCheck](https://www.shellcheck.net) on the shell code inside your
[justfiles](https://github.com/casey/just), with diagnostics that point at the
justfile itself, plus clippy-style lints for mistakes that come from how
`just` runs recipes.

```console
$ just-shellcheck
error[JS001[line-state-lost]]: `cd` only changes the directory for this line: just runs each recipe line in a new shell
 --> justfile:8:5 (recipe `build`)
  |
8 |     cd frontend
  |     ^^
  |
  = help: run both in one shell: `cd frontend && npm run build -- --mode {{target}}`
  = note: https://github.com/gregoryraymond/just-shellcheck/blob/main/docs/checks.md#js001

info[SC2086]: Double quote to prevent globbing and word splitting.
  --> justfile:14:13 (recipe `clean`)
   |
14 | 	FILES=$(ls $dir)
   | 	           ^^^^
   |
   = help: a fix is available (run with --fix)
   = note: https://www.shellcheck.net/wiki/SC2086

summary: 1 error, 1 info (2 fixable with `--fix`)
```

It comes as a command-line tool and a VS Code extension.

## What gets checked

| Shell code in a justfile                                   | Checked as                                                                 |
|------------------------------------------------------------|----------------------------------------------------------------------------|
| Linewise recipe lines                                      | One script per line (just runs each line in its own shell), with the `set shell` dialect |
| Shebang recipes (`#!/usr/bin/env bash`)                    | One script; the shebang picks the dialect. Non-shell shebangs (python, ...) are skipped |
| `[script]` / `[script("bash")]` recipes                    | One script, with the attribute's or `set script-interpreter`'s dialect     |
| Backticks (`` x := `git describe` ``, ```` ``` ```` blocks) | One script each                                                            |
| Scripts that recipes run (`./scripts/build.sh`, `bash ci/test`) | The file on disk, as shellcheck normally would (`--no-scripts` to skip) |
| `import` and `mod` files                                   | Followed recursively; imports share settings (`--no-imports` to skip)      |

How just's own syntax is handled:

* `{{ interpolations }}` become same-length placeholder words, so every column
  maps back exactly. Shellcheck's "this expression is constant" warnings caused
  by placeholders are dropped.
* `@` and `-` line prefixes, line continuations, `{{{{` escapes, tabs and
  non-ASCII text all keep exact positions.
* Variables just puts in the environment are declared: `export` assignments,
  `$param` parameters, `set export`, and the names in `.env` with
  `set dotenv-load`.
* `set shell` and `[script(...)]` interpreters other than sh, bash, dash and
  ksh (zsh, fish, pwsh, nu, python) are reported as skipped, not checked.

## Install

Download the prebuilt binary for your system from the
[latest release](https://github.com/gregoryraymond/just-shellcheck/releases/latest)
(Linux, macOS and Windows, x64 and arm64), or let
[cargo-binstall](https://github.com/cargo-bins/cargo-binstall) do it:

```sh
cargo binstall --git https://github.com/gregoryraymond/just-shellcheck just-shellcheck
```

or build it with cargo:

```sh
cargo install --locked --git https://github.com/gregoryraymond/just-shellcheck just-shellcheck
```

It runs the `shellcheck` executable, which must be installed
(`apt install shellcheck`, `brew install shellcheck`, `scoop install shellcheck`,
...), or set `--shellcheck-path` / `SHELLCHECK_PATH`. Alternatively ShellCheck
can be [linked in](#embedded-shellcheck).

## Usage

```sh
just-shellcheck                      # the justfile just would use here
just-shellcheck path/to/justfile dir/
just-shellcheck --fix                # apply fixes that keep the behaviour
just-shellcheck --fix --unsafe-fixes # also apply fixes to review (see below)
just-shellcheck -S warning -e SC2086,noisy-echo
just-shellcheck --format github      # GitHub Actions annotations (also: human, gcc, json)
cat justfile | just-shellcheck --stdin-filename justfile -
just-shellcheck --dump-scripts       # show the scripts that are given to shellcheck
```

Exit status: 0 when there is nothing to report, 1 when there are findings,
2 on errors (for example shellcheck is missing).

### Silencing findings

ShellCheck directives work where you would expect them:

```just
# shellcheck disable=SC2034          <- not attached to a recipe: whole file

# shellcheck disable=SC2086          <- directly above a recipe: that recipe
build:
    # shellcheck disable=SC2046      <- top of a body: the whole recipe
    echo $(ls)
    @# shellcheck disable=SC2086     <- in a body: the next line
    rm $file
```

(`@#` keeps just from echoing the comment line.) Your `.shellcheckrc`
`disable=` and `enable=` lines apply too; `--norc` ignores them.

### just-shellcheck's own lints

Clippy-style checks for just-specific mistakes, and for shell code that
re-implements something just has built in (parameter defaults, dependencies,
`[working-directory]`, `[confirm]`, `[env]`, `[arg(pattern=...)]`, flags,
`require()`, `set dotenv-load`, style constants, `env()`, path, hash and
value functions). Each has a `help:` and, where possible, a fix:

| Code  | Name                         | Group       | Default | Fix              |
|-------|------------------------------|-------------|---------|------------------|
| JS001 | `line-state-lost`            | correctness | deny    | yes              |
| JS002 | `positional-without-setting` | correctness | deny    | yes              |
| JS003 | `unquoted-interpolation`     | pedantic    | allow   | review           |
| JS004 | `noisy-echo`                 | style       | warn    | yes              |
| JS005 | `missing-strict-mode`        | pedantic    | allow   | review           |
| JS006 | `parameter-not-exported`     | correctness | deny    | yes              |
| JS007 | `manual-parameter-default`   | complexity  | warn    | review           |
| JS008 | `manual-required-check`      | complexity  | warn    | review           |
| JS009 | `manual-recipe-call`         | complexity  | warn    | review           |
| JS010 | `manual-working-directory`   | complexity  | warn    | yes (`./dir`), review (`dir`) |
| JS011 | `manual-os-detection`        | complexity  | warn    | help only        |
| JS012 | `manual-path-function`       | complexity  | warn    | review           |
| JS013 | `manual-builtin-value`       | complexity  | warn    | review           |
| JS014 | `manual-confirm`             | complexity  | warn    | help only        |
| JS015 | `manual-env-default`         | pedantic    | allow   | review           |
| JS016 | `script-path-in-recipe`      | correctness | deny    | yes (directory idioms), help only |
| JS017 | `manual-require`             | complexity  | warn    | help only        |
| JS018 | `manual-env-attribute`       | complexity  | warn    | yes, review (`PATH`, `HOME`, ...) |
| JS019 | `manual-argument-pattern`    | complexity  | warn    | help only        |
| JS020 | `manual-flag`                | complexity  | warn    | help only        |
| JS021 | `manual-dotenv`              | complexity  | warn    | help only        |
| JS022 | `manual-ansi-color`          | complexity  | warn    | help only        |
| JS023 | `interpolation-in-backtick`  | correctness | deny    | review           |
| JS024 | `missing-lint-recipe`        | suggestion  | warn    | yes, when picked |

just has no plugin system, so JS024 is the reminder: it points out a
justfile with no recipe that runs just-shellcheck, and its quick fix adds one
(`lint-justfile`), which then shows up in `just --list` for everyone.
Suggestions are shown as info, never fail the run (they do not count toward
the exit status), are not raised by `--deny all`, and are applied only when
picked one at a time, not by `--fix` or "fix all". Turn it off with
`# just-shellcheck: allow(missing-lint-recipe)`.

"yes" fixes are machine-applicable: `--fix` applies them. "review" fixes are
maybe-incorrect: they change what the recipe does for some inputs (each
lint's `--explain` lists which), so they are applied only with
`--fix --unsafe-fixes`, and the human output says so. In JSON every
diagnostic has `"applicability": "machine-applicable"` or
`"maybe-incorrect"`.

Full descriptions: [docs/checks.md](docs/checks.md), or
`just-shellcheck --explain JS001`. Set levels with `-A/--allow`, `-W/--warn`
and `-D/--deny` (a code, name, group, or `all` for every group except
pedantic and suggestion; later flags win), or in the justfile:

```just
# just-shellcheck: allow(noisy-echo) warn(pedantic)
```

Scoping is the same as for shellcheck directives above.

The rules live in the [`just-lints`](crates/just-lints) crate, which has no
I/O and can be used on its own (`just_lints::check_source`). Adding a lint
means writing one function in the group module under `crates/just-lints/src/rules/` and
one entry in `LINTS`; it then appears in `--list-lints`, `--explain`, the
docs and the editor.

Every lint has a test module in
[`crates/just-lints/tests/rules/`](crates/just-lints/tests/rules): detection
cases both ways, the exact text of each fix, and behaviour tests that run the
original and the fixed justfile with the real `just` across arguments
(given, omitted, empty, with spaces or globs), environment variables (set,
unset, empty) and directories, comparing stdout and exit status. For a
maybe-incorrect fix the tests also pin down the inputs where the two differ.
Without `just` on `PATH` those tests are skipped; `JUST_LINTS_REQUIRE_JUST=1`
(set in CI) makes that an error.

## VS Code

The extension in [`editors/vscode`](editors/vscode) lints justfiles as you
type, and offers quick fixes (the suggested fixes, and "disable for this line,
recipe or file"), a "fix all" source action, and a workspace-wide lint command.
It runs the `just-shellcheck` CLI, so install that first. See its
[README](editors/vscode/README.md).

## Embedded ShellCheck

By default just-shellcheck runs the `shellcheck` program. Built with the
`embedded` feature, it links the ShellCheck Haskell library into the binary
instead, so it needs no `shellcheck` at all:

```sh
cargo install --locked --git https://github.com/gregoryraymond/just-shellcheck just-shellcheck --features embedded
just-shellcheck --print-backend      # embedded (linked ShellCheck library) / ShellCheck 0.10.0
```

Releases also carry this build, prebuilt, for Linux (x64 and arm64, glibc
2.34 or later) and macOS (Apple silicon, macOS 15 or later), as
`just-shellcheck-embedded-<target>.tar.gz`. With cargo-binstall:

```sh
cargo binstall --git https://github.com/gregoryraymond/just-shellcheck just-shellcheck \
  --pkg-url '{ repo }/releases/download/v{ version }/{ name }-embedded-{ target }{ archive-suffix }'
```

* Nothing is bundled, unpacked or spawned at run time: ShellCheck runs
  in-process. This avoids the patterns antivirus and endpoint policies flag
  (an executable that writes out and runs another executable).
* All `unsafe` code is in one crate, [`crates/shellcheck-shim`](crates/shellcheck-shim),
  which wraps a small Haskell shim exporting a C interface. The main crate is
  `#![forbid(unsafe_code)]`.
* Building needs GHC. The shim's build script gets ShellCheck from
  `cabal install --lib ShellCheck` (default), from an unpacked source release
  (`SHELLCHECK_SHIM_SOURCE`, no network), or uses a prebuilt
  `libshellcheck_shim.a` (`SHELLCHECK_SHIM_LIB`). See
  [`build.rs`](crates/shellcheck-shim/build.rs) for every knob.
* The binary is bigger (about 40 MB stripped against 2 MB). Built yourself, it
  needs `libgmp` and `libffi` at run time; the prebuilt ones have them linked
  in (`SHELLCHECK_SHIM_LINK_LIBS=static=gmp,static=ffi,...`).
* Output is identical to the `process` backend: the shim uses ShellCheck's own
  `json1` encoding.

> **License note:** ShellCheck is GPL-3.0. A binary built with `embedded`
> links it, so that binary must be distributed under the GPL-3.0. The
> prebuilt embedded archives are, and carry the GPL-3.0 text and a NOTICE
> saying where the source is. The default build only runs `shellcheck` as a
> separate program.

## Development

Everything needed to build and test, including GHC for the embedded feature
and Node for the extension, is described as code in the [`Dockerfile`](Dockerfile)
and used by the [dev container](.devcontainer/devcontainer.json):

```sh
just test            # Rust tests, then the extension's tests against the CLI
just lint            # rustfmt, clippy, and just-shellcheck on its own justfile
just docker          # build and test everything in the toolchain image
```

Code map:

| Path                          | What                                                         |
|-------------------------------|--------------------------------------------------------------|
| `crates/just-lints/src/justfile.rs` | Position-preserving justfile parser                    |
| `crates/just-lints/src/script.rs`   | Shell code to standalone scripts with column maps      |
| `crates/just-lints/src/engine.rs`   | The lint framework: groups, levels, scopes, docs       |
| `crates/just-lints/src/rules/`      | The lints, one module per group                        |
| `crates/just-lints/src/fix.rs`      | Applying fixes                                         |
| `crates/just-lints/tests/rules/`    | Per-lint tests, including behaviour under real `just`  |
| `src/shellcheck.rs`           | Running shellcheck (process or embedded) and mapping results |
| `src/main.rs`, `src/output.rs` | The CLI, output formats                                     |
| `crates/shellcheck-shim/`     | FFI to the ShellCheck Haskell library (all `unsafe` is here) |
| `editors/vscode/`             | The VS Code extension                                        |

## Releasing

1. Bump `version` in `Cargo.toml`, `crates/*/Cargo.toml` and
   `editors/vscode/package.json` (the release checks they agree), run
   `cargo check` to update `Cargo.lock`, and add an entry to
   `editors/vscode/CHANGELOG.md`.
2. Push a `v<version>` tag. The [Release workflow](.github/workflows/release.yml)
   builds the binaries and the extension, makes a GitHub release with them,
   and publishes the extension to the Visual Studio Marketplace (with a
   `VSCE_PAT` repository secret) and Open VSX (with `OVSX_PAT`). A
   marketplace whose secret is missing is skipped with a warning.
3. Then release just-lint, which depends on this extension.

A change to the Release workflow builds everything without releasing, on
the push or pull request, so it is tested before a tag needs it.

## License

just-shellcheck is licensed under either of [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option. `crates/shellcheck-shim` is
GPL-3.0, as it links ShellCheck.
