fn main() {
    println!("cargo:rerun-if-env-changed=HARNESS_VERSION");
    println!("cargo:rerun-if-env-changed=HARNESS_BUILD");
    println!("cargo:rerun-if-env-changed=HARNESS_COMMIT");

    let version = std::env::var("HARNESS_VERSION")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let build = std::env::var("HARNESS_BUILD")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "0".to_string());
    let commit = std::env::var("HARNESS_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "dev".to_string());

    println!("cargo:rustc-env=HARNESS_VERSION={version}");
    println!("cargo:rustc-env=HARNESS_BUILD={build}");
    println!("cargo:rustc-env=HARNESS_COMMIT={commit}");
}
