# Architecture

## Goals and non-goals

Material Linux runs a native ARM64 Linux userspace on the Android kernel. It
does not emulate a CPU (no QEMU) and does not boot a second kernel. The guest
is a directory tree (the root filesystem) plus processes that PRoot makes see
that tree as `/`.

Non-goals for Milestones 1-2 (this code base):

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
   ├── runtime-process (PRoot / chroot command plans, capture, registry)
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
| `runtime-process` | `LaunchSpec` → `CommandPlan`, PRoot argument construction, chroot pre-exec hook, spawn/capture/wait with timeout, process registry | Uses `libc` for signals and chroot |
| `runtime-distribution` | Pinned catalog, install/import, backup/restore, remove, verify, update plan, storage report, `resolv.conf` generation | No |
| `runtime-session` | Builds the guest environment and bind list, inspects desktop readiness | No |
| `runtime-graphics` | `GpuCapabilities` → `RenderDecision` policy; `COMPOSITOR_IMPLEMENTED = false` | No |
| `runtime-input` | `InputMapping` preference model with validation and JSON storage | No |
| `runtime-audio` | `AudioCapabilities` → `AudioPlan`; `AUDIO_BRIDGE_IMPLEMENTED = false` | No |
| `runtime-android` | JNI functions `Java_dev_materiallinux_app_RuntimeBridge_native*` | JNI |
| `rt-cli` | Host CLI: `info`, `catalog`, `install`, `import`, `list`, `remove`, `storage`, `backup`, `restore`, `verify`, `readiness`, `update-plan`, `run`, `gpu-policy`, `audio-plan` | No |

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
`spawn_interactive` inherits the terminal streams (used by the CLI). Both
report `exit_code`, `success`, `timed_out`, `stdout`, `stderr`, `duration_ms`.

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
- Calls block; the app runs them in `Dispatchers.IO`. There is no live
  progress callback in JNI yet; the app shows an indeterminate overlay.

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

## Planned Milestones 3-6 (not in this code base)

1. **Graphics:** an Android `SurfaceView`/`SurfaceTexture` host with EGL/Vulkan
   external-memory or texture sharing, and a compositor process in the guest
   that speaks Wayland to guest clients (for example `weston` with the
   headless/Android backend, or a small custom compositor). `runtime-graphics`
   already selects the target path from reported capabilities.
2. **Desktop shell:** Material You shell on the Android side (launcher, dock,
   widgets, quick settings, workspace switcher) that drives the compositor's
   windows; Hyprland only if the compatibility checks pass on a real device.
3. **Input:** Android `MotionEvent`/`KeyEvent` → pointer/keyboard events for
   the compositor; input mapping model already exists in `runtime-input`.
4. **Audio:** native AAudio/Oboe output stream plus a small PCM transport
   (Unix socket) and a PulseAudio/PipeWire module or client in the guest.
5. **Optimization:** measure cold start, session start, idle RSS, GPU frame
   time and input latency on the target device (MediaTek Dimensity 1200,
   Mali-G77 MC9).
