# just-shellcheck for VS Code

ShellCheck and clippy-style lints for the shell code inside justfiles: recipe
lines, shebang and `[script]` recipes, and backticks. Problems are shown at
their exact place in the justfile.

## Requirements

Install the CLI, which this extension runs:

```sh
cargo install just-shellcheck                      # needs `shellcheck` installed
cargo install just-shellcheck --features embedded  # or: ShellCheck linked in (needs GHC to build)
```

If it is not on your `PATH`, set `justShellcheck.executablePath`.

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
