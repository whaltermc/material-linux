# Architecture

## Goals and non-goals

Material Linux runs a native ARM64 Linux userspace on the Android kernel. It
does not emulate a CPU (no QEMU) and does not boot a second kernel. The guest
is a directory tree (the root filesystem) plus processes that PRoot makes see
that tree as `/`.

Non-goals for Milestones 1-3 (this code base):

- Booting a Linux kernel or an init system as PID 1.
- Kernel namespaces, cgroups, real mounts or real `chroot` without root.
- Running a full desktop compositor. See [RESEARCH.md](RESEARCH.md) for why
  Hyprland cannot run reliably in this environment and what is planned instead.

## Components

```
Android app (Kotlin, Compose, Material 3)
   │  RuntimeBridge (JNI, JSON strings, blocking calls on IO threads)
   ▼
runtime-android (cdylib libmaterial_linux_rt.so)
   │
   ├── runtime-session ──► runtime-distribution ──► runtime-network
   │        │                      │                      (HTTPS + SHA-256)
   │        │                      └──► runtime-filesystem (extract, backup)
   │        ▼
   ├── runtime-process (PRoot / chroot command plans, PTY sessions, capture, registry)
   ├── runtime-graphics (capability policy; planning only)
   ├── runtime-audio (bridge plan; planning only)
   └── runtime-core (errors, layout, hashing, progress)

rt-cli (material-linux-rt) uses the same crates on a Linux host.
runtime-input is a standalone preference model crate.
```

Only `runtime-android` depends on JNI. All other crates compile and are tested
on a normal Linux host.

### Crates

| Crate | Responsibility | Android or kernel specific? |
| --- | --- | --- |
| `runtime-core` | Error type, `RuntimeLayout` (data folders), SHA-256 helpers, progress events | No |
| `runtime-network` | HTTPS download with streaming SHA-256 and size check, `.part` file rename on success, `SHA256SUMS` parsing | No |
| `runtime-filesystem` | Two-pass safe tar extraction, backup archive creation, directory size and read-only-safe deletion | No |
| `runtime-process` | `LaunchSpec` → `CommandPlan`, PRoot argument construction, chroot pre-exec hook, spawn/capture/wait with timeout, PTY sessions (`PtySession`), process registry | Uses `libc` for signals, PTYs and chroot |
| `runtime-distribution` | Pinned catalog, install/import, backup/restore, remove, verify, update plan, storage report, `resolv.conf` generation | No |
| `runtime-session` | Builds the guest environment and bind list, inspects desktop readiness | No |
| `runtime-graphics` | `GpuCapabilities` → `RenderDecision` policy; `COMPOSITOR_IMPLEMENTED = false` | No |
| `runtime-input` | `InputMapping` preference model with validation and JSON storage | No |
| `runtime-audio` | `AudioCapabilities` → `AudioPlan`; `AUDIO_BRIDGE_IMPLEMENTED = false` | No |
| `runtime-android` | JNI functions `Java_dev_materiallinux_app_RuntimeBridge_native*`; operation progress/cancel registry; PTY session registry; Base64 codec | JNI |
| `rt-cli` | Host CLI: `info`, `catalog`, `install`, `import`, `list`, `remove`, `storage`, `backup`, `restore`, `verify`, `readiness`, `update-plan`, `run`, `shell`, `gpu-policy`, `audio-plan` | No |

## Data layout

All runtime state lives under one data root (`filesDir/runtime` on Android):

```
<data_root>/
  instances/<name>/
    rootfs/            guest / (extracted files; the Linux userspace)
    instance.json      InstalledDistro metadata
    resolv.conf        generated DNS config, bind-mounted at /etc/resolv.conf
  cache/downloads/     verified archives, removed after a successful install
  tmp/                 PROOT_TMP_DIR (writable temp for PRoot)
  backups/             <name>-<unix time>.tar.gz and .sha256 sidecar
  config/              reserved for configuration (for example input.json)
  runs/                process registry (<pid>.json), used by `run`
```

Instance names are limited to `[A-Za-z0-9_][A-Za-z0-9_-]{0,39}`, which rules
out path traversal through names.

## Install flow (`DistributionManager::install`)

1. Look up the distribution in the pinned catalog (`catalog.rs`) and reject an
   existing instance name.
2. Check free space (`statvfs`): archive size plus `extra_space_bytes`.
3. Download the archive to `cache/downloads/<file>` over HTTPS with the pinned
   size and SHA-256. The file is written to `<file>.part`; a size or checksum
   mismatch deletes it. A cached file with the right hash is reused.
