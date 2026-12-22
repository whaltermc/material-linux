# Research notes

Findings from inspecting upstream projects and testing artifacts on 2026-12-21.
This file records what was verified and what remains an assumption.

## 1. Running Linux userspace on the Android kernel

An ordinary Android app is an unprivileged, SELinux-confined process. It cannot
call `mount(2)`, `chroot(2)`, `unshare(2)` or `pivot_root(2)` usefully, and it
does not own the kernel. Native ARM64 Linux binaries do execute directly on the
device CPU, so the only missing part is the filesystem and identity view.

**PRoot** provides that view with `ptrace`: it intercepts path and identity
related syscalls of the guest process tree and rewrites them. No kernel
feature, module or root is needed.

- Upstream: <https://github.com/proot-me/proot> (v5.5.0 static build used for
  host tests, SHA-256 `db1853...91ec0` from the release `SHA256SUMS`).
- Android: Termux maintains a patched fork,
  <https://github.com/termux/proot>. Termux package `proot 5.1.107-105`
  (`pool/main/p/proot/proot_5.1.107.105_aarch64.deb`, SHA-256
  `da329490...b1439`) is what the app bundles, together with `libtalloc 2.6.0`
  and `libandroid-shmem 0.7`.
- Termux documents that PRoot can make a program *appear* as uid 0 but
  "does not provide any way for the real privilege escalation":
  <https://wiki.termux.com/wiki/PRoot>.
- PRoot argument conventions were taken from proot-distro's
  `proot_distro/session_command.py`: `--kill-on-exit`, `--change-id=0:0`,
  `--rootfs=`, `--cwd=`, `--bind=/dev`, `--bind=/proc`, `--bind=/sys`,
  `--link2symlink`, `-L` (lstat fix for package manager symlinks, on Termux).
  Source: <https://github.com/termux/proot-distro>.

### Android-specific execution limits

- **W^X (Android 10+):** an app with `targetSdkVersion >= 29` cannot `execve()`
  files under its writable data directory, because of SELinux policy. This is
  why the PRoot files are packaged as `lib*.so` and executed from the read-only
  native library directory. Reference: Termux wiki "Termux execution
  environment",
  <https://github.com/termux/termux-packages/wiki/Termux-execution-environment>.
- Termux's Play Store build discussion lists the limits PRoot depends on and
  what could break in future Android releases: `ptrace` availability for the
  app, `PROT_EXEC` on memory mappings, seccomp filters and 16 KiB page sizes:
  <https://github.com/termux/termux-app/discussions/5427>.
- PRoot needs a writable temp directory for its loader unless `PROOT_LOADER`
  points to an existing loader file; the app sets `PROOT_LOADER` to the
  packaged `libprootloader.so` and `PROOT_TMP_DIR` to the app's `tmp/` folder.
- Termux packages are built for Termux's own prefix
  (`/data/data/com.termux/files/usr`), so the bundled `libproot.so`,
  `libtalloc.so` and `libandroid-shmem.so` have an `RPATH` pointing there. The
  runtime sets `LD_LIBRARY_PATH` to the native library directory instead.

**What still needs root or extra device support:** real `mount`, namespaces,
cgroups, loop devices, DRM/KMS master access, raw GPU or input device access,
loading kernel modules, changing kernel settings.

## 2. Root filesystem artifacts (checksums verified by download)

All three archives were downloaded on 2026-12-21 and hashed locally. The pinned
values are in `crates/runtime-distribution/src/catalog.rs`.

| Distro | URL | Bytes | SHA-256 |
| --- | --- | --- | --- |
| Arch Linux ARM 2026.08 aarch64 | `https://ca.us.mirror.archlinuxarm.org/os/multi/ArchLinuxARM-2026.08-aarch64-rootfs.tar.gz` | 829,367,415 | `42a4eeaa...1b9b319` |
| Debian trixie slim arm64 (20261005) | `https://raw.githubusercontent.com/debuerreotype/docker-debian-artifacts/cf1f4a45447842b45e9952e0f018ae734a7341c7/trixie/slim/oci/blobs/rootfs.tar.gz` | 30,200,282 | `bbeda6b4...b5fa21ba` |
| Ubuntu Base 24.04.5 arm64 | `https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/ubuntu-base-24.04.5-base-arm64.tar.gz` | 29,936,675 | `a91d5a93...f05914f2` |

Notes:

