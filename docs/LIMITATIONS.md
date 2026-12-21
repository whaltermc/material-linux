# Limitations

This list is deliberately explicit. Anything marked "not verified" was built
or reasoned about but not observed working.

## Not implemented (Milestones 3-6)

- No Wayland compositor and no Android display bridge. There is no accelerated
  desktop path yet. `runtime-graphics` only selects a target path.
- No Hyprland session. `runtime-session` only checks whether a Hyprland binary
  exists in an instance and always reports `can_start_desktop = false`.
- No Material You desktop shell, launcher, dock, widgets, workspace switcher,
  quick settings or notification center inside a Linux session. The Android app
  itself uses Material 3 and Material You colors.
- No input bridge for touch, physical/Bluetooth keyboards, mouse, trackpad or
  USB peripherals. `runtime-input` only stores mappings.
- No audio bridge. `runtime-audio` only returns a plan.
- No external display support.
- No interactive terminal (pseudo-terminal). The Console tab runs one command
  through `/bin/sh -c` with a 30 second timeout and shows the output.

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
