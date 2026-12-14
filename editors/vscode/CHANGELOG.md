# Changelog

## 0.1.0

- First release: diagnostics for shell code in justfiles, quick fixes, fix-all, workspace lint.
- Fix all (and fix on save) applies only fixes that keep the behaviour; quick fixes that may
  change it are labelled for review.
- Diagnostics for just-shellcheck's own lints (JS001–JS024) alongside ShellCheck's, with
  `justShellcheck.lints` to set their levels and `justShellcheck.enableOptionalChecks` for
  ShellCheck's optional checks.
- Install just-shellcheck and ShellCheck: offers the standard install (needs a `shellcheck`
  on the PATH, which it can install too) or the build with ShellCheck built in, and says
  what each costs before anything runs. With cargo-binstall it downloads a prebuilt binary
  from the GitHub release; otherwise it builds with `cargo install`.
- Shell Linting Status shows what is installed and in use.
- A linter plugin for the just-lint extension (`contributes.justLinters`), for shell recipes.
