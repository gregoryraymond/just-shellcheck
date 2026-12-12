# just-shellcheck for VS Code

ShellCheck and clippy-style lints for the shell code inside justfiles: recipe
lines, shebang and `[script]` recipes, and backticks. Problems are shown at
their exact place in the justfile.

## Installing just-shellcheck

This extension runs the `just-shellcheck` program. Run **just-shellcheck:
Install just-shellcheck and ShellCheck** (or use the button in
[just-lint](https://github.com/gregoryraymond/just-lint)) and choose how it
gets ShellCheck, which does the shell checks:

| | Standard (recommended) | ShellCheck built in |
|---|---|---|
| Command | `cargo install --locked --git https://github.com/gregoryraymond/just-shellcheck just-shellcheck` | the same, with `--features embedded` |
| Install time | a few minutes | 10-30 minutes the first time |
| Also needs | the `shellcheck` program, offered next through your package manager (`brew`, `winget`, `scoop`, `choco`, `apt-get`, `dnf`, `pacman`, `zypper`, `apk`) | GHC and cabal at build time (about 2-3 GB, from [ghcup](https://www.haskell.org/ghcup/)); ShellCheck and about 40 Haskell packages are compiled |
| Afterwards | keep `shellcheck` installed and up to date | nothing else to install |
| Platforms | everywhere ShellCheck runs | tested on Linux |

Every command is shown before it runs, in a terminal you can watch. Both
need Rust's `cargo` ([rustup.rs](https://rustup.rs)). Without ShellCheck,
only just-shellcheck's own just lints run. If `just-shellcheck` is not on
your `PATH`, set `justShellcheck.executablePath`.

Planned: prebuilt releases with ShellCheck built in, installed with
[cargo-binstall](https://github.com/cargo-bins/cargo-binstall), so the
built-in option no longer needs the Haskell toolchain.

## A just-lint linter plugin

This extension is the shell linter plugin for
[just-lint](https://github.com/gregoryraymond/just-lint), which shows each
recipe's findings in its structured justfile view. It declares itself under
`contributes.justLinters` in `package.json`: it covers recipes run by `sh`,
`bash`, `dash`, `ksh` and `busybox`, publishes diagnostics with the sources
`shellcheck` and `just-shellcheck`, and provides the `justShellcheck.status`,
`justShellcheck.install` and `justShellcheck.lint` commands.

## Features

* Lints `justfile`, `Justfile`, `.justfile` and `*.just` files as you type (or on save).
* Quick fixes: apply the suggested fix, or disable a check for a line, a recipe or the file.
  Fixes that can change behaviour for some inputs are titled
  "Fix (review: may change behaviour)" and are never the preferred fix.
* **Fix all**: the `just-shellcheck: Apply All Suggested Fixes` command, or on save with
  `"editor.codeActionsOnSave": { "source.fixAll.justShellcheck": "explicit" }`. Like
  `just-shellcheck --fix`, it applies only the fixes that keep the behaviour.
* `just-shellcheck: Lint All Justfiles in Workspace`.
* Codes link to the ShellCheck wiki or the just-shellcheck lint reference.

Works alongside a just syntax-highlighting extension; this one only adds diagnostics.

## Settings

| Setting                                | Default             | Description |
|----------------------------------------|---------------------|-------------|
| `justShellcheck.enable`                | `true`              | Lint justfiles. |
| `justShellcheck.executablePath`        | `"just-shellcheck"` | The CLI. |
| `justShellcheck.shellcheckPath`        | `""`                | The `shellcheck` executable; empty uses `PATH` or the embedded library. |
| `justShellcheck.run`                   | `"onType"`          | `onType` or `onSave`. |
| `justShellcheck.debounceMs`            | `300`               | Delay before linting while typing. |
| `justShellcheck.severity`              | `"style"`           | Minimum severity. |
| `justShellcheck.exclude`               | `[]`                | Codes or lint names to ignore (`SC2086`, `noisy-echo`). |
| `justShellcheck.enableOptionalChecks`  | `[]`                | Optional ShellCheck checks. |
| `justShellcheck.lints`                 | `{}`                | Lint levels, e.g. `{ "pedantic": "warn", "noisy-echo": "allow" }`. |
| `justShellcheck.extraArgs`             | `[]`                | More CLI arguments. |

## Development

```sh
cargo build                  # at the repository root; the tests use target/debug/just-shellcheck
cd editors/vscode
npm ci && npm test
npx vsce package --no-dependencies
```

Press F5 in VS Code with this folder open to start an Extension Development Host.
