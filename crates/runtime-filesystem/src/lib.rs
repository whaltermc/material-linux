//! Filesystem helpers for Linux root filesystems.
//!
//! * [`extract`] unpacks root filesystem archives without trusting their
//!   contents: no path may escape the destination, special device files are
//!   skipped, and setuid/setgid/sticky bits are removed.
//! * [`backup`] creates and restores `.tar.gz` backups of an instance.
//! * [`ops`] has small helpers for size reports and safe deletion.

pub mod backup;
pub mod extract;
pub mod ops;

pub use backup::{create_backup_archive, BackupSummary};
pub use extract::{extract_archive, ExtractOptions, ExtractSummary};
pub use ops::{dir_size, remove_dir_all, total_size};
