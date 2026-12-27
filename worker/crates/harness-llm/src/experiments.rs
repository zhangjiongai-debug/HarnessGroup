//! Process-local opt-ins. No flag, receipt or local message id enters the provider body.
pub fn enabled(name: &str) -> bool {
    std::env::var_os(format!("HG_CACHE_{name}")).is_some_and(|v| v == "1")
}
