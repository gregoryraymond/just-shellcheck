//! Per-rule tests: detection (positive and negative), the exact fix, and the
//! fix's behaviour checked against the real `just`. One module per lint.

mod support;

mod parser;

mod js001_line_state_lost;
mod js002_positional_without_setting;
mod js003_unquoted_interpolation;
mod js004_noisy_echo;
mod js005_missing_strict_mode;
mod js006_parameter_not_exported;
mod js007_manual_parameter_default;
mod js008_manual_required_check;
mod js009_manual_recipe_call;
mod js010_manual_working_directory;
mod js011_manual_os_detection;
mod js012_manual_path_function;
mod js013_manual_builtin_value;
mod js014_manual_confirm;
mod js015_manual_env_default;
mod js016_script_path_in_recipe;
mod js017_manual_require;
mod js018_manual_env_attribute;
mod js019_manual_argument_pattern;
mod js020_manual_flag;
mod js021_manual_dotenv;
mod js022_manual_ansi_color;
mod js023_interpolation_in_backtick;
mod js024_missing_lint_recipe;
