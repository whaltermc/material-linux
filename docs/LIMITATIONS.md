# Limitations

This list is deliberately explicit. Anything marked "not verified" was built
or reasoned about but not observed working.

## Not implemented (Milestones 4-7)

- No Wayland compositor and no Android display bridge. There is no accelerated
  desktop path yet. `runtime-graphics` only selects a target path.
- No Hyprland session. `runtime-session` only checks whether a Hyprland binary
  exists in an instance and always reports `can_start_desktop = false`.
- No Material You desktop shell, launcher, dock, widgets, workspace switcher,
  quick settings or notification center inside a Linux session. The Android app
  itself uses Material 3 and Material You colors.
- No input bridge for touch, physical/Bluetooth keyboards, mouse, trackpad or
  USB peripherals. `runtime-input` only stores mappings. (A physical keyboard
  types into the Console tab's text field, which is not the same as a desktop
  input bridge.)
- No audio bridge. `runtime-audio` only returns a plan.
- No external display support.

## Interactive terminal and background work (Milestone 3)

- The Console tab is a text field plus output view, not a full terminal
  emulator. Output goes through a small line renderer (`TerminalBuffer`):
  carriage return, line feed, backspace, tab and basic CSI cursor/erase
  sequences work; colours, bold/underline, mouse reporting, the alternate screen
  and scroll regions are ignored. Full-screen curses programs (for example
  `htop`, `vim`, `less`) may look wrong. The CLI `shell` command avoids the
  renderer: it passes raw terminal bytes through and runs the host terminal in
  raw mode.
- In the app, input is sent when the user presses Enter or a key chip, not per
  keystroke. Shell line editing works because the guest line discipline sees the
  bytes, but interactive prompts that need a single key without Enter (for
  example a password prompt) need a trailing newline or the key chips.
- Pasting text into the input field is possible; there is no clipboard bridge
  from the guest to Android and no multi-touch terminal selection.
- Terminal output is capped in the renderer (last 2000 lines).
- Terminal sessions keep running while the app process lives. There is no
  foreground service for the terminal; switching apps may let Android stop it.
  Starting a new terminal, changing the selected instance or removing the
  instance stops the old session.
- Progress is polled by the app every 250 ms; there is no push callback from
  the worker thread.
- Cancel is checked between small units of work: once per 128 KiB download
  chunk, once per archive entry during extraction and once per file during a
  backup. A single very large file being read or written delays cancellation
  slightly. Install removes its partial `rootfs.tmp` and `.part` download;
  backup removes its `.part` file.
- `nativeRunCommand` (one command, 30 s timeout) still exists in the JNI layer
  but the Console tab now uses PTY sessions instead.
- The foreground service is type `dataSync`. Android 15 limits `dataSync`
  foreground services to 6 hours per 24 hours; an Arch Linux ARM install on a
  slow connection could hit that limit.
- The foreground notification is low importance. Android 13+ does not require a
  notification permission for the service to run, but the notification may be
  hidden in the shade when notifications are denied; the service still keeps
  the process alive.
- If the app process is killed anyway, the install leaves `rootfs.tmp` and a
  `.part` download behind; the next install with the same name removes them.

## Not verified on a real device

- The APK has not been installed or run on an Android device. The APK builds,
  and its native files are packaged, but no on-device behavior was observed.
- The bundled Termux PRoot files (`libproot.so`, `libprootloader.so`,
  `libtalloc.so`, `libandroid-shmem.so`) were only inspected and their dynamic
  dependencies verified with `llvm-readelf`. They were not executed on ARM64
  Android. In particular these behaviors are untested on device:
  - executing `libproot.so` from the app's native library directory,
  - `PROOT_LOADER` pointing to `libprootloader.so`,
  - `LD_LIBRARY_PATH` loading `libtalloc.so` and `libandroid-shmem.so` after the
    `libtalloc.so.2` → `libtalloc.so` rewrite,
  - `--link2symlink` and `-L` with the Termux build,
  - uid/gid faking with `--change-id=0:0`.
- The JNI functions were compiled and linked for `aarch64-linux-android`, but
  they were never called from the Android runtime.
