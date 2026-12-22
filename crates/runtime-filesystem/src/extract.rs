use flate2::read::GzDecoder;
use runtime_core::{Error, Progress, ProgressEvent, Result, Stage};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use tar::{Archive, EntryType};

/// Options for [`extract_archive`].
#[derive(Debug, Clone)]
pub struct ExtractOptions {
    /// Skip character/block devices and FIFOs instead of failing. Root filesystems
    /// contain them, and an unprivileged process cannot create them.
    pub skip_special_files: bool,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            skip_special_files: true,
        }
    }
}

/// What one extraction did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractSummary {
    pub files: u64,
    pub directories: u64,
    pub symlinks: u64,
    pub hardlinks: u64,
    pub skipped_special: u64,
    pub bytes: u64,
}

/// Extract a `.tar.gz` (or plain `.tar`) archive into `dest`.
///
/// `dest` is created when missing. The archive is read twice for gzip input:
/// once to check that every entry path is safe, and once to unpack. That
/// costs some time on large archives (Arch Linux ARM is about 800 MB) but it
/// means a malicious archive is rejected before anything is written.
pub fn extract_archive(
    archive_path: &Path,
    dest: &Path,
    options: &ExtractOptions,
    progress: &dyn Progress,
) -> Result<ExtractSummary> {
    let compressed = is_gzip(archive_path)?;
    fs::create_dir_all(dest)?;

    // Pass 1: validate every entry before writing anything.
    scan_archive(archive_path, compressed, options, progress)?;

    let file = File::open(archive_path)?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    let mut archive: Archive<Box<dyn Read>> = if compressed {
        Archive::new(Box::new(GzDecoder::new(reader)))
    } else {
        Archive::new(Box::new(reader))
    };
    archive.set_preserve_permissions(true);
    archive.set_overwrite(true);
    archive.set_unpack_xattrs(false);
    archive.set_preserve_mtime(false);

    let mut summary = ExtractSummary::default();
    // Directory permissions are applied last (deepest first) so that
    // read-only directories do not block entries below them.
    let mut dir_modes: Vec<(PathBuf, u32)> = Vec::new();
    let mut seen: u64 = 0;
    let mut last_report: u64 = 0;

    for entry in archive.entries()? {
        if progress.is_cancelled() {
            return Err(Error::Canceled);
        }
        let mut entry = entry?;
        let rel = entry.path()?.into_owned();
        validate_relative_path(&rel)?;
        let mode = entry.header().mode().unwrap_or(0o644) & 0o777;
        let kind = entry.header().entry_type();
        let target = dest.join(&rel);

        if rel.as_os_str().is_empty() || rel == Path::new(".") {
            continue;
        }

        match kind {
            EntryType::Directory => {
                fs::create_dir_all(&target)?;
                dir_modes.push((target, mode));
                summary.directories += 1;
            }
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                // `unpack_in` refuses anything that resolves outside `dest`.
                if !entry.unpack_in(dest)? {
                    return Err(Error::UnsafeArchive(format!(
                        "entry '{}' resolves outside the destination",
                        rel.display()
                    )));
                }
                // Remove setuid/setgid/sticky bits: install must never grant
                // privilege, even when a root backend is used later.
                fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
                summary.files += 1;
                summary.bytes += entry.size();
            }
            EntryType::Symlink => {
                let link = entry
                    .link_name()?
                    .ok_or_else(|| Error::UnsafeArchive(format!("symlink '{}' has no target", rel.display())))?
                    .into_owned();
                if link.as_os_str().is_empty() {
                    return Err(Error::UnsafeArchive(format!(
                        "symlink '{}' has an empty target",
                        rel.display()
                    )));
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                if !entry.unpack_in(dest)? {
                    return Err(Error::UnsafeArchive(format!(
                        "symlink '{}' resolves outside the destination",
                        rel.display()
                    )));
                }
                summary.symlinks += 1;
            }
            EntryType::Link => {
                let link = entry
                    .link_name()?
                    .ok_or_else(|| Error::UnsafeArchive(format!("hardlink '{}' has no target", rel.display())))?
                    .into_owned();
                validate_relative_path(&link)?;
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                if !entry.unpack_in(dest)? {
                    return Err(Error::UnsafeArchive(format!(
                        "hardlink '{}' -> '{}' resolves outside the destination",
                        rel.display(),
                        link.display()
                    )));
                }
                summary.hardlinks += 1;
            }
            EntryType::Char | EntryType::Block | EntryType::Fifo => {
                if options.skip_special_files {
                    summary.skipped_special += 1;
                } else {
                    return Err(Error::Unsupported(format!(
                        "special file '{}' cannot be extracted without privileges",
                        rel.display()
                    )));
                }
            }
            other => {
                if options.skip_special_files {
                    summary.skipped_special += 1;
                } else {
                    return Err(Error::Unsupported(format!(
                        "unsupported tar entry type {:?} at '{}'",
                        other,
                        rel.display()
                    )));
                }
            }
        }

        seen += 1;
        if seen - last_report >= 256 {
            progress.report(ProgressEvent::new(
                Stage::Extract,
                summary.bytes,
                None,
                format!("extracting {} entries", seen),
            ));
            last_report = seen;
        }
    }

    dir_modes.sort_by_key(|(p, _)| std::cmp::Reverse(p.components().count()));
    for (dir, mode) in dir_modes {
        fs::set_permissions(&dir, fs::Permissions::from_mode(mode))?;
    }

    progress.report(ProgressEvent::new(
        Stage::Extract,
        summary.bytes,
        Some(summary.bytes),
        format!("extracted {} files", summary.files),
    ));
    Ok(summary)
}

