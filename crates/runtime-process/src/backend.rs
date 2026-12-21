use crate::{Bind, LaunchSpec, ProotTool};
use runtime_core::{Error, Result};
use std::path::Path;

/// Find PRoot in a directory. See [`ProotTool::from_dir`].
pub fn detect_proot_tool(dir: &Path) -> Option<ProotTool> {
    ProotTool::from_dir(dir)
}

/// True when the current process runs as real root.
pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// Prepare bind mounts for the chroot backend.
///
/// Must be called before `chroot(2)`. Requires CAP_SYS_ADMIN, which ordinary
/// Android apps do not have. Kept separate so that callers can report a clear
/// error before spawning.
pub fn prepare_chroot_mounts(spec: &LaunchSpec) -> Result<()> {
    if !is_root() {
        return Err(Error::BackendUnavailable(
            "the chroot backend needs root or equivalent privileges".into(),
        ));
    }
    if spec.backend != crate::BackendKind::Chroot {
        return Ok(());
    }
    let mut binds: Vec<Bind> = Vec::new();
    if spec.system_binds {
        for dir in ["/dev", "/proc", "/sys"] {
            binds.push(Bind::same(dir));
        }
    }
    binds.extend(spec.binds.iter().cloned());

    for bind in binds {
        let host = bind.host.clone().unwrap_or_else(|| bind.guest.clone());
        let guest = spec.rootfs.join(bind.guest.strip_prefix("/").unwrap_or(&bind.guest));
        std::fs::create_dir_all(&guest)?;
        if !host.exists() {
            continue;
        }
        let ok = mount_bind(&host, &guest)?;
        if !ok {
            return Err(Error::BackendUnavailable(format!(
                "bind mount {} -> {} was refused by the kernel",
                host.display(),
                guest.display()
            )));
        }
    }
    Ok(())
}

fn mount_bind(host: &Path, guest: &Path) -> Result<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_host = CString::new(host.as_os_str().as_bytes())
        .map_err(|_| Error::InvalidInput(format!("invalid mount path {}", host.display())))?;
    let c_guest = CString::new(guest.as_os_str().as_bytes())
        .map_err(|_| Error::InvalidInput(format!("invalid mount path {}", guest.display())))?;
    let rc = unsafe {
        libc::mount(
            c_host.as_ptr(),
            c_guest.as_ptr(),
            std::ptr::null(),
            libc::MS_BIND | libc::MS_REC,
            std::ptr::null(),
        )
    };
    Ok(rc == 0)
}
