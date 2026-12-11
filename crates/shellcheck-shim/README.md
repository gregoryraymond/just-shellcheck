# shellcheck-shim

Safe Rust bindings to [ShellCheck](https://www.shellcheck.net), linked into the
process: no `shellcheck` executable is needed, bundled or spawned.

ShellCheck is a Haskell library. `haskell/ShellcheckShim.hs` exports a small C
interface from it (JSON in, ShellCheck's `json1` JSON out), and `build.rs`
compiles it with GHC into one static archive holding ShellCheck, its
dependencies and the GHC runtime. This crate is the only place that calls it,
so it holds all the `unsafe` code.

```rust
let json1 = shellcheck_shim::check(&shellcheck_shim::Request {
    severity: "style".into(),
    exclude: vec![],
    enable: vec![],
    files: vec![shellcheck_shim::File { name: "a.sh".into(), script: "#!/bin/sh\necho $1\n".into() }],
})?;
```

## Building

Needs GHC. Where ShellCheck comes from:

| Variable                             | Effect |
|--------------------------------------|--------|
| *(none)*                             | `cabal install --lib ShellCheck-0.10.0` into a package environment in `OUT_DIR` (Hackage, signature-checked by cabal) |
| `SHELLCHECK_SHIM_SOURCE=dir`         | Compile an unpacked ShellCheck source release against the packages GHC already has (e.g. Debian/Ubuntu `libghc-*-dev`); no network |
| `SHELLCHECK_SHIM_LIB=file.a`         | Link a prebuilt `libshellcheck_shim.a`; no GHC |
| `GHC`, `CABAL`                       | Programs to use |
| `SHELLCHECK_SHIM_VERSION`            | ShellCheck version for the cabal route |
| `SHELLCHECK_SHIM_GHC_FLAGS`          | Extra flags for `ghc` |
| `SHELLCHECK_SHIM_LINK_LIBS`          | System libraries to link instead of the defaults (Linux: `gmp,ffi,pthread,dl,rt,m`) |
| `SHELLCHECK_SHIM_PIE=1`              | Your GHC libraries are `-fPIC`; don't link executables with `-no-pie` |

Distribution GHC libraries are usually not position-independent, so on Linux
the build script asks dependents to link with `-no-pie` (through the
`DEP_SHELLCHECK_SHIM_NO_PIE` metadata; see just-shellcheck's `build.rs`).

The repository's `Dockerfile` has a toolchain that builds this crate.

## License

GPL-3.0, like ShellCheck, which it links.
