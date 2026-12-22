//! Shared types for the Material Linux runtime.
//!
//! This crate has no Android dependencies. Every other runtime crate builds on
//! it, including the CLI and the JNI bridge.

pub mod error;
pub mod hash;
pub mod layout;
pub mod progress;

pub use error::{Error, Result};
pub use layout::{validate_instance_name, RuntimeLayout};
pub use progress::{Cancellation, NoProgress, Progress, ProgressEvent, Stage};

/// Version of the runtime that is reported to the UI and stored in instance
/// metadata.
pub const RUNTIME_VERSION: &str = env!("CARGO_PKG_VERSION");

/// CPU architecture the runtime was compiled for.
pub const TARGET_ARCH: &str = std::env::consts::ARCH;