/// First pass: reject unsafe paths before writing anything.
fn scan_archive(
    archive_path: &Path,
    compressed: bool,
    options: &ExtractOptions,
    progress: &dyn Progress,
) -> Result<()> {
    let file = File::open(archive_path)?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    let mut archive: Archive<Box<dyn Read>> = if compressed {
        Archive::new(Box::new(GzDecoder::new(reader)))
    } else {
        Archive::new(Box::new(reader))
    };
    for entry in archive.entries()? {
        if progress.is_cancelled() {
            return Err(Error::Canceled);
        }
        let entry = entry?;
        let rel = entry.path()?.into_owned();
        validate_relative_path(&rel)?;
        let kind = entry.header().entry_type();
        match kind {
            EntryType::Link => {
                let link = entry
                    .link_name()?
                    .ok_or_else(|| Error::UnsafeArchive(format!("hardlink '{}' has no target", rel.display())))?;
                validate_relative_path(&link)?;
            }
            EntryType::Symlink => {
                let link = entry
                    .link_name()?
                    .ok_or_else(|| Error::UnsafeArchive(format!("symlink '{}' has no target", rel.display())))?;
                if link.as_os_str().is_empty() {
                    return Err(Error::UnsafeArchive(format!(
                        "symlink '{}' has an empty target",
                        rel.display()
                    )));
                }
            }
            EntryType::Char | EntryType::Block | EntryType::Fifo => {
                if !options.skip_special_files {
                    return Err(Error::Unsupported(format!(
                        "special file '{}' in archive",
                        rel.display()
                    )));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn is_gzip(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    let mut magic = [0u8; 2];
    let n = file.read(&mut magic)?;
    Ok(n == 2 && magic == [0x1f, 0x8b])
}

/// A tar entry path must be relative and must not contain `..`.
///
/// Leading `./` components and interior `.` components are allowed and are
/// removed by callers through [`Path::components`].
pub fn validate_relative_path(path: &Path) -> Result<()> {
    let mut depth: i32 = 0;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::UnsafeArchive(format!(
                    "entry '{}' is not a relative path inside the root filesystem",
                    path.display()
                )));
            }
        }
    }
    let _ = depth;
    Ok(())
}

/// Normalize an entry path by dropping `.` components.
pub fn normalize_relative(path: &Path) -> Option<PathBuf> {
    let mut out = VecDeque::new();
    for comp in path.components() {
        match comp {
            Component::Normal(c) => out.push_back(c.to_os_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.is_empty() {
        return None;
    }
    let mut result = PathBuf::new();
    for c in out {
        result.push(c);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CancelNow;

    impl Progress for CancelNow {
        fn report(&self, _event: ProgressEvent) {}
        fn is_cancelled(&self) -> bool {
            true
        }
    }

    fn write_test_archive(path: &Path) {
        let file = std::fs::File::create(path).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(6);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "etc/os-release", &b"ID=x\n\n"[..])
            .unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn cancelled_extraction_returns_canceled_error() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("rootfs.tar.gz");
        write_test_archive(&archive);
        let out = dir.path().join("out");
        let err = extract_archive(&archive, &out, &ExtractOptions::default(), &CancelNow).unwrap_err();
        assert!(matches!(err, Error::Canceled));
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in ["/etc/passwd", "../escape", "a/../../b", "a/../b", "./../x"] {
            assert!(validate_relative_path(Path::new(bad)).is_err(), "{bad}");
        }
        for good in ["etc/passwd", "./usr/bin/sh", "a/./b", "root"] {
            assert!(validate_relative_path(Path::new(good)).is_ok(), "{good}");
        }
    }
}
