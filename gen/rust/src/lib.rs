#![allow(clippy::all)]
#![allow(warnings)]

pub mod harness {
    pub mod v1 {
        include!("pb/harness/v1/harness.v1.rs");
    }
}

pub const API_VERSION: &str = "v1.0.0";
pub const MIN_COMPATIBLE_VERSION: &str = "v1.0.0";
