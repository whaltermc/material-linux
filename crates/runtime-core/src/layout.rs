use crate::{Error, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Directory layout owned by the runtime under one data root.
///
/// On Android the data root is the app-private files directory. Nothing
/// outside it is written, except explicit bind mounts that the user enables.
#[derive(Debug, Clone)]
pub struct RuntimeLayout {
    data_root: PathBuf,
}

impl RuntimeLayout {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
        }
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.data_root.join("instances")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.data_root.join("cache")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.cache_dir().join("downloads")
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.data_root.join("tmp")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_root.join("backups")
    }

    pub fn config_dir(&self) -> PathBuf {
        self.data_root.join("config")
    }

    pub fn runs_dir(&self) -> PathBuf {
        self.data_root.join("runs")
    }

    /// Directory of one installed distribution.
    pub fn instance_dir(&self, name: &str) -> Result<PathBuf> {
        validate_instance_name(name)?;
        Ok(self.instances_dir().join(name))
    }

    /// Root filesystem (`/` of the guest) of one installed distribution.
    pub fn rootfs_dir(&self, name: &str) -> Result<PathBuf> {
        Ok(self.instance_dir(name)?.join("rootfs"))
    }

    pub fn metadata_path(&self, name: &str) -> Result<PathBuf> {
        Ok(self.instance_dir(name)?.join("instance.json"))
    }

    /// Generated `resolv.conf` that is bind-mounted over `/etc/resolv.conf`.
    /// Android does not provide `/etc/resolv.conf`, so the (unprivileged)
    /// session binds this file instead.
    pub fn resolv_conf_path(&self, name: &str) -> Result<PathBuf> {
        Ok(self.instance_dir(name)?.join("resolv.conf"))
    }

    pub fn ensure_base_dirs(&self) -> Result<()> {
        for dir in [
            self.data_root.clone(),
            self.instances_dir(),
            self.downloads_dir(),
            self.tmp_dir(),
            self.backups_dir(),
            self.config_dir(),
            self.runs_dir(),
        ] {
            fs::create_dir_all(&dir)?;
        }
        Ok(())
    }

    /// Free bytes on the filesystem that holds the data root.
    pub fn free_bytes(&self) -> Option<u64> {
        crate::layout::free_bytes_at(&self.data_root)
    }
}

/// Instance names become directory names, so they are checked strictly.
pub fn validate_instance_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !name.starts_with('-');
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!(
            "instance name '{name}' must use 1-40 letters, digits, '-' or '_' and must not start with '-'"
        )))
    }
}

/// Free bytes on the filesystem that contains `path`.
pub fn free_bytes_at(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    // statvfs needs an existing path, so fall back to the nearest parent.
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            return None;
        }
    }
    let c_path = CString::new(probe.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    Some(stat.f_bavail as u64 * stat.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_reasonable_names() {
        for name in ["arch", "ubuntu-24", "My_Distro_1"] {
            assert!(validate_instance_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn rejects_path_like_names() {
        for name in ["", "..", "a/b", "/abs", "-flag", "has space", "x".repeat(41).as_str()] {
            assert!(validate_instance_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn instance_paths_stay_inside_data_root() {
        let layout = RuntimeLayout::new("/data/data/example/files");
        let dir = layout.instance_dir("arch").unwrap();
        assert!(dir.starts_with(layout.data_root()));
        assert!(layout.instance_dir("../x").is_err());
    }
}
