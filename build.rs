// With the `embedded` feature, the linked ShellCheck library may need a
// non-PIE executable; shellcheck-shim's build script says so.
fn main() {
    println!("cargo:rerun-if-env-changed=DEP_SHELLCHECK_SHIM_NO_PIE");
    if std::env::var("DEP_SHELLCHECK_SHIM_NO_PIE").is_ok_and(|v| v == "1") {
        println!("cargo:rustc-link-arg-bins=-no-pie");
        println!("cargo:rustc-link-arg-tests=-no-pie");
    }
}
