//! Session construction: turn an installed distribution into a launch spec,
//! and inspect what desktop software the root filesystem contains.
//!
//! A "session" here is one process started in the guest (a shell, a single
//! command, or later a desktop compositor). The runtime does not yet provide a
//! Wayland display bridge or a working compositor; see
//! [`inspect_desktop_readiness`].

use runtime_core::{Error, Result};
use runtime_distribution::DistributionManager;
use runtime_process::{BackendKind, Bind, LaunchSpec, ProotTool};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Request for a shell or command session.
#[derive(Debug, Clone)]
pub struct ShellRequest {
    /// Directory that holds `instances/`, `tmp/`, and so on.
    pub data_root: PathBuf,
    /// Instance name (`arch`, `ubuntu-one`, ...).
    pub instance: String,
    /// Command inside the guest. Empty starts the default login shell.
    pub command: Vec<String>,
    /// Working directory inside the guest. Defaults to `/root`.
    pub cwd: String,
    /// DNS servers for the generated `resolv.conf`. Empty uses the defaults.
    pub dns: Vec<String>,
    /// Extra bind mounts (for example shared storage).
    pub extra_binds: Vec<Bind>,
    /// PRoot tool files. Required for the rootless backend.
    pub tool: Option<ProotTool>,
    pub backend: BackendKind,
    pub fake_root: bool,
    /// Terminal type for `TERM`.
    pub term: String,
    /// Extra guest environment variables.
    pub extra_env: BTreeMap<String, String>,
    /// Enable PRoot extensions that only the Termux PRoot build provides
    /// (`-L`). Set by the Android bridge; leave off for upstream PRoot builds.
    pub termux_extensions: bool,
    /// Pass `--link2symlink` to PRoot (Termux proot-distro default). Hard links
    /// are then emulated as symlink pairs. Leave off for upstream PRoot on a
    /// normal Linux filesystem.
    pub link2symlink: bool,
}

impl ShellRequest {
    pub fn new(data_root: impl Into<PathBuf>, instance: impl Into<String>) -> Self {
        Self {
            data_root: data_root.into(),
            instance: instance.into(),
            command: Vec::new(),
            cwd: "/root".to_string(),
            dns: Vec::new(),
            extra_binds: Vec::new(),
            tool: None,
            backend: BackendKind::Proot,
            fake_root: true,
            term: "xterm-256color".to_string(),
            extra_env: BTreeMap::new(),
            termux_extensions: false,
            link2symlink: false,
        }
    }

    /// Run one command in the guest.
    pub fn command(mut self, argv: Vec<String>) -> Self {
        self.command = argv;
        self
    }

    pub fn workdir(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = cwd.into();
        self
    }

    pub fn with_tool(mut self, tool: Option<ProotTool>) -> Self {
        self.tool = tool;
        self
    }

    pub fn with_backend(mut self, backend: BackendKind) -> Self {
        self.backend = backend;
        self
    }

    pub fn bind(mut self, host: impl Into<PathBuf>, guest: impl Into<PathBuf>) -> Self {
        self.extra_binds.push(Bind::new(host, guest));
        self
    }
}