4. Extract to `instances/<name>/rootfs.tmp`:
   - Pass 1 scans every tar entry and rejects absolute paths, `..`, and
     hard-link targets outside the archive root.
   - Pass 2 unpacks directories, files, symlinks and hard links with
     `tar`/`flate2`. Character/block devices and FIFOs are skipped and counted.
     Modes are masked to `0o777`, so setuid/setgid/sticky bits never survive.
     Directory modes are applied last, deepest first.
5. Create `etc`, `tmp`, `dev`, `proc`, `sys`, `root`, `var/tmp` if missing and
   make `etc`, `tmp`, `var/tmp` writable.
6. Rename `rootfs.tmp` to `rootfs` (so a failed install leaves nothing behind),
   write `resolv.conf` and `instance.json`, delete the archive.
7. On any failure the whole instance directory is removed.

No script from the archive runs. Installation only unpacks files.

## Run flow (`build_shell_spec` + `build_command` + `run_capture`)

The session crate builds a `LaunchSpec`:

- `rootfs`: instance rootfs; `workdir`: `cwd` if it exists, otherwise `/root`
  if present, otherwise `/`.
- Default command: the distribution's shell from the catalog with `-l`
  (`/bin/bash -l` for Arch/Ubuntu, `/bin/sh -l` for Debian), if it exists in
  the rootfs; otherwise `/bin/sh`.
- Guest environment (nothing from the Android process leaks): `HOME=/root`,
  `USER=root`, `LOGNAME=root`, `SHELL`, `PATH`, `TERM`, `LANG=C.UTF-8`,
  `TMPDIR=/tmp`, `container=material-linux`.
- Binds: `instances/<name>/resolv.conf` → `/etc/resolv.conf`, plus extra binds
  from the caller (for example shared storage).
- PRoot flags (same conventions as Termux proot-distro):
  `--kill-on-exit`, `--rootfs=<rootfs>`, `--cwd=<workdir>`, `--bind=/dev`
  `--bind=/proc` `--bind=/sys`, `--bind=...`, `--change-id=0:0`.
  Termux builds also get `--link2symlink` and `-L`.
- The guest command is wrapped as `/usr/bin/env -i KEY=VALUE ... <command>`.
  PRoot therefore runs with its own private environment
  (`PROOT_TMP_DIR`, `PROOT_LOADER`, `PROOT_LOADER_32`, `LD_LIBRARY_PATH`), and
  the guest starts with exactly the variables listed above.

`run_capture` spawns the process with piped stdout/stderr, reads both on
threads (1 MiB cap each), polls `try_wait`, and kills the process on timeout.
`spawn_interactive` inherits the terminal streams. Both report `exit_code`,
`success`, `timed_out`, `stdout`, `stderr`, `duration_ms`.

`PtySession` runs a launch spec on a new pseudo-terminal (`posix_openpt` +
`grantpt` + `unlockpt` + `ptsname`). The child gets the slave as stdin/stdout/
stderr, calls `setsid()` and makes it the controlling terminal
(`TIOCSCTTY`), so it is a real terminal: line editing, job control, `Ctrl-C`,
`isatty()` and `TIOCSWINSZ` resize (`SIGWINCH`) work. `read(timeout)` polls the
master and returns data, timeout or EOF; `write_input` sends keystrokes;
`terminate` signals the foreground process group and the session leader.
`--kill-on-exit` makes PRoot end the whole guest tree. The CLI `shell`
command and the Android Console tab use it; Ctrl-C is forwarded as the byte
`0x03`, not as a host signal.

The chroot backend uses `pre_exec` to call `chroot`, `chdir`, `setgid`,
`setuid`; system directories are bind-mounted onto the rootfs with `mount(2)`
before spawning. It requires real root or equivalent privileges; never
`--change-id`-style faking.

## Android packaging and JNI

- `libmaterial_linux_rt.so` is the Rust `cdylib` compiled for
  `aarch64-linux-android` (API 28).
- PRoot comes from Termux packages: `libproot.so` (the `proot` PIE executable
  with interpreter `/system/bin/linker64`), `libprootloader.so` (static loader
  handed to PRoot through `PROOT_LOADER`), `libtalloc.so` and
  `libandroid-shmem.so`. They live in the read-only native library directory,
  because Android 10+ blocks executing files from writable app data. `PROOT_TMP_DIR`
  points at the writable app data `tmp/` folder.
- `LD_LIBRARY_PATH` is set to the native library directory so `linker64` finds
  `libtalloc.so` and `libandroid-shmem.so`.