- Arch Linux ARM publishes `ArchLinuxARM-aarch64-latest.tar.gz` (a redirect to
  the dated `multi/ArchLinuxARM-<date>-aarch64-rootfs.tar.gz`), plus `.md5`
  and `.sig` files, signed with key `68B3537F39A313B3E574D06777193F152BDBE6A6`:
  <https://archlinuxarm.org/about/downloads>. On 2026-12-21 the host
  `os.archlinuxarm.org` failed TLS certificate verification from this test
  machine (`no alternative certificate subject name`), so the catalog uses the
  official California mirror with the dated path. **PGP signature verification
  is not implemented**; trust comes from the pinned SHA-256 over HTTPS.
- Debian uses the reproducible rootfs artifacts built by debuerreotype for the
  official `arm64v8/debian` image. The URL is pinned to the artifact commit
  `cf1f4a45...` and the hash equals the layer digest in that commit's
  `image-manifest.json`. The artifact is the *slim* variant (smaller, no docs
  or man pages). Checksums are also published at <https://docker.debian.net/>.
- Ubuntu Base publishes `SHA256SUMS` next to the archives on
  <https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/>; the pinned
  hash matches that file and the downloaded bytes.

## 3. Can actual Hyprland run here?

**Assessment: not reliably, and it is not advertised.**