/// Build a launch spec for an installed instance.
///
/// The guest environment is fixed: `HOME`, `USER`, `LOGNAME`, `SHELL`, `PATH`,
/// `TERM`, `LANG`, `TMPDIR` and `container=material-linux`, plus any
/// `extra_env`. Nothing from the Android app environment leaks into the guest.
pub fn build_shell_spec(req: &ShellRequest) -> Result<LaunchSpec> {
    let manager = DistributionManager::new(&req.data_root);
    let meta = manager.get(&req.instance)?;
    let rootfs = manager.rootfs(&req.instance)?;
    manager.layout().ensure_base_dirs()?;

    let resolv = manager.write_resolv_conf(&req.instance, &req.dns)?;
    let spec_def = runtime_distribution::find(&meta.distro_id);
    let default_shell = spec_def.map(|s| s.default_shell).unwrap_or("/bin/sh");
    let shell = if exists_in_rootfs(&rootfs, default_shell) {
        default_shell.to_string()
    } else {
        "/bin/sh".to_string()
    };

    let argv = if req.command.is_empty() {
        vec![shell.clone(), "-l".to_string()]
    } else {
        req.command.clone()
    };

    let workdir = if exists_in_rootfs(&rootfs, &req.cwd) {
        req.cwd.clone()
    } else {
        "/".to_string()
    };

    let mut env = BTreeMap::new();
    env.insert("HOME".to_string(), "/root".to_string());
    env.insert("USER".to_string(), "root".to_string());
    env.insert("LOGNAME".to_string(), "root".to_string());
    env.insert("SHELL".to_string(), shell);
    env.insert(
        "PATH".to_string(),
        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
    );
    env.insert("TERM".to_string(), req.term.clone());
    env.insert("LANG".to_string(), "C.UTF-8".to_string());
    env.insert("TMPDIR".to_string(), "/tmp".to_string());
    env.insert("container".to_string(), "material-linux".to_string());
    for (k, v) in &req.extra_env {
        env.insert(k.clone(), v.clone());
    }

    let mut binds = vec![Bind::new(resolv, "/etc/resolv.conf")];
    binds.extend(req.extra_binds.iter().cloned());

    let mut spec = LaunchSpec::new(rootfs, argv);
    spec.backend = req.backend;
    spec.workdir = workdir;
    spec.env = env;
    spec.binds = binds;
    spec.system_binds = true;
    spec.fake_root = req.fake_root;
    spec.kill_on_exit = true;
    // `--link2symlink` and `-L` are Termux PRoot settings used by
    // proot-distro. Upstream PRoot builds do not support `-L`, and plain Linux
    // filesystems do not need hard-link emulation.
    spec.link2symlink = req.link2symlink;
    spec.fix_lstat = req.termux_extensions;
    spec.tool = req.tool.clone();
    spec.tmp_dir = manager.layout().tmp_dir();
    Ok(spec)
}

fn exists_in_rootfs(rootfs: &Path, guest_path: &str) -> bool {
    let rel = guest_path.trim_start_matches('/');
    if rel.is_empty() {
        return true;
    }
    let path = rootfs.join(rel);
    path.exists() || std::fs::symlink_metadata(&path).is_ok()
}

/// Facts about the Android side that a desktop session needs.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct HostDesktopRequirements {
    /// The app provides a Wayland socket that the guest compositor can use.
    pub wayland_socket_bridge: bool,
    /// GPU acceleration through an Android native window path was verified on
    /// this device.
    pub gpu_acceleration_verified: bool,
}

/// What desktop software exists inside a root filesystem and whether it could
/// run on this host today.
#[derive(Debug, Clone, Serialize)]
pub struct DesktopReadiness {
    pub hyprland_binary: bool,
    pub wayland_compositors: Vec<String>,
    pub wayland_sessions: Vec<String>,
    pub xwayland_binary: bool,
    pub dbus_launch_binary: bool,
    pub host: HostDesktopRequirements,
    pub can_start_desktop: bool,
    pub assessment: String,
}

const KNOWN_COMPOSITORS: &[&str] = &[
    "/usr/bin/Hyprland",
    "/usr/bin/start-hyprland",
    "/usr/bin/weston",
    "/usr/bin/cage",
    "/usr/bin/sway",
    "/usr/bin/labwc",
    "/usr/bin/kwin_wayland",
    "/usr/bin/gnome-shell",
];

