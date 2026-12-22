use runtime_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum bytes captured per output stream by [`run_capture`].
pub const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

/// Execution backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    /// Rootless execution through PRoot (ptrace based).
    Proot,
    /// Native `chroot(2)`; requires root or equivalent privileges.
    Chroot,
}

impl BackendKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendKind::Proot => "proot",
            BackendKind::Chroot => "chroot",
        }
    }
}

/// Files that make up a PRoot installation.
///
/// On Android the app packages them as `lib*.so` files in the read-only
/// native library directory, because Android 10+ blocks execution of files in
/// writable app directories. [`ProotTool::from_dir`] finds either naming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProotTool {
    pub proot: PathBuf,
    pub loader: Option<PathBuf>,
    pub loader32: Option<PathBuf>,
    /// Directory that holds `libtalloc.so` and `libandroid-shmem.so`.
    pub lib_dir: Option<PathBuf>,
}

impl ProotTool {
    /// Find PRoot files in `dir`.
    ///
    /// Returns `None` when no proot executable is present.
    pub fn from_dir(dir: &Path) -> Option<Self> {
        let proot = first_existing(dir, &["libproot.so", "proot"])?;
        let loader = first_existing(dir, &["libprootloader.so", "loader"]);
        let loader32 = first_existing(dir, &["libprootloader32.so", "loader32"]);
        let lib_dir = if dir.join("libtalloc.so").is_file()
            || dir.join("libandroid-shmem.so").is_file()
        {
            Some(dir.to_path_buf())
        } else {
            None
        };
        Some(Self {
            proot,
            loader,
            loader32,
            lib_dir,
        })
    }
}

fn first_existing(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
}

/// A bind mount or PRoot bind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bind {
    /// Path on the host. `None` means the same path as `guest`.
    pub host: Option<PathBuf>,
    /// Path inside the guest.
    pub guest: PathBuf,
}

impl Bind {
    pub fn same(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        Self {
            guest: path,
            host: None,
        }
    }

    pub fn new(host: impl Into<PathBuf>, guest: impl Into<PathBuf>) -> Self {
        Self {
            host: Some(host.into()),
            guest: guest.into(),
        }
    }

    fn host_path(&self) -> &Path {
        self.host.as_deref().unwrap_or(&self.guest)
    }

    fn proot_arg(&self) -> String {
        match &self.host {
            Some(host) => format!("--bind={}:{}", host.display(), self.guest.display()),
            None => format!("--bind={}", self.guest.display()),
        }
    }
}

/// Everything needed to start one process in a root filesystem.
#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub backend: BackendKind,
    pub rootfs: PathBuf,
    /// Working directory inside the guest, for example `/root`.
    pub workdir: String,
    /// Command and arguments inside the guest, for example `["/bin/sh", "-c", "id"]`.
    pub argv: Vec<String>,
    /// Environment for the guest. It is passed through `env -i` so that no
    /// host or PRoot variable leaks into the guest.
    pub env: BTreeMap<String, String>,
    /// Extra binds. `/dev`, `/proc` and `/sys` are added by the caller or
    /// through `system_binds`.
    pub binds: Vec<Bind>,
    pub system_binds: bool,
    /// Pretend to be uid/gid 0 inside the guest (PRoot `-0`). This is only an
    /// illusion: real kernel permissions do not change.
    pub fake_root: bool,
    pub kill_on_exit: bool,
    pub link2symlink: bool,
    /// Pass `-L` to PRoot (correct lstat for package manager symlinks).
    pub fix_lstat: bool,
    /// `env` must exist in the root filesystem and is used to reset the
    /// environment (part of coreutils, present in all supported distros).
    pub env_binary: String,
    pub tool: Option<ProotTool>,
    /// Writable host directory for PRoot temporary files.
    pub tmp_dir: PathBuf,
    /// Extra environment for the PRoot process only, never for the guest.
    pub tool_env: BTreeMap<String, String>,
    /// Optional uid/gid for the chroot backend.
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