- PTY sessions, progress polling and cancellation were tested on the host
  (Rust unit tests and the CLI), not through the JNI layer or on a device. In
  particular these Android-specific things are unverified: `posix_openpt` /
  `ptsname` in the app sandbox, starting `RuntimeWorkService` on Android 14+
  with `foregroundServiceType="dataSync"`, and the notification channel.
- The Console screen, progress overlay and Cancel button were not viewed on a
  device or emulator; the app was only compiled.
- The app was not opened on a device; the Compose UI was not visually reviewed.
- 16 KiB page size devices (some Android 15+ devices) were not tested. The
  Termux PRoot build may need a newer package for those devices.

## Host verification limits

- Host end-to-end tests ran on x86_64 only, with a static upstream PRoot build
  and the Ubuntu amd64 rootfs. The ARM64 catalog archives were downloaded and
  their checksums verified, but they were not executed (the host cannot run
  ARM64 binaries).
- On the test sandbox, the static PRoot build did not make `id` report uid 0
  after `--change-id=0:0`; user-id faking is unverified.
- The `--link2symlink` mode showed failures for writes under `/tmp` with
  proot-me in the gVisor sandbox. It is therefore enabled only by the Android
  bridge (matching proot-distro defaults) and left off by default in the CLI.
- The host end-to-end script runs the PTY `shell` command with piped input and
  checks `isatty` output and the exit code. Interactive raw-mode use on a real
  terminal, resize (`SIGWINCH`) and Ctrl-C forwarding are covered by Rust unit
  tests on a plain host command, not through PRoot.

## Chroot backend

- Written but never executed: the build environment had no root. It refuses to
  start when `geteuid() != 0`.
- It requires CAP_SYS_ADMIN for bind mounts of `/dev`, `/proc` and `/sys`.
- Bind mounts are not unmounted when the process exits. A caller must clean
  them up.

## Distribution management

- Trust is pinned SHA-256 over HTTPS. PGP signatures (Arch `.sig`) are not
  verified, and there is no independent signature trust root.
- The catalog is compiled in. There is no remote catalog update mechanism.
  Arch is pinned to the 2026.08 aarch64 release; Debian to the 20261005 trixie
  slim artifact; Ubuntu to 24.04.5 base. To update, change the URL, size and
  checksum in `crates/runtime-distribution/src/catalog.rs` together.
- The Debian artifact is the slim container rootfs, not a full Debian image.
- Updating packages is a plan only: the runtime never runs `pacman` or
  `apt-get` on its own. The user runs the returned command in the Console tab.
- Downloads have no resume and no parallel chunks. Arch Linux ARM is 829 MB.
- Extraction reads gzip archives twice (validate pass, then unpack pass), which
  adds time on large archives. Plain tar is supported; xz/zstd archives are not
  (the catalog does not need them).
- Install, backup and restore are blocking JNI calls. The Android UI shows an
  indeterminate overlay and there is no cancellation. Large installs keep
  running only while the app process stays alive (there is no foreground
  service yet).
- Backups are stored inside app-private storage (`backups/`). There is no
  share or export button; restore works from the system file picker, and
  picked files cannot be checked against a sidecar checksum.
- Removing an instance keeps its backups.
- `resolv.conf` defaults to `1.1.1.1` and `8.8.8.8`. Android's per-network DNS
  servers are not read automatically. On networks that block these servers,
  DNS inside the guest fails even though HTTPS downloads from the app work.
- IPv6-only networks and captive portals are not handled specially.

## Runtime behavior

- PRoot is syscall emulation. Programs that use `ptrace`, seccomp sandboxes,
  mount namespaces or kernel keyrings may fail. Performance is lower than real
  execution for syscall-heavy workloads.
- `/dev`, `/proc` and `/sys` are Android's. Guest processes can see Android's
  kernel version, and there is no device isolation beyond SELinux.
- The generated `resolv.conf` is a symlink-safe bind: if an instance's
  `/etc/resolv.conf` is itself a symlink (common for systemd-resolved setups),
  the bind target follows the existing path.
- The process registry only signals processes owned by the same app, which is
  the intended scope.
- No separate cleanup exists for stale `rootfs.tmp` directories after a crash;
  a new install into the same name removes them first.