/// Inspect desktop software in `rootfs`.
///
/// This is a report only. It never starts a compositor, and
/// `can_start_desktop` stays `false` until the host bridge and GPU path
/// checks both pass and a compositor implementation exists.
pub fn inspect_desktop_readiness(rootfs: &Path, host: HostDesktopRequirements) -> DesktopReadiness {
    let compositors: Vec<String> = KNOWN_COMPOSITORS
        .iter()
        .filter(|p| exists_in_rootfs(rootfs, p))
        .map(|p| p.to_string())
        .collect();
    let hyprland_binary = exists_in_rootfs(rootfs, "/usr/bin/Hyprland")
        || exists_in_rootfs(rootfs, "/usr/bin/start-hyprland");
    let xwayland_binary = exists_in_rootfs(rootfs, "/usr/bin/Xwayland");
    let dbus_launch_binary = exists_in_rootfs(rootfs, "/usr/bin/dbus-launch");

    let mut sessions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(rootfs.join("usr/share/wayland-sessions")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".desktop") {
                sessions.push(name);
            }
        }
    }
    sessions.sort();

    let mut reasons = Vec::new();
    if !host.wayland_socket_bridge {
        reasons.push("no Wayland display bridge from Android yet");
    }
    if !host.gpu_acceleration_verified {
        reasons.push("GPU acceleration path is not verified yet");
    }
    if compositors.is_empty() {
        reasons.push("no Wayland compositor is installed in this root filesystem");
    }
    let can_start_desktop = false;
    let assessment = if reasons.is_empty() {
        "Compositor candidates are installed and the host checks passed, but the desktop launch path is not implemented yet (Milestone 3-4). A shell session works today.".to_string()
    } else {
        format!(
            "A desktop session cannot start yet: {}. A shell session works today.",
            reasons.join("; ")
        )
    };

    DesktopReadiness {
        hyprland_binary,
        wayland_compositors: compositors,
        wayland_sessions: sessions,
        xwayland_binary,
        dbus_launch_binary,
        host,
        can_start_desktop,
        assessment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use runtime_core::NoProgress;
    use std::fs;

    fn make_instance(data_root: &Path, name: &str, extra: &[(&str, &[u8])]) {
        let archive = data_root.join("fixture.tar.gz");
        let file = fs::File::create(&archive).unwrap();
        let encoder = GzEncoder::new(file, Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        let mut add = |path: &str, data: &[u8], mode: u32| {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            builder.append_data(&mut header, path, data).unwrap();
        };
        add("etc/os-release", b"ID=ubuntu\n", 0o644);
        add("bin/sh", b"#!/bin/sh\n", 0o755);
        add("root/.keep", b"", 0o644);
        for (path, data) in extra {
            add(path, data, 0o755);
        }
        builder.into_inner().unwrap().finish().unwrap();
        let manager = DistributionManager::new(data_root);
        manager
            .import_archive(name, &archive, None, &NoProgress)
            .unwrap();
    }

    #[test]
    fn shell_spec_contains_safe_defaults() {
        let dir = tempfile::tempdir().unwrap();
        make_instance(dir.path(), "ubuntu", &[]);
        let mut req = ShellRequest::new(dir.path(), "ubuntu");
        req.dns = vec!["9.9.9.9".to_string()];
        let spec = build_shell_spec(&req).unwrap();
        assert_eq!(spec.workdir, "/root");
        assert_eq!(spec.argv, vec!["/bin/sh", "-l"]);
        assert_eq!(spec.env.get("HOME").map(String::as_str), Some("/root"));
        assert_eq!(spec.env.get("container").map(String::as_str), Some("material-linux"));
        assert!(spec.binds.iter().any(|b| b.guest == Path::new("/etc/resolv.conf")));
        let resolv = fs::read_to_string(dir.path().join("instances/ubuntu/resolv.conf")).unwrap();
        assert!(resolv.contains("nameserver 9.9.9.9"));
        assert!(spec.tmp_dir.ends_with("tmp"));
    }

    #[test]
    fn command_session_uses_requested_argv_and_falls_back_to_root() {
        let dir = tempfile::tempdir().unwrap();
        make_instance(dir.path(), "ubuntu", &[]);
        let mut req = ShellRequest::new(dir.path(), "ubuntu");
        req.command = vec!["/bin/sh".into(), "-c".into(), "cat /etc/os-release".into()];
        req.cwd = "/does/not/exist".into();
        let spec = build_shell_spec(&req).unwrap();
        assert_eq!(spec.argv.len(), 3);
        assert_eq!(spec.workdir, "/");
    }

    #[test]
    fn unknown_instance_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let req = ShellRequest::new(dir.path(), "missing");
        assert!(matches!(build_shell_spec(&req), Err(Error::NotFound(_))));
    }

    #[test]
    fn readiness_reports_hyprland_but_does_not_claim_it_can_start() {
        let dir = tempfile::tempdir().unwrap();
        let rootfs = dir.path().join("rootfs");
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(rootfs.join("usr/share/wayland-sessions")).unwrap();
        fs::write(rootfs.join("usr/bin/Hyprland"), b"x").unwrap();
        fs::write(rootfs.join("usr/bin/dbus-launch"), b"x").unwrap();
        fs::write(rootfs.join("usr/share/wayland-sessions/hyprland.desktop"), b"x").unwrap();

        let none = inspect_desktop_readiness(&rootfs, HostDesktopRequirements::default());
        assert!(none.hyprland_binary);
        assert!(none.dbus_launch_binary);
        assert!(!none.xwayland_binary);
        assert_eq!(none.wayland_sessions, vec!["hyprland.desktop"]);
        assert!(!none.can_start_desktop);
        assert!(none.assessment.contains("Wayland display bridge"));

        let full = inspect_desktop_readiness(
            &rootfs,
            HostDesktopRequirements {
                wayland_socket_bridge: true,
                gpu_acceleration_verified: true,
            },
        );
        assert!(!full.can_start_desktop, "compositor launch path is not implemented");
        assert!(full.assessment.contains("not implemented"));
    }
}
