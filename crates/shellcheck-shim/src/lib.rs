//! Safe bindings to ShellCheck, linked into the process.
//!
//! ShellCheck is a Haskell library. `haskell/ShellcheckShim.hs` exports three C
//! functions from it, and `build.rs` compiles the shim with GHC into a static
//! library that holds ShellCheck, its dependencies and the GHC runtime. This
//! crate is the only place that calls into it, so all `unsafe` code of
//! just-shellcheck lives here.
//!
//! No executable is bundled, extracted or spawned: checks run in-process.
//!
//! ```no_run
//! let out = shellcheck_shim::check(&shellcheck_shim::Request {
//!     severity: "style".into(),
//!     exclude: vec![],
//!     enable: vec![],
//!     files: vec![shellcheck_shim::File {
//!         name: "a.sh".into(),
//!         script: "#!/bin/sh\necho $1\n".into(),
//!     }],
//! }).unwrap();
//! assert!(out.contains("SC2086") || out.contains("2086"));
//! ```

use serde::Serialize;
use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt;
use std::sync::{Mutex, Once};

/// A script to check. `name` is reported back in the `file` field.
#[derive(Debug, Clone, Serialize)]
pub struct File {
    pub name: String,
    pub script: String,
}

/// What to check, mirroring shellcheck's command-line options.
#[derive(Debug, Clone, Serialize)]
pub struct Request {
    /// Minimum severity: `error`, `warning`, `info` or `style`.
    pub severity: String,
    /// Codes to exclude (2086 for SC2086).
    pub exclude: Vec<u32>,
    /// Optional checks to enable, as for `shellcheck --enable`.
    pub enable: Vec<String>,
    pub files: Vec<File>,
}

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShellCheck: {}", self.0)
    }
}

impl std::error::Error for Error {}

unsafe extern "C" {
    fn hs_init(argc: *mut c_int, argv: *mut *mut *mut c_char);
    fn shim_check(request: *const c_char) -> *mut c_char;
    fn shim_version() -> *mut c_char;
    fn shim_free(p: *mut c_char);
}

static INIT: Once = Once::new();
/// The GHC runtime is linked non-threaded: serialise all calls into it.
static LOCK: Mutex<()> = Mutex::new(());

fn init() {
    INIT.call_once(|| {
        // hs_init keeps pointers into argv for the life of the runtime, so give
        // it storage that is never freed. hs_exit is never called: the runtime
        // cannot be started again afterwards, and the OS reclaims everything
        // at exit.
        let arg0: &'static mut [u8] = Box::leak(Box::new(*b"shellcheck-shim\0"));
        let argv: &'static mut [*mut c_char; 2] =
            Box::leak(Box::new([arg0.as_mut_ptr().cast::<c_char>(), std::ptr::null_mut()]));
        let mut argc: c_int = 1;
        let mut argv_ptr: *mut *mut c_char = argv.as_mut_ptr();
        // SAFETY: argc/argv point to valid, NUL-terminated, 'static storage,
        // and Once guarantees the runtime is initialised exactly once.
        unsafe { hs_init(&mut argc, &mut argv_ptr) };
    });
}

/// Copy and free a string returned by the shim.
///
/// # Safety
/// `p` must be null or a pointer returned by a `shim_*` function that has not
/// been freed yet.
unsafe fn take(p: *mut c_char) -> Result<String, Error> {
    if p.is_null() {
        return Err(Error("the library returned no result".into()));
    }
    // SAFETY: the shim returns a NUL-terminated buffer from malloc.
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    // SAFETY: `p` came from the shim and is freed exactly once, here.
    unsafe { shim_free(p) };
    Ok(s)
}

/// Check scripts. Returns the same JSON as `shellcheck --format=json1`.
pub fn check(request: &Request) -> Result<String, Error> {
    init();
    let json = serde_json::to_string(request).map_err(|e| Error(e.to_string()))?;
    let input = CString::new(json).map_err(|_| Error("scripts must not contain NUL bytes".into()))?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: `input` is a valid C string that outlives the call; the runtime
    // is initialised and calls are serialised by LOCK.
    let out = unsafe { take(shim_check(input.as_ptr()))? };
    match out.strip_prefix("error: ") {
        Some(err) => Err(Error(err.to_string())),
        None => Ok(out),
    }
}

/// Version of the linked ShellCheck library.
pub fn version() -> String {
    init();
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: as in `check`.
    unsafe { take(shim_version()) }.unwrap_or_else(|_| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(script: &str) -> Request {
        Request {
            severity: "style".into(),
            exclude: vec![],
            enable: vec![],
            files: vec![File {
                name: "t.sh".into(),
                script: script.into(),
            }],
        }
    }

    #[test]
    fn finds_unquoted_variable() {
        let out = check(&req("#!/bin/sh\n\techo $1\n")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let c = &v["comments"][0];
        assert_eq!(c["code"], 2086);
        assert_eq!(c["file"], "t.sh");
        // Tabs count as one column, as in json1.
        assert_eq!(c["column"], 7);
    }

    #[test]
    fn honours_exclude_and_severity() {
        let mut r = req("#!/bin/sh\necho $1\n");
        r.exclude = vec![2086];
        let out = check(&r).unwrap();
        assert!(!out.contains("2086"), "{out}");
        let mut r = req("#!/bin/sh\necho $1\n");
        r.severity = "error".into();
        assert!(!check(&r).unwrap().contains("2086"));
    }

    #[test]
    fn many_calls_and_version() {
        for _ in 0..20 {
            check(&req("#!/bin/bash\nx=1\n")).unwrap();
        }
        assert!(version().starts_with('0'));
    }
}
