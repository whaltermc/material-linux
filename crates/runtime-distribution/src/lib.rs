//! Distribution manager: install, update planning, backup, restore, remove and
//! storage reports for Linux root filesystems.
//!
//! Security properties:
//!
//! * Downloads must use HTTPS and must match the pinned SHA-256 and size in
//!   [`catalog`].
//! * Archives are extracted with [`runtime_filesystem::extract_archive`],
//!   which rejects escaping paths and strips setuid/setgid/sticky bits.
//! * No install script from the archive is executed. Installation only
//!   unpacks files.
//! * Every instance lives in its own directory under `<data_root>/instances`.

pub mod catalog;

use runtime_core::{
    hash::sha256_file, Error, NoProgress, Progress, ProgressEvent, Result, RuntimeLayout, Stage,
};
use runtime_filesystem::{
    backup::create_backup_archive, extract::extract_archive, ops::remove_dir_all, ExtractOptions,
};
use runtime_network::{download_to_file, DownloadOptions};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use catalog::{catalog, find, Artifact, DistributionSpec};

/// Default DNS servers written to the generated `resolv.conf`.
pub const DEFAULT_NAMESERVERS: &[&str] = &["1.1.1.1", "8.8.8.8"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallSource {
    /// Installed from the pinned catalog.
    Catalog,
    /// Imported or restored from a local archive.
    Imported,
}

/// Metadata stored in `<instance>/instance.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledDistro {
    pub name: String,
    pub distro_id: String,
    pub distro_name: String,
    pub release: String,
    pub version: String,
    pub installed_at_unix: u64,
    pub archive_sha256: String,
    pub archive_bytes: u64,
    pub source: InstallSource,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstanceUsage {
    pub name: String,
    pub distro_id: String,
    pub rootfs_bytes: u64,
    pub backup_bytes: u64,
    pub metadata: InstalledDistro,
}

#[derive(Debug, Clone, Serialize)]
pub struct StorageReport {
    pub data_root: PathBuf,
    pub total_instances_bytes: u64,
    pub rootfs_bytes: u64,
    pub backups_bytes: u64,
    pub cache_bytes: u64,
    pub free_bytes: Option<u64>,
    pub instances: Vec<InstanceUsage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupInfo {
    pub instance: String,
    pub archive: PathBuf,
    pub sha256: String,
    pub bytes: u64,
    pub created_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdatePlan {
    pub instance: String,
    pub distro_id: String,
    pub command: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub instance: String,
    pub rootfs_present: bool,
    pub os_release: Option<String>,
    pub shell_path: Option<String>,
    pub shell_present: bool,
    pub matches_catalog_artifact: Option<bool>,
}

/// Manages installed distributions under one data root.
#[derive(Debug, Clone)]
pub struct DistributionManager {
    layout: RuntimeLayout,
}

impl DistributionManager {
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            layout: RuntimeLayout::new(data_root),
        }
    }

    pub fn layout(&self) -> &RuntimeLayout {
        &self.layout
    }

    /// Supported distributions.
    pub fn catalog(&self) -> &'static [DistributionSpec] {
        catalog()
    }

    /// Install a distribution from the catalog.
    pub fn install(
        &self,
        distro_id: &str,
        instance: &str,
        progress: &dyn Progress,
    ) -> Result<InstalledDistro> {
        let spec = find(distro_id)
            .ok_or_else(|| Error::NotFound(format!("unknown distribution '{distro_id}'")))?;
        let instance_dir = self.layout.instance_dir(instance)?;
        self.layout.ensure_base_dirs()?;
        if instance_dir.exists() {
            return Err(Error::AlreadyExists(format!(
                "instance '{instance}' already exists"
            )));
        }

        if let Some(free) = self.layout.free_bytes() {
            let need = spec.required_space_bytes();
            if free < need {
                return Err(Error::NotEnoughSpace {
                    path: self.layout.data_root().to_path_buf(),
                    need_mb: need / (1024 * 1024),
                    free_mb: free / (1024 * 1024),
                });
            }
        }

        let cache_path = self.layout.downloads_dir().join(spec.artifact.file_name);
        let options = DownloadOptions {
            expected_sha256: Some(spec.artifact.sha256.to_string()),
            expected_size: Some(spec.artifact.size_bytes),
            max_bytes: Some(spec.artifact.size_bytes.saturating_add(1)),
        };
        let downloaded = download_to_file(spec.artifact.url, &cache_path, &options, progress)?;

        let result = self.install_extracted(
            instance,
            &instance_dir,
            &downloaded.path,
            distro_id,
            spec.name,
            spec.release,
            spec.version,
            &downloaded.sha256,
            downloaded.size,
            InstallSource::Catalog,
            progress,
        );
        // The archive is no longer needed once extraction succeeded.
        if result.is_ok() {
            let _ = fs::remove_file(&cache_path);
        }
        result
    }

    /// Install from a local archive (import or test path). When `distro_id` is
    /// `None` the distribution is read from `etc/os-release` in the archive.
    pub fn import_archive(
        &self,
        instance: &str,
        archive: &Path,
        expected_sha256: Option<&str>,
        progress: &dyn Progress,
    ) -> Result<InstalledDistro> {
        let instance_dir = self.layout.instance_dir(instance)?;
        self.layout.ensure_base_dirs()?;
        if instance_dir.exists() {
            return Err(Error::AlreadyExists(format!(
                "instance '{instance}' already exists"
            )));
        }
        if !archive.is_file() {
            return Err(Error::NotFound(format!(
                "archive {} does not exist",
                archive.display()
            )));
        }
        progress.report(ProgressEvent::new(Stage::Verify, 0, None, "hashing archive"));
        let (sha256, size) = sha256_file(archive, |done| {
            progress.report(ProgressEvent::new(
                Stage::Verify,
                done,
                Some(archive.metadata().map(|m| m.len()).unwrap_or(0)),
                "verifying SHA-256",
            ));
        })?;
        if let Some(expected) = expected_sha256 {
            if !sha256.eq_ignore_ascii_case(expected) {
                return Err(Error::ChecksumMismatch {
                    artifact: archive.display().to_string(),
                    expected: expected.to_string(),
                    actual: sha256,
                });
            }
        }

        let tmp_rootfs = instance_dir.join("rootfs.tmp");
        let _ = remove_dir_all(&tmp_rootfs);
        let extract = extract_archive(archive, &tmp_rootfs, &ExtractOptions::default(), progress)?;
        let _ = extract;
        let os_release = fs::read_to_string(tmp_rootfs.join("etc/os-release")).unwrap_or_default();
        let detected = detect_distro(&os_release).unwrap_or("unknown");
        let spec = find(detected);
        let distro_name = spec.map(|s| s.name.to_string()).unwrap_or_else(|| detected.to_string());
        let release = os_release_field(&os_release, "PRETTY_NAME")
            .or_else(|| os_release_field(&os_release, "VERSION"))
            .unwrap_or_else(|| "unknown".to_string());
        let version = os_release_field(&os_release, "VERSION_ID").unwrap_or_else(|| "unknown".to_string());
        run_install(&self.layout, instance, &instance_dir, &sha256, size, detected, &distro_name, &release, &version, InstallSource::Imported)
    }

    #[allow(clippy::too_many_arguments)]
    fn install_extracted(
        &self,
        instance: &str,
        instance_dir: &Path,
        archive: &Path,
        distro_id: &str,
        distro_name: &str,
        release: &str,
        version: &str,
        sha256: &str,
        size: u64,
        source: InstallSource,
        progress: &dyn Progress,
    ) -> Result<InstalledDistro> {
        fs::create_dir_all(instance_dir)?;
        let tmp_rootfs = instance_dir.join("rootfs.tmp");
        let _ = remove_dir_all(&tmp_rootfs);
        let extract_result = extract_archive(archive, &tmp_rootfs, &ExtractOptions::default(), progress);
        if let Err(e) = extract_result {
            let _ = remove_dir_all(instance_dir);
            return Err(e);
        }
        let finish = run_install(
            &self.layout,
            instance,
            instance_dir,
            sha256,
            size,
            distro_id,
            distro_name,
            release,
            version,
            source,
        );
        if finish.is_err() {
            let _ = remove_dir_all(instance_dir);
        }
        finish
    }

    /// All installed instances, sorted by name.
    pub fn list(&self) -> Result<Vec<InstalledDistro>> {
        let mut out = Vec::new();
        let dir = self.layout.instances_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for entry in entries.flatten() {
            let meta_path = entry.path().join("instance.json");
            let Ok(bytes) = fs::read(&meta_path) else { continue };
            if let Ok(meta) = serde_json::from_slice::<InstalledDistro>(&bytes) {
                out.push(meta);
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// Metadata of one instance.
    pub fn get(&self, instance: &str) -> Result<InstalledDistro> {
        let path = self.layout.metadata_path(instance)?;
        if !path.is_file() {
            return Err(Error::NotFound(format!("instance '{instance}' is not installed")));
        }
        let bytes = fs::read(&path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Root filesystem path of an installed instance.
    pub fn rootfs(&self, instance: &str) -> Result<PathBuf> {
        let rootfs = self.layout.rootfs_dir(instance)?;
        if !rootfs.is_dir() {
            return Err(Error::NotFound(format!(
                "root filesystem of instance '{instance}' is missing"
            )));
        }
        Ok(rootfs)
    }

    /// Remove an instance and its root filesystem. Backups are kept.
    pub fn remove(&self, instance: &str, progress: &dyn Progress) -> Result<()> {
        let dir = self.layout.instance_dir(instance)?;
        if !dir.is_dir() {
            return Err(Error::NotFound(format!("instance '{instance}' is not installed")));
        }
        progress.report(ProgressEvent::new(
            Stage::Remove,
            0,
            None,
            format!("removing {instance}"),
        ));
        remove_dir_all(&dir)?;
        progress.report(ProgressEvent::new(
            Stage::Remove,
            1,
            Some(1),
            format!("removed {instance}"),
        ));
        Ok(())
    }

    /// Create a `.tar.gz` backup of an instance and a `.sha256` file next to it.
    pub fn backup(
        &self,
        instance: &str,
        dest: Option<&Path>,
        progress: &dyn Progress,
    ) -> Result<BackupInfo> {
        let meta = self.get(instance)?;
        let rootfs = self.rootfs(instance)?;
        fs::create_dir_all(self.layout.backups_dir())?;
        let archive = match dest {
            Some(p) => p.to_path_buf(),
            None => self
                .layout
                .backups_dir()
                .join(format!("{instance}-{}.tar.gz", timestamp_compact())),
        };
        create_backup_archive(&rootfs, &archive, progress)?;
        progress.report(ProgressEvent::new(
            Stage::Verify,
            archive.metadata().map(|m| m.len()).unwrap_or(0),
            None,
            "hashing backup",
        ));
        let (sha256, bytes) = sha256_file(&archive, |_| {})?;
        fs::write(sha256_sidecar(&archive), format!("{sha256}  {}\n", file_name(&archive)))?;
        Ok(BackupInfo {
            instance: meta.name,
            archive,
            sha256,
            bytes,
            created_at_unix: now_unix(),
        })
    }

    /// Restore a backup archive to a new instance name.
    pub fn restore(
        &self,
        archive: &Path,
        dest_name: &str,
        expected_sha256: Option<&str>,
        progress: &dyn Progress,
    ) -> Result<InstalledDistro> {
        // Check the sidecar checksum when present and no explicit hash is given.
        let sidecar_hash = if expected_sha256.is_none() {
            fs::read_to_string(sha256_sidecar(archive))
                .ok()
                .and_then(|s| s.split_whitespace().next().map(|h| h.to_string()))
        } else {
            None
        };
        let expected = expected_sha256.map(|s| s.to_string()).or(sidecar_hash);
        self.import_archive(dest_name, archive, expected.as_deref(), progress)
    }

    /// Plan how to update packages inside an instance.
    ///
    /// Updates run inside a user-started session; the runtime never runs
    /// package manager scripts on its own.
    pub fn update_plan(&self, instance: &str) -> Result<UpdatePlan> {
        let meta = self.get(instance)?;
        let spec = find(&meta.distro_id).ok_or_else(|| {
            Error::Unsupported(format!(
                "no update command is known for distribution '{}'",
                meta.distro_id
            ))
        })?;
        Ok(UpdatePlan {
            instance: meta.name,
            distro_id: meta.distro_id.clone(),
            command: spec.update_command.iter().map(|s| s.to_string()).collect(),
            note: "Run this command in a session. Package manager scripts execute only when you start the update."
                .to_string(),
        })
    }

    /// Storage report for all instances and caches.
    pub fn storage(&self) -> Result<StorageReport> {
        let mut instances = Vec::new();
        let mut rootfs_total = 0u64;
        let mut backup_total = 0u64;
        let backups_dir = self.layout.backups_dir();
        for meta in self.list()? {
            let rootfs = self.layout.rootfs_dir(&meta.name)?;
            let bytes = runtime_filesystem::dir_size(&rootfs)?;
            let backup_bytes = sum_backups_for(&backups_dir, &meta.name);
            rootfs_total += bytes;
            backup_total += backup_bytes;
            instances.push(InstanceUsage {
                name: meta.name.clone(),
                distro_id: meta.distro_id.clone(),
                rootfs_bytes: bytes,
                backup_bytes,
                metadata: meta,
            });
        }
        let cache_bytes = runtime_filesystem::dir_size(&self.layout.cache_dir())?;
        Ok(StorageReport {
            data_root: self.layout.data_root().to_path_buf(),
            total_instances_bytes: rootfs_total + backup_total + cache_bytes,
            rootfs_bytes: rootfs_total,
            backups_bytes: backup_total,
            cache_bytes,
            free_bytes: self.layout.free_bytes(),
            instances,
        })
    }

    /// Check that an instance looks usable.
    pub fn verify(&self, instance: &str) -> Result<VerifyReport> {
        let meta = self.get(instance)?;
        let rootfs = self.layout.rootfs_dir(instance)?;
        let os_release = fs::read_to_string(rootfs.join("etc/os-release")).ok();
        let spec = find(&meta.distro_id);
        let shell = spec.map(|s| s.default_shell).unwrap_or("/bin/sh");
        let shell_path = ["/bin/sh", shell]
            .iter()
            .map(|s| rootfs.join(s.trim_start_matches('/')))
            .find(|p| p.exists() || fs::symlink_metadata(p).is_ok());
        let matches = spec.map(|s| s.artifact.sha256.eq_ignore_ascii_case(&meta.archive_sha256));
        let shell_guest_path = shell_path
            .as_ref()
            .map(|p| format!("/{}", p.strip_prefix(&rootfs).unwrap_or(p).display()));
        Ok(VerifyReport {
            instance: meta.name,
            rootfs_present: rootfs.is_dir(),
            os_release: os_release.map(|s| s.trim().to_string()),
            shell_present: shell_path.is_some(),
            shell_path: shell_guest_path,
            matches_catalog_artifact: matches,
        })
    }

    /// Write the generated `resolv.conf` for an instance.
    pub fn write_resolv_conf(&self, instance: &str, nameservers: &[String]) -> Result<PathBuf> {
        let path = self.layout.resolv_conf_path(instance)?;
        let servers: Vec<String> = nameservers
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| is_ip_literal(s))
            .collect();
        let servers: Vec<String> = if servers.is_empty() {
            DEFAULT_NAMESERVERS.iter().map(|s| s.to_string()).collect()
        } else {
            servers
        };
        let mut text = String::from("# Generated by Material Linux. Do not edit.\n");
        for server in servers {
            text.push_str(&format!("nameserver {server}\n"));
        }
        fs::write(&path, text)?;
        Ok(path)
    }

    /// Directory that holds readable instance metadata files.
    pub fn instance_dir(&self, instance: &str) -> Result<PathBuf> {
        self.layout.instance_dir(instance)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_install(
    layout: &RuntimeLayout,
    instance: &str,
    instance_dir: &Path,
    sha256: &str,
    size: u64,
    distro_id: &str,
    distro_name: &str,
    release: &str,
    version: &str,
    source: InstallSource,
) -> Result<InstalledDistro> {
    let tmp_rootfs = instance_dir.join("rootfs.tmp");
    for dir in ["etc", "tmp", "dev", "proc", "sys", "root", "var/tmp"] {
        fs::create_dir_all(tmp_rootfs.join(dir))?;
    }
    // Some tarballs ship a read-only /etc or /tmp; make them writable.
    use std::os::unix::fs::PermissionsExt;
    for dir in ["etc", "tmp", "var/tmp"] {
        let p = tmp_rootfs.join(dir);
        if let Ok(meta) = fs::metadata(&p) {
            let mode = meta.permissions().mode();
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(mode | 0o700));
        }
    }
    let rootfs = instance_dir.join("rootfs");
    if rootfs.exists() {
        let _ = remove_dir_all(&rootfs);
    }
    fs::rename(&tmp_rootfs, &rootfs)?;

    let manager = DistributionManager::new(layout.data_root());
    let _ = manager.write_resolv_conf(instance, &[])?;

    let meta = InstalledDistro {
        name: instance.to_string(),
        distro_id: distro_id.to_string(),
        distro_name: distro_name.to_string(),
        release: release.to_string(),
        version: version.to_string(),
        installed_at_unix: now_unix(),
        archive_sha256: sha256.to_string(),
        archive_bytes: size,
        source,
    };
    fs::write(
        layout.metadata_path(instance)?,
        serde_json::to_vec_pretty(&meta)?,
    )?;
    Ok(meta)
}

/// Read a field from the content of `/etc/os-release`.
pub fn os_release_field(content: &str, key: &str) -> Option<String> {
    for line in content.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once('=') else { continue };
        if k.trim() == key {
            let v = v.trim().trim_matches('"').trim_matches('\'');
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Map `ID` from `/etc/os-release` to a catalog id.
pub fn detect_distro(os_release: &str) -> Option<&'static str> {
    let id = os_release_field(os_release, "ID")?.to_ascii_lowercase();
    let id_like = os_release_field(os_release, "ID_LIKE").unwrap_or_default().to_ascii_lowercase();
    for candidate in [id.as_str()].into_iter().chain(id_like.split_whitespace()) {
        match candidate {
            "arch" | "archlinux" | "archarm" => return Some("arch"),
            "debian" => return Some("debian"),
            "ubuntu" => return Some("ubuntu"),
            _ => {}
        }
    }
    None
}

fn is_ip_literal(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 45
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':')
        && s.chars().any(|c| c.is_ascii_digit())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn timestamp_compact() -> String {
    let secs = now_unix();
    format!("{secs}")
}

fn sha256_sidecar(archive: &Path) -> PathBuf {
    let mut name = archive.as_os_str().to_os_string();
    name.push(".sha256");
    PathBuf::from(name)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn sum_backups_for(backups_dir: &Path, instance: &str) -> u64 {
    let Ok(entries) = fs::read_dir(backups_dir) else {
        return 0;
    };
    let prefix = format!("{instance}-");
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&prefix) && name.ends_with(".tar.gz")
        })
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Convenience for callers that do not need progress updates.
pub fn install_without_progress(
    manager: &DistributionManager,
    distro_id: &str,
    instance: &str,
) -> Result<InstalledDistro> {
    manager.install(distro_id, instance, &NoProgress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn make_rootfs_archive(path: &Path, os_release: &str) {
        let file = fs::File::create(path).unwrap();
        let encoder = GzEncoder::new(file, Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        let mut add = |name: &str, data: &[u8], mode: u32| {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            builder.append_data(&mut header, name, data).unwrap();
        };
        add("etc/os-release", os_release.as_bytes(), 0o644);
        add("bin/hello", b"#!/bin/sh\necho hello\n", 0o755);
        add("bin/sh", b"#!/bin/sh\n", 0o755);
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn os_release_helpers() {
        let text = "PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\nID=ubuntu\nID_LIKE=debian\nVERSION_ID=\"24.04\"\n";
        assert_eq!(os_release_field(text, "ID").as_deref(), Some("ubuntu"));
        assert_eq!(os_release_field(text, "PRETTY_NAME").as_deref(), Some("Ubuntu 24.04.5 LTS"));
        assert_eq!(detect_distro(text), Some("ubuntu"));
        assert_eq!(detect_distro("ID=arch\n"), Some("arch"));
        assert_eq!(detect_distro("ID=debian\n"), Some("debian"));
        assert_eq!(detect_distro("ID=gentoo\n"), None);
    }

    #[test]
    fn import_list_backup_restore_remove() {
        let dir = tempfile::tempdir().unwrap();
        let manager = DistributionManager::new(dir.path().join("data"));
        let archive = dir.path().join("ubuntu-test.tar.gz");
        make_rootfs_archive(&archive, "ID=ubuntu\nPRETTY_NAME=\"Ubuntu Test\"\nVERSION_ID=\"24.04\"\n");
        let (sha, _) = sha256_file(&archive, |_| {}).unwrap();

        // Wrong checksum is rejected.
        let err = manager
            .import_archive("bad", &archive, Some("00"), &NoProgress)
            .unwrap_err();
        assert!(matches!(err, Error::ChecksumMismatch { .. }));
        assert!(!manager.layout().instance_dir("bad").unwrap().exists());

        let meta = manager
            .import_archive("ubuntu-one", &archive, Some(&sha), &NoProgress)
            .unwrap();
        assert_eq!(meta.distro_id, "ubuntu");
        assert_eq!(meta.source, InstallSource::Imported);
        assert_eq!(manager.list().unwrap().len(), 1);
        assert!(manager.rootfs("ubuntu-one").unwrap().join("bin/hello").is_file());
        assert!(manager.layout().resolv_conf_path("ubuntu-one").unwrap().is_file());

        // Installing twice fails.
        let err = manager
            .import_archive("ubuntu-one", &archive, None, &NoProgress)
            .unwrap_err();
        assert!(matches!(err, Error::AlreadyExists(_)));

        let verify = manager.verify("ubuntu-one").unwrap();
        assert!(verify.rootfs_present);
        assert!(verify.os_release.unwrap().contains("Ubuntu Test"));
        assert!(verify.shell_present);

        let backup = manager.backup("ubuntu-one", None, &NoProgress).unwrap();
        assert!(backup.archive.is_file());
        assert_eq!(backup.sha256.len(), 64);
        assert!(sha256_sidecar(&backup.archive).is_file());

        // Tampered backup is rejected on restore.
        let tampered = dir.path().join("tampered.tar.gz");
        fs::write(&tampered, b"not a backup").unwrap();
        assert!(manager
            .restore(&tampered, "restored-bad", Some("deadbeef"), &NoProgress)
            .is_err());

        let restored = manager
            .restore(&backup.archive, "ubuntu-two", None, &NoProgress)
            .unwrap();
        assert_eq!(restored.name, "ubuntu-two");
        assert!(manager.rootfs("ubuntu-two").unwrap().join("bin/hello").is_file());
        assert!(manager.rootfs("ubuntu-two").unwrap().join("etc/os-release").is_file());

        let storage = manager.storage().unwrap();
        assert_eq!(storage.instances.len(), 2);
        assert!(storage.rootfs_bytes > 0);
        assert!(storage.backups_bytes > 0);

        manager.remove("ubuntu-one", &NoProgress).unwrap();
        assert_eq!(manager.list().unwrap().len(), 1);
        assert!(matches!(manager.get("ubuntu-one"), Err(Error::NotFound(_))));
        // Backup survives instance removal.
        assert!(backup.archive.is_file());
    }

    #[test]
    fn update_plan_uses_catalog_command() {
        let dir = tempfile::tempdir().unwrap();
        let manager = DistributionManager::new(dir.path().join("data"));
        let archive = dir.path().join("arch-test.tar.gz");
        make_rootfs_archive(&archive, "ID=arch\n");
        manager.import_archive("arch-one", &archive, None, &NoProgress).unwrap();
        let plan = manager.update_plan("arch-one").unwrap();
        assert_eq!(plan.command, vec!["pacman", "-Syu", "--noconfirm"]);
    }

    #[test]
    fn resolv_conf_rejects_non_ip_text() {
        let dir = tempfile::tempdir().unwrap();
        let manager = DistributionManager::new(dir.path().join("data"));
        let archive = dir.path().join("u.tar.gz");
        make_rootfs_archive(&archive, "ID=ubuntu\n");
        manager.import_archive("u", &archive, None, &NoProgress).unwrap();
        let path = manager
            .write_resolv_conf("u", &["9.9.9.9".into(), "evil\nnameserver 1.2.3.4".into()])
            .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains("nameserver 9.9.9.9"));
        assert!(!text.contains("evil"));
    }
}