[Hypryland](https://hypr.land/) is a Wayland compositor built on Aquamarine.
To present windows it needs either:

- a DRM/KMS device it can become master of (the normal bare-metal backend), or
- a parent Wayland compositor to run nested inside, plus EGL/GBM buffer
  sharing, libinput/udev access for input devices and a session bus.

In the current PRoot environment:

- `/dev` is a bind of Android's `/dev`. An unprivileged Android app normally
  cannot open `/dev/dri/card*` or become DRM master; SELinux policy controls
  what it can open. udev is not available.
- `/proc` and `/sys` are Android's. There are no cgroups or namespaces for the
  guest, and no logind/seat management.
- There is no host Wayland compositor in the app yet that guest clients could
  connect to, and no dmabuf/`AHardwareBuffer` sharing bridge.
- Hyprland is also heavy for mobile hardware and targets x86_64/ARM64 desktops
  with full DRM and input stacks; it is not designed to run on Android's
  SurfaceFlinger stack.

Therefore the project will **not** present a custom compositor as Hyprland. The
planned path (Milestones 3-4) is an Android-side Wayland host plus a separate
lightweight compositor inside the guest, with a Material You shell on the
Android side. `runtime-session::inspect_desktop_readiness` reports whether a
Hyprland binary is present in an instance, but `can_start_desktop` is always
`false` and the text says why.

## 4. Graphics path (analysis, not implemented)

- An Android app draws through its own window surface. Two surfaces are
  reachable from native code: `SurfaceView` (SurfaceControl backed, can be
  placed in the view hierarchy, supports `setZOrderMediaOverlay`, etc.) and
  `SurfaceTexture`/`Surface` pairs. `SurfaceControl` itself is a hidden or
  system API for third-party apps; apps use `SurfaceView`, `TextureView` or
  `Presentation`.
- Inside the app, EGL/OpenGL ES and Vulkan work on those surfaces, giving
  access to the GPU (the target device, MediaTek Dimensity 1200 with
  Mali-G77 MC9, supports Vulkan 1.1 and OpenGL ES 3.2).
- However, "the app can render with Vulkan/EGL" is **not** the same as "a Linux
  compositor in PRoot gets a GPU". A guest compositor needs its rendering
  buffers turned into Android graphics buffers, through `AHardwareBuffer`,
  `EGLImage`/dmabuf or an external-memory Vulkan path, and a Wayland protocol
  bridge for buffers, input and window state. Zero-copy requires device and
  driver support for the chosen sharing mechanism; otherwise a CPU copy is
  needed.
- `runtime-graphics` chooses a *target* path from capability facts:
  `VulkanExternalMemory` when a Wayland host exists and Vulkan >= 1.1 is
  reported; `GlesEglExternalTexture` when only OpenGL ES >= 3.0 is available;
  `SoftwareFallback` otherwise. `COMPOSITOR_IMPLEMENTED` is `false`, so no
  caller can treat the decision as a working accelerated desktop.
- Android 15+ devices may use 16 KiB memory pages. Native libraries and loaders
  must be built for that page size. The Termux PRoot build bundled here was
  not verified for 16 KiB page devices.

## 5. Audio (analysis, not implemented)

- Android offers AAudio from API 26 (the app's `minSdk` is 28) and Oboe as a
  C++ wrapper, with a low-latency output path on devices that report
  `FEATURE_AUDIO_LOW_LATENCY`.
- A guest Linux desktop expects PulseAudio or PipeWire. The planned bridge is
  a small PulseAudio client or PipeWire module in the guest that sends PCM
  over a local socket to a native Android output stream, with sample rate and
  burst size taken from `AudioManager` properties.
- `runtime-audio` returns a plan only (`AUDIO_BRIDGE_IMPLEMENTED = false`). No
  audio is carried today.

## 6. Input and external display (not implemented)

- Touch and keyboard events arrive as `MotionEvent`/`KeyEvent` in the app or as
  `InputDevice` events from the Android input stack. A bridge must translate
  them into the protocol of the chosen compositor (Wayland pointer/keyboard, or
  a custom protocol). USB and Bluetooth keyboards and mice work through
  Android's input stack when the app has focus, so no extra permission is
  needed for simple key and pointer events.
- External displays are reachable through `DisplayManager`/`Presentation` or
  `MediaProjection`; the compositor host could create a presentation surface
  there. Not implemented.
- `runtime-input` stores and validates input mappings only.

## 7. Interactive sessions and background work (analysis)

- **Pseudo-terminal:** Linux and Android (bionic) both provide
  `posix_openpt`, `grantpt`, `unlockpt`, `ptsname`, `tcgetpgrp` and
  `TIOCSWINSZ`. A child started with the PTY slave as stdin/stdout/stderr,
  `setsid()` and `TIOCSCTTY` gets a controlling terminal, so the guest line
  discipline handles echo, line editing and `Ctrl-C` (`0x03`) without extra
  code. The app opens the PTY in its own process; no Android permission is
  needed for a PTY.
- **Signals through PRoot:** writing `0x03` to the master sends `SIGINT` to the
  guest foreground process group from the kernel's terminal driver, so PRoot
  does not need to forward Ctrl-C specially. `--kill-on-exit` ends the whole
  guest tree when the PRoot process dies.
- **Foreground service:** a `dataSync` foreground service with a low-importance
  notification is the standard way to keep an app process alive during a long
  download or extraction. Android 14+ requires the service type and the
  `FOREGROUND_SERVICE_DATA_SYNC` permission; Android 15 adds a 6 hour per
  24 hour limit for `dataSync`. The service is started from a visible activity,
  which is allowed without a background-start exemption.
- **Progress transport:** calling back into the JVM from worker threads needs a
  cached global reference and `AttachCurrentThread`. A polled snapshot
  (`nativeOperationStatus(id)` every 250 ms) is simpler and avoids JNI calls
  while other JNI functions hold the environment. Terminal bytes travel as
  Base64 inside JSON so partial UTF-8 sequences and control bytes are not
  corrupted.
- **Rendering terminal output:** Compose `Text` does not process ANSI escape
  sequences. The app applies the common CSI sequences to a small line buffer
  and drops colour sequences; a full emulator (for example a terminal widget
  written from scratch or a VT parser library) would be needed for curses
  programs.

## 8. Host test result

Verified on this x86_64 Linux host (gVisor sandbox kernel):

- `cargo test --workspace`: all unit tests pass, including PTY tests (real
  terminal, input and EOF, Ctrl-C, resize, terminate), cancellation tests and
  Base64 tests.
- `scripts/host-e2e-test.sh` with static proot-me v5.5.0 and the Ubuntu 24.04
  amd64 base rootfs: verified import, PRoot command execution (guest
  `/etc/os-release`, `uname -m`, clean `HOME`/`USER`), `resolv.conf` bind,
  writes to the guest, hard links, interactive stdio exit code forwarding,
  PTY `shell` session (isatty output and exit code through PRoot), timeout
  kill, backup, restore, run from restored instance, readiness report and
  removal.
- Limitation of that host: the static proot-me build on this sandbox did not
  make `id` report uid 0 with `--change-id=0:0` or `-0`; user-id faking was
  therefore not verified here. Termux PRoot and proot-distro use the same
  flag, and the runtime passes it unchanged.

Not verified anywhere yet: running the APK on an ARM64 Android device, the
bundled Termux PRoot files on Android, `libmaterial_linux_rt.so` JNI calls on
Android, the chroot backend (needs root), and the three real ARM64 catalog
downloads through the Android app.
