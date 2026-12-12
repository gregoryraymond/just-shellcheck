//! The rule sets, one module per group. To add a lint, write its check
//! function and `Lint` constant in the module of its group, then list it in
//! [`LINTS`]. Codes are never reused.

mod complexity;
mod correctness;
mod pedantic;
mod style;
mod suggestion;
mod util;

use crate::engine::Lint;
pub(crate) use suggestion::runs_just_shellcheck;

/// Every lint, in code order.
pub static LINTS: &[Lint] = &[
    correctness::LINE_STATE_LOST,
    correctness::POSITIONAL_WITHOUT_SETTING,
    pedantic::UNQUOTED_INTERPOLATION,
    style::NOISY_ECHO,
    pedantic::MISSING_STRICT_MODE,
    correctness::PARAMETER_NOT_EXPORTED,
    complexity::MANUAL_PARAMETER_DEFAULT,
    complexity::MANUAL_REQUIRED_CHECK,
    complexity::MANUAL_RECIPE_CALL,
    complexity::MANUAL_WORKING_DIRECTORY,
    complexity::MANUAL_OS_DETECTION,
    complexity::MANUAL_PATH_FUNCTION,
    complexity::MANUAL_BUILTIN_VALUE,
    complexity::MANUAL_CONFIRM,
    pedantic::MANUAL_ENV_DEFAULT,
    correctness::SCRIPT_PATH_IN_RECIPE,
    complexity::MANUAL_REQUIRE,
    complexity::MANUAL_ENV_ATTRIBUTE,
    complexity::MANUAL_ARGUMENT_PATTERN,
    complexity::MANUAL_FLAG,
    complexity::MANUAL_DOTENV,
    complexity::MANUAL_ANSI_COLOR,
    correctness::INTERPOLATION_IN_BACKTICK,
    suggestion::MISSING_LINT_RECIPE,
];
