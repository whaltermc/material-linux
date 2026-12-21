use runtime_core::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Running session recorded in the registry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessRecord {
    pub pid: u32,
    pub instance: String,
    pub started_at_unix: u64,
    pub command: String,
}

/// File based registry of session processes.
///
/// Each process gets one JSON file under `<runs_dir>/<pid>.json`. This lets
/// the Android app stop sessions that were started earlier. It works on
/// Android because the app can signal its own processes; it cannot signal
/// processes of other apps.
pub struct ProcessRegistry {
    dir: PathBuf,
}

impl ProcessRegistry {
    pub fn new(runs_dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: runs_dir.into(),
        }
    }

    pub fn register(&self, pid: u32, instance: &str, command: &str) -> Result<ProcessRecord> {
        fs::create_dir_all(&self.dir)?;
        let record = ProcessRecord {
            pid,
            instance: instance.to_string(),
            started_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            command: command.to_string(),
        };
        fs::write(
            self.record_path(pid),
            serde_json::to_vec_pretty(&record)?,
        )?;
        Ok(record)
    }

    pub fn unregister(&self, pid: u32) {
        let _ = fs::remove_file(self.record_path(pid));
    }

    /// Live records. Records of dead processes are removed.
    pub fn list(&self) -> Result<Vec<ProcessRecord>> {
        let mut out = Vec::new();
        let entries = match fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(_) => return Ok(out),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let Ok(record) = serde_json::from_slice::<ProcessRecord>(&bytes) else {
                let _ = fs::remove_file(&path);
                continue;
            };
            if process_alive(record.pid) {
                out.push(record);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
        out.sort_by_key(|r| r.pid);
        Ok(out)
    }

    /// Send `SIGTERM` to a process. Returns `Ok(false)` when it is not alive.
    pub fn terminate(&self, pid: u32) -> bool {
        let alive = process_alive(pid);
        if alive {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
        self.unregister(pid);
        alive
    }

    /// Send a signal to a process.
    pub fn signal(&self, pid: u32, signal: i32) -> bool {
        unsafe { libc::kill(pid as libc::pid_t, signal) == 0 }
    }

    fn record_path(&self, pid: u32) -> PathBuf {
        self.dir.join(format!("{pid}.json"))
    }
}

/// True when a process with this pid exists and can be signalled by us.
pub fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_list_and_unregister() {
        let dir = tempfile::tempdir().unwrap();
        let registry = ProcessRegistry::new(dir.path().join("runs"));
        // Use a child process, never the test process itself: terminate sends SIGTERM.
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        registry.register(pid, "arch", "/bin/sh").unwrap();
        let list = registry.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].instance, "arch");
        assert!(registry.terminate(pid));
        let status = child.wait().unwrap();
        assert!(!status.success());
        assert!(registry.list().unwrap().is_empty());
    }

    #[test]
    fn dead_records_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let registry = ProcessRegistry::new(dir.path().join("runs"));
        fs::create_dir_all(dir.path().join("runs")).unwrap();
        fs::write(
            dir.path().join("runs/999999999.json"),
            br#"{"pid":999999999,"instance":"x","started_at_unix":0,"command":"x"}"#,
        )
        .unwrap();
        assert!(registry.list().unwrap().is_empty());
        assert!(!Path::new(&dir.path().join("runs/999999999.json")).exists());
    }
}
