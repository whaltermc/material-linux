use runtime_core::Result;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use walkdir::WalkDir;

/// Total size of all regular files below `root`. Symlinks are not followed.
pub fn dir_size(root: &Path) -> Result<u64> {
    if !root.exists() {
        return Ok(0);
    }
    let mut total = 0u64;
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                total += meta.len();
            }
        }
    }
    Ok(total)
}

/// Sum of [`dir_size`] over several paths.
pub fn total_size<P: AsRef<Path>>(roots: &[P]) -> Result<u64> {
    let mut total = 0;
    for root in roots {
        total += dir_size(root.as_ref())?;
    }
    Ok(total)
}

/// Remove a directory tree even when it contains read-only directories.
///
/// Root filesystems often have directories without write permission; plain
/// `remove_dir_all` fails on those when they are owned by the current user.
pub fn remove_dir_all(root: &Path) -> Result<()> {
    if !root.exists() && fs::symlink_metadata(root).is_err() {
        return Ok(());
    }
    make_writable(root);
    match fs::remove_dir_all(root) {
        Ok(()) => Ok(()),
        Err(first) => {
            // Second attempt after a full pass that also fixes nested modes.
            make_writable_recursive(root);
            fs::remove_dir_all(root).map_err(|_| first.into())
        }
    }
}

fn make_writable(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.is_dir() && !meta.file_type().is_symlink() {
            let mode = meta.permissions().mode();
            if mode & 0o700 != 0o700 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
            }
        }
    }
}

fn make_writable_recursive(root: &Path) {
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        make_writable(entry.path());
    }
}

/// Create a directory and all missing parents.
pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    Ok(())
}

/// Copy a regular file and its permissions.
pub fn copy_file(from: &Path, to: &Path) -> Result<u64> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(fs::copy(from, to)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_readonly_removal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("rootfs");
        fs::create_dir_all(root.join("a/locked")).unwrap();
        fs::write(root.join("a/file"), b"12345").unwrap();
        fs::write(root.join("a/locked/x"), b"678").unwrap();
        assert_eq!(dir_size(&root).unwrap(), 8);

        fs::set_permissions(root.join("a/locked"), fs::Permissions::from_mode(0o555)).unwrap();
        fs::set_permissions(root.join("a"), fs::Permissions::from_mode(0o555)).unwrap();
        remove_dir_all(&root).unwrap();
        assert!(!root.exists());
    }
}