- JNI functions (Kotlin object `dev.materiallinux.app.RuntimeBridge`) all take
  `dataRoot` and, where needed, `nativeLibDir` as strings, and return JSON:
  `nativeInfo`, `nativeInstall`, `nativeRestore`, `nativeList`, `nativeRemove`,
  `nativeStorage`, `nativeBackup`, `nativeVerify`, `nativeUpdatePlan`,
  `nativeRunCommand`, `nativeDesktopReadiness`, `nativeGpuDecision`,
  `nativeAudioPlan`. Errors are thrown as `RuntimeException` with the message
  from `runtime_core::Error`.
- Calls block; the app runs them in `Dispatchers.IO`.
- Progress and cancel: `nativeOperationCreate` returns an id that is passed
  to `nativeInstall`, `nativeRestore` and `nativeBackup`. A `Progress`
  implementation stores the latest event (`stage`, `done`, `total`, `message`,
  `fraction`, `cancelled`) in a process-wide registry; the app polls
  `nativeOperationStatus(id)` from another coroutine and calls
  `nativeOperationCancel(id)` for the Cancel button. Download, extraction and
  backup check `Progress::is_cancelled()` between small units of work, remove
  their `.part` files and return `Error::Canceled`. `nativeOperationRelease`
  removes the record.
- Terminal sessions: `nativeSessionStart` starts the instance's login shell on
  a PTY and returns `{session_id, pid}`. `nativeSessionRead(id, timeoutMs)`
  blocks up to 5 seconds and returns `{data: base64, eof, exit_code, running}`;
  output is Base64 so partial UTF-8 sequences and control bytes survive.
  `nativeSessionWrite`, `nativeSessionResize`, `nativeSessionStop` and
  `nativeSessionClose` control the session. Sessions live in a Rust registry
  keyed by id.
- The foreground service `RuntimeWorkService` (`foregroundServiceType=
  "dataSync"`, permissions `FOREGROUND_SERVICE` and
  `FOREGROUND_SERVICE_DATA_SYNC`) is started when an install, restore or
  backup begins and stopped when it ends. It keeps the app process alive while
  the work runs and shows progress in a low-importance notification. Without
  it, Android could kill the process when the user switches apps.
- The Console tab converts raw terminal output into lines with a small
  renderer (`TerminalBuffer`): carriage return, line feed, backspace, tab and
  the common CSI cursor/erase sequences are applied; colour and mode
  sequences are dropped. It is not a full terminal emulator.

## Security model

- No root requirement. The default backend never calls privileged syscalls.
- PRoot's `--change-id=0:0` is a syscall-level illusion (`getuid()` returns 0
  inside the guest); kernel access checks still use the app's real UID.
- Everything the runtime writes stays inside the app's private data directory.
  The only paths shared with the guest are explicit binds (`resolv.conf`,
  `/dev`, `/proc`, `/sys`, optional user binds).
- Archives are pinned by SHA-256 and size over HTTPS. Archives are untrusted
  input: path traversal, hard-link escapes, device nodes and setuid bits are
  handled as described above.
- DNS configuration accepts only IP literals, so a crafted string cannot inject
  extra `resolv.conf` lines.
- `resolv.conf` is regenerated before each session.
- Chroot backend is opt-in and refuses to start without real root.

## Milestones

Implemented in this code base:

- **Milestone 1 — runtime foundation:** PRoot process backend, layout, hashing,
  verified downloads.
- **Milestone 2 — distribution manager:** catalog, install, import, backup,
  restore, remove, verify, update plan, storage.
- **Milestone 3 — interactive sessions:** PTY terminal (runtime, CLI `shell`,
  JNI sessions, Console tab), progress and cancel for install/restore/backup,
  foreground service so long work survives backgrounding.

Planned (not in this code base):

1. **Milestone 4 — Graphics:** an Android `SurfaceView`/`SurfaceTexture` host
   with EGL/Vulkan external-memory or texture sharing, and a compositor process
   in the guest that speaks Wayland to guest clients (for example `weston` with
   the headless/Android backend, or a small custom compositor).
   `runtime-graphics` already selects the target path from reported
   capabilities.
2. **Milestone 5 — Desktop shell:** Material You shell on the Android side
   (launcher, dock, widgets, quick settings, workspace switcher) that drives
   the compositor's windows; Hyprland only if the compatibility checks pass on
   a real device.
3. **Milestone 6 — Input and Android integration:** Android
   `MotionEvent`/`KeyEvent` → pointer/keyboard events for the compositor
   (input mapping model already exists in `runtime-input`), audio bridge
   (native AAudio/Oboe output stream plus a small PCM transport), shared
   storage, external display.
4. **Milestone 7 — Optimization:** measure cold start, session start, idle
   RSS, GPU frame time and input latency on the target device (MediaTek
   Dimensity 1200, Mali-G77 MC9).
