use flate2::write::GzEncoder;
use flate2::Compression;
use runtime_core::{Progress, ProgressEvent, Result, Stage};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use tar::{Builder, HeaderMode};
use walkdir::WalkDir;

/// Top-level directories that are never included in a backup. They are
/// runtime mount points, not user data.
pub const SKIPPED_TOP_LEVEL: &[&str] = &["proc", "sys", "dev"];

/// Result of creating a backup archive.
#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub archive: PathBuf,
    pub bytes_written: u64,
    pub entries: u64,
}

/// Pack the contents of `source_root` into a gzip-compressed tar archive.
///
/// The archive is written to `<archive_path>.part` first and renamed at the
/// end. `proc`, `sys` and `dev` at the top level are skipped.
pub fn create_backup_archive(
    source_root: &Path,
    archive_path: &Path,
    progress: &dyn Progress,
) -> Result<BackupSummary> {
    if let Some(parent) = archive_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = {
        let mut name = archive_path.as_os_str().to_os_string();
        name.push(".part");
        PathBuf::from(name)
    };
    let file = File::create(&part)?;
    let encoder = GzEncoder::new(BufWriter::with_capacity(256 * 1024, file), Compression::default());
    let mut builder = Builder::new(encoder);
    builder.mode(HeaderMode::Complete);
    builder.follow_symlinks(false);

    let mut entries: u64 = 0;
    let walker = WalkDir::new(source_root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 1 {
                if let Some(name) = e.file_name().to_str() {
                    return !SKIPPED_TOP_LEVEL.contains(&name);
                }
            }
            true
        });

    for entry in walker {
        if progress.is_cancelled() {
            drop(builder);
            let _ = std::fs::remove_file(&part);
            return Err(runtime_core::Error::Canceled);
        }
        let entry = entry.map_err(|e| {
            runtime_core::Error::Io(std::io::Error::other(format!("walking rootfs: {e}")))
        })?;
        let path = entry.path();
        if path == source_root {
            continue;
        }
        let rel = path.strip_prefix(source_root).map_err(|_| {
            runtime_core::Error::Io(std::io::Error::other("path escaped rootfs during backup"))
        })?;
        builder
            .append_path_with_name(path, rel)
            .map_err(|e| runtime_core::Error::Io(std::io::Error::other(format!("archiving {}: {e}", rel.display()))))?;
        entries += 1;
        if entries % 512 == 0 {
            progress.report(ProgressEvent::new(
                Stage::Backup,
                entries,
                None,
                format!("archived {entries} entries"),
            ));
        }
    }

    let encoder = builder
        .into_inner()
        .map_err(|e| runtime_core::Error::Io(std::io::Error::other(format!("finishing archive: {e}"))))?;
    let mut file = encoder
        .finish()
        .map_err(|e| runtime_core::Error::Io(std::io::Error::other(format!("finishing gzip: {e}"))))?
        .into_inner()
        .map_err(|e| runtime_core::Error::Io(e.into_error()))?;
    use std::io::Write;
    file.flush()?;
    file.sync_all()?;
    drop(file);

    if archive_path.exists() {
        let _ = std::fs::remove_file(archive_path);
    }
    std::fs::rename(&part, archive_path)?;
    let bytes_written = std::fs::metadata(archive_path)?.len();

    progress.report(ProgressEvent::new(
        Stage::Backup,
        bytes_written,
        Some(bytes_written),
        format!("backup written: {entries} entries"),
    ));

    Ok(BackupSummary {
        archive: archive_path.to_path_buf(),
        bytes_written,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_skips_runtime_dirs_and_keeps_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("rootfs");
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::create_dir_all(root.join("proc")).unwrap();
        std::fs::write(root.join("etc/hostname"), b"material-linux").unwrap();
        std::fs::write(root.join("proc/version"), b"should be skipped").unwrap();
        std::os::unix::fs::symlink("/etc/hostname", root.join("hostname-link")).unwrap();

        let archive = dir.path().join("backups/test.tar.gz");
        let summary = create_backup_archive(&root, &archive, &runtime_core::NoProgress).unwrap();
        assert!(summary.bytes_written > 0);
        assert!(archive.is_file());
        assert!(!dir.path().join("backups/test.tar.gz.part").exists());

        // Extract and check contents.
        let out = dir.path().join("out");
        let extract_summary = crate::extract::extract_archive(
            &archive,
            &out,
            &crate::extract::ExtractOptions::default(),
            &runtime_core::NoProgress,
        )
        .unwrap();
        assert_eq!(std::fs::read(out.join("etc/hostname")).unwrap(), b"material-linux");
        assert!(!out.join("proc/version").exists());
        assert_eq!(
            std::fs::read_link(out.join("hostname-link")).unwrap(),
            PathBuf::from("/etc/hostname")
        );
        assert_eq!(extract_summary.symlinks, 1);
    }
}
