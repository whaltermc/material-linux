//! Process execution inside a Linux root filesystem.
//!
//! Two backends exist:
//!
//! * [`BackendKind::Proot`] is the rootless backend. It runs the maintained
//!   PRoot (ptrace based) userspace loader, so no Android permission or root
//!   access is needed. Kernel features such as real `mount`, `chroot` or
//!   namespaces are emulated by PRoot, not provided by the kernel.
//! * [`BackendKind::Chroot`] is optional and needs real root or a device that
//!   grants equivalent privileges. It uses the kernel directly and lets
//!   system directories be bind-mounted.
//!
//! Nothing in this crate is Android specific. The caller passes the paths of
//! the PRoot tool files; see [`ProotTool`].

pub mod backend;
pub mod command;
pub mod pty;
pub mod registry;

pub use backend::{detect_proot_tool, is_root, prepare_chroot_mounts};
pub use command::{
    build_command, run_capture, spawn_interactive, BackendKind, Bind, ChrootPlan, CommandPlan,
    LaunchSpec, ProotTool, RunOutput,
};
pub use pty::{PtyRead, PtySession};
pub use registry::{ProcessRecord, ProcessRegistry};