impl LaunchSpec {
    pub fn new(rootfs: impl Into<PathBuf>, argv: Vec<String>) -> Self {
        Self {
            backend: BackendKind::Proot,
            rootfs: rootfs.into(),
            workdir: "/".to_string(),
            argv,
            env: BTreeMap::new(),
            binds: Vec::new(),
            system_binds: true,
            fake_root: true,
            kill_on_exit: true,
            link2symlink: false,
            fix_lstat: false,
            env_binary: "/usr/bin/env".to_string(),
            tool: None,
            tmp_dir: std::env::temp_dir(),
            tool_env: BTreeMap::new(),
            uid: None,
            gid: None,
        }
    }
}

/// Extra steps the chroot backend needs at spawn time.
#[derive(Debug, Clone)]
pub struct ChrootPlan {
    pub rootfs: PathBuf,
    pub workdir: String,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

/// A fully built command. Kept separate from [`LaunchSpec`] so tests can
/// inspect the exact arguments without starting a process.
#[derive(Debug, Clone)]
pub struct CommandPlan {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub env_clear: bool,
    pub env: Vec<(OsString, OsString)>,
    pub chroot: Option<ChrootPlan>,
}

impl CommandPlan {
    pub fn args_strings(&self) -> Vec<String> {
        self.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }
}

/// Build the host command for a launch spec.
pub fn build_command(spec: &LaunchSpec) -> Result<CommandPlan> {
    if spec.argv.is_empty() || spec.argv[0].is_empty() {
        return Err(Error::InvalidInput("command must not be empty".into()));
    }
    if spec.rootfs.as_os_str().is_empty() {
        return Err(Error::InvalidInput("rootfs path must not be empty".into()));
    }
    match spec.backend {
        BackendKind::Proot => build_proot(spec),
        BackendKind::Chroot => build_chroot(spec),
    }
}

fn build_proot(spec: &LaunchSpec) -> Result<CommandPlan> {
    let tool = spec
        .tool
        .as_ref()
        .ok_or_else(|| Error::BackendUnavailable("PRoot tool files were not found".into()))?;
    if !tool.proot.is_file() {
        return Err(Error::BackendUnavailable(format!(
            "PRoot executable not found at {}",
            tool.proot.display()
        )));
    }

    let mut args: Vec<OsString> = Vec::new();
    if spec.kill_on_exit {
        args.push("--kill-on-exit".into());
    }
    if spec.link2symlink {
        args.push("--link2symlink".into());
    }
    args.push(format!("--rootfs={}", spec.rootfs.display()).into());
    args.push(format!("--cwd={}", spec.workdir).into());
    if spec.system_binds {
        for dir in ["/dev", "/proc", "/sys"] {
            args.push(format!("--bind={dir}").into());
        }
    }
    for bind in &spec.binds {
        args.push(bind.proot_arg().into());
    }
    if spec.fake_root {
        // Termux proot and proot-distro use --change-id=0:0. The `-0` alias
        // is not present in every PRoot build.
        args.push("--change-id=0:0".into());
    }
    if spec.fix_lstat {
        // Termux PRoot extension: correct lstat results for symlinks that
        // package managers create (removes false dpkg warnings).
        args.push("-L".into());
    }

    // Guest environment is set explicitly through `env -i`:
    //   env -i KEY=VALUE ... <command...>
    // PRoot does not accept `--` as an end-of-options marker, so the env
    // binary is the first non-option argument.
    args.push(spec.env_binary.clone().into());
    args.push("-i".into());
    for (k, v) in &spec.env {
        args.push(format!("{k}={v}").into());
    }
    for a in &spec.argv {
        args.push(a.into());
    }

    let mut env: Vec<(OsString, OsString)> = Vec::new();
    env.push(("PROOT_TMP_DIR".into(), spec.tmp_dir.clone().into_os_string()));
    if let Some(loader) = &tool.loader {
        env.push(("PROOT_LOADER".into(), loader.clone().into_os_string()));
    }
    if let Some(loader32) = &tool.loader32 {
        env.push(("PROOT_LOADER_32".into(), loader32.clone().into_os_string()));
    }
    if let Some(lib_dir) = &tool.lib_dir {
        env.push(("LD_LIBRARY_PATH".into(), lib_dir.clone().into_os_string()));
    }
    for (k, v) in &spec.tool_env {
        env.push((k.clone().into(), v.clone().into()));
    }

    Ok(CommandPlan {
        program: tool.proot.clone().into_os_string(),
        args,
        env_clear: true,
        env,
        chroot: None,
    })
}

fn build_chroot(spec: &LaunchSpec) -> Result<CommandPlan> {
    if !is_root() {
        return Err(Error::BackendUnavailable(
            "the chroot backend needs root or equivalent privileges".into(),
        ));
    }
    if !spec.rootfs.is_dir() {
        return Err(Error::NotFound(format!(
            "rootfs directory {} does not exist",
            spec.rootfs.display()
        )));
    }
    let mut env: Vec<(OsString, OsString)> = spec
        .env
        .iter()
        .map(|(k, v)| (k.clone().into(), v.clone().into()))
        .collect();
    let _ = &mut env;

    Ok(CommandPlan {
        program: spec.argv[0].clone().into(),
        args: spec.argv[1..].iter().map(OsString::from).collect(),
        env_clear: true,
        env,
        chroot: Some(ChrootPlan {
            rootfs: spec.rootfs.clone(),
            workdir: spec.workdir.clone(),
            uid: spec.uid,
            gid: spec.gid,
        }),
    })
}

fn make_command(plan: &CommandPlan) -> Command {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args);
    if plan.env_clear {
        cmd.env_clear();
    }
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    if let Some(chroot) = &plan.chroot {
        use std::os::unix::process::CommandExt;
        let rootfs = chroot.rootfs.clone();
        let workdir = chroot.workdir.clone();
        let uid = chroot.uid;
        let gid = chroot.gid;
        unsafe {
            cmd.pre_exec(move || {
                use std::ffi::CString;
                let c_root = CString::new(rootfs.as_os_str().as_encoded_bytes())
                    .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
                let c_work = CString::new(workdir.as_bytes())
                    .map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
                if libc::chroot(c_root.as_ptr()) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::chdir(c_work.as_ptr()) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if let Some(gid) = gid {
                    if libc::setgid(gid) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                if let Some(uid) = uid {
                    if libc::setuid(uid) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
    cmd
}

/// Build the host command and prepare the chroot bind mounts, if needed.
pub(crate) fn prepared_command(spec: &LaunchSpec) -> Result<Command> {
    let plan = build_command(spec)?;
    if spec.backend == BackendKind::Chroot {
        crate::backend::prepare_chroot_mounts(spec)?;
    }
    Ok(make_command(&plan))
}

/// Spawn a process and connect it to the caller's standard streams.
pub fn spawn_interactive(spec: &LaunchSpec) -> Result<Child> {
    let plan = build_command(spec)?;
    if spec.backend == BackendKind::Chroot {
        crate::backend::prepare_chroot_mounts(spec)?;
    }
    let child = make_command(&plan)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| Error::Process(format!("failed to start {}: {e}", spec.argv[0])))?;
    Ok(child)
}

/// Result of a captured (non-interactive) command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunOutput {
    pub exit_code: Option<i32>,
    pub success: bool,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

/// Run a command, capture its output and wait for it.
///
/// `timeout` of `None` waits forever. On timeout the process is killed and
/// `timed_out` is set.
pub fn run_capture(spec: &LaunchSpec, timeout: Option<Duration>) -> Result<RunOutput> {
    let plan = build_command(spec)?;
    if spec.backend == BackendKind::Chroot {
        crate::backend::prepare_chroot_mounts(spec)?;
    }
    let started = Instant::now();
    let mut child = make_command(&plan)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Process(format!("failed to start {}: {e}", spec.argv[0])))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = thread::spawn(move || read_capped(stdout_pipe));
    let err_handle = thread::spawn(move || read_capped(stderr_pipe));

    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if let Some(limit) = timeout {
                    if started.elapsed() >= limit {
                        timed_out = true;
                        let _ = child.kill();
                        break child.wait().map_err(|e| Error::Process(e.to_string()))?;
                    }
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => return Err(Error::Process(format!("waiting for process failed: {e}"))),
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();

    Ok(RunOutput {
        exit_code: status.code(),
        success: status.success() && !timed_out,
        timed_out,
        stdout,
        stderr,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

fn read_capped(pipe: Option<impl Read>) -> String {
    let Some(pipe) = pipe else {
        return String::new();
    };
    let mut buf = Vec::new();
    let mut limited = pipe.take(MAX_CAPTURE_BYTES as u64);
    let _ = limited.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec() -> LaunchSpec {
        let mut spec = LaunchSpec::new("/data/instances/arch/rootfs", vec!["/bin/sh".into(), "-l".into()]);
        spec.tool = Some(ProotTool {
            proot: "/bin/sh".into(),
            loader: Some("/lib/libprootloader.so".into()),
            loader32: None,
            lib_dir: Some("/lib".into()),
        });
        spec.workdir = "/root".into();
        spec.env.insert("HOME".into(), "/root".into());
        spec.binds.push(Bind::new("/data/resolv.conf", "/etc/resolv.conf"));
        spec.binds.push(Bind::same("/storage"));
        spec.tmp_dir = "/data/tmp".into();
        spec
    }

    #[test]
    fn proot_arguments_follow_proot_distro_conventions() {
        let spec = sample_spec();
        let plan = build_command(&spec).unwrap();
        assert_eq!(plan.program, OsString::from("/bin/sh"));
        let args = plan.args_strings();
        assert_eq!(
            args,
            vec![
                "--kill-on-exit",
                "--rootfs=/data/instances/arch/rootfs",
                "--cwd=/root",
                "--bind=/dev",
                "--bind=/proc",
                "--bind=/sys",
                "--bind=/data/resolv.conf:/etc/resolv.conf",
                "--bind=/storage",
                "--change-id=0:0",
                "/usr/bin/env",
                "-i",
                "HOME=/root",
                "/bin/sh",
                "-l",
            ]
        );
        // No PRoot option may follow the guest command.
        assert!(!args.contains(&"--".to_string()));
    }

    #[test]
    fn proot_environment_is_private_to_the_tool() {
        let spec = sample_spec();
        let plan = build_command(&spec).unwrap();
        assert!(plan.env_clear);
        let env: Vec<(String, String)> = plan
            .env
            .iter()
            .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
            .collect();
        assert!(env.contains(&("PROOT_TMP_DIR".into(), "/data/tmp".into())));
        assert!(env.contains(&("PROOT_LOADER".into(), "/lib/libprootloader.so".into())));
        assert!(env.contains(&("LD_LIBRARY_PATH".into(), "/lib".into())));
        assert!(!env.iter().any(|(k, _)| k == "HOME"));
        assert!(!plan.args_strings().iter().any(|a| a.contains("PROOT_")));
    }

    #[test]
    fn link2symlink_and_lstat_flags() {
        let mut spec = sample_spec();
        spec.link2symlink = true;
        spec.fix_lstat = true;
        let args = build_command(&spec).unwrap().args_strings();
        assert!(args.contains(&"--link2symlink".to_string()));
        assert!(args.contains(&"-L".to_string()));
    }

    #[test]
    fn missing_tool_or_empty_command_is_an_error() {
        let mut spec = sample_spec();
        spec.tool = None;
        assert!(matches!(build_command(&spec), Err(Error::BackendUnavailable(_))));
        let mut spec = sample_spec();
        spec.argv.clear();
        assert!(matches!(build_command(&spec), Err(Error::InvalidInput(_))));
    }
}
