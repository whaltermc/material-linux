# Material Linux

Native ARM64 Linux userspace for Android. No QEMU, no full virtual machine.

Material Linux runs Linux distributions on the Android kernel through
[PRoot](https://github.com/termux/proot) (ptrace based, rootless) and wraps them
in a Material You Android app written in Kotlin and Jetpack Compose. The core
runtime is written in Rust.

> **Honest status:** this repository contains a working **runtime foundation**
> (Milestone 1), a working **distribution manager** (Milestone 2) and
> **interactive sessions** (Milestone 3: PTY terminal, progress and cancel,
> foreground service). The desktop compositor, GPU display bridge, input
> bridge, audio bridge and external display support are **not implemented**
> (Milestones 4-7). The runtime never claims that a Linux kernel boots: it
> runs Linux *userspace* on the kernel that Android already runs.

## What works today

| Area | Status | Notes |
| --- | --- | --- |
| PRoot process backend (rootless) | Implemented, tested on an x86_64 host | `crates/runtime-process`, `crates/runtime-session` |
| Optional chroot backend | Written, not tested | Needs root or equivalent privileges |
| Safe rootfs extraction | Implemented, unit tested | Rejects escaping paths, skips device nodes, strips setuid/setgid/sticky |
| HTTPS download with pinned SHA-256 | Implemented, unit tested | Checksums of all three catalog archives verified by download |
| Distribution manager: Arch, Debian, Ubuntu | Implemented, unit tested | Install, list, verify, backup, restore, remove, update plan, storage report |
| Run commands in an instance | Implemented, tested on host | Via `/bin/sh -c`, clean environment, timeout, exit code |
| Interactive terminal (PTY) | Implemented, tested on host | Console tab and CLI `shell`; real pseudo-terminal with job control, Ctrl-C and resize |
| Progress and cancellation | Implemented, unit tested on host | Polled progress; download, extraction and backup stop cleanly on cancel |
| Foreground service for long work | Implemented, builds in APK | Keeps installs, backups and restores alive in the background; not yet run on a device |
| Android app (Compose, Material 3, dynamic color) | Builds to a debug APK | Not yet run on a physical device |
| JNI bridge | Builds for `arm64-v8a` | `libmaterial_linux_rt.so` is in the APK |
| Desktop compositor / Wayland bridge | **Not implemented** | Milestones 4-5 |
| Touch, keyboard, mouse, audio, external display | **Not implemented** | Milestone 6 |

See [docs/LIMITATIONS.md](docs/LIMITATIONS.md) for the complete list, including
what was not tested.

## Repository layout

```
Cargo.toml                  Rust workspace
crates/
  runtime-core              errors, data layout, hashing, progress events
  runtime-network           HTTPS downloads, SHA-256 verification
  runtime-filesystem        safe archive extraction, backups, directory helpers
  runtime-process           PRoot / chroot backends, command building, PTY sessions, process registry
  runtime-distribution      catalog, install, backup, restore, remove, storage
  runtime-session           guest environment, session spec, desktop readiness report
  runtime-graphics          GPU capability model and render-path policy (planning only)
  runtime-input             input mapping model (stored preference, no bridge yet)
  runtime-audio             audio bridge plan (planning only)
  runtime-android           JNI bridge: operations, PTY sessions, Base64 (the only crate that depends on JNI)
  rt-cli                    `material-linux-rt` command line tool (host testing and debugging)
android/                    Android app (Kotlin, Compose, Material 3)
scripts/                    fetch PRoot files, build the runtime, build the APK
docs/                       architecture, research notes, limitations
```

## Build the Android app

Requirements: Rust (stable, with the `aarch64-linux-android` target), Android
SDK with platform 35 and build-tools 35.0.0, Android NDK r26 or newer, JDK 17+,
`python3`, `curl`, `unzip`, `ar` and `tar`.

```bash
export ANDROID_HOME=~/Android/Sdk        # or your SDK path
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.0.12077973
export JAVA_HOME=/path/to/jdk17
./scripts/build-apk.sh
# APK: android/app/build/outputs/apk/debug/app-debug.apk
```

`build-apk.sh` runs three steps:

1. `scripts/fetch-android-runtime-deps.sh` downloads the Termux PRoot package
   for arm64, its two libraries and the loader, checks their SHA-256, and
   copies them into `android/app/src/main/jniLibs/arm64-v8a/` as
   `libproot.so`, `libprootloader.so`, `libtalloc.so` and
   `libandroid-shmem.so`. The `libtalloc.so.2` dependency is rewritten in
   place to `libtalloc.so` so Android packages it as a native library.
2. `scripts/build-android-runtime.sh` cross-compiles `runtime-android` to
   `aarch64-linux-android` and copies `libmaterial_linux_rt.so` into the same
   folder.
3. Gradle builds the debug APK with `useLegacyPackaging = true` so the native
   files are extracted and executable in the app's read-only native library
   directory (Android 10+ blocks `execve` of files in writable app data).

The APK is built for `arm64-v8a` only, `minSdk 28`, `targetSdk 35`.

## Use the runtime on a Linux host (no Android needed)

The CLI accepts any PRoot executable. For example, with a static
[proot-me](https://github.com/proot-me/proot/releases) build on x86_64:

```bash
cargo build -p rt-cli
CLI=./target/debug/material-linux-rt
DATA="--data-root /tmp/ml-data --proot /path/to/proot"

# Import an x86_64 root filesystem on an x86_64 host (the catalog is ARM64)
$CLI $DATA import ubuntu-base-amd64.tar.gz ubuntu
$CLI $DATA run ubuntu --capture -- /bin/sh -c 'cat /etc/os-release; uname -m; id'
$CLI $DATA backup ubuntu
$CLI $DATA restore /tmp/ml-data/backups/ubuntu-<timestamp>.tar.gz ubuntu-copy
$CLI $DATA remove ubuntu-copy
```

On an ARM64 Linux host the catalog command works directly with an ARM64 PRoot:

```bash
$CLI --data-root /tmp/ml-data --tool-dir /path/with/proot install ubuntu ubuntu
```

`scripts/host-e2e-test.sh` runs this flow automatically on x86_64 with the
static proot-me build and the Ubuntu amd64 base rootfs.

CLI commands: `info`, `catalog`, `install`, `import`, `list`, `remove`,
`storage`, `backup`, `restore`, `verify`, `readiness`, `update-plan`, `run`,
`shell`, `gpu-policy`, `audio-plan`. `shell <name>` opens an interactive
pseudo-terminal session; Ctrl-C during `install`/`restore`/`backup` cancels
the operation cleanly.

## Tests

```bash
cargo test --workspace     # unit tests for every crate; no network needed
```

The distribution tests use small generated synthetic archives. The catalog
checksums were checked separately by downloading the three real archives and
hashing them; see [docs/RESEARCH.md](docs/RESEARCH.md).

## The Android app

Four screens:

- **Home**: runtime version, backends, storage, what works and what does not.
- **Distros**: installed instances (backup, verify, update command, remove) and
  the catalog (Arch Linux ARM, Debian, Ubuntu Base) with pinned checksums.
  Restore a `.tar.gz` backup or rootfs from the device's file picker.
- **Console**: start an interactive shell inside an instance on a real
  pseudo-terminal (through PRoot). Type a command and press Enter; chips send
  Ctrl+C, Ctrl+D, Tab, Esc and arrow keys. Output is shown in a small
  line-based terminal view (colours are dropped, not rendered).
- **Desktop**: device graphics and audio capability report, the render path
  the runtime would target, and a readiness report for an instance. This screen
  reports limits; it does not start a desktop.

Colors come from the user's wallpaper on Android 12+ through the Material You
dynamic color schemes. Long operations (install, restore, backup) run on a
background thread with a progress overlay that shows the stage, bytes and
fraction, plus a Cancel button. A foreground service with a notification keeps
the work alive when the app goes to the background.

## How it runs Linux without QEMU

- The guest binaries are ARM64 and execute natively on the ARM64 Android
  device. There is no CPU emulation.
- PRoot uses `ptrace` to intercept path and identity related system calls of
  the guest process tree, so the guest sees its own root filesystem while the
  kernel still applies Android's security rules to the app.
- `/dev`, `/proc` and `/sys` are bound from Android into the guest; a generated
  `resolv.conf` is bound over `/etc/resolv.conf` because Android has none.
- `--change-id=0:0` only *appears* to make the guest root. It grants no real
  privilege. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
  [docs/RESEARCH.md](docs/RESEARCH.md).

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) - components, data layout, JNI
  API, security model.
- [docs/RESEARCH.md](docs/RESEARCH.md) - findings and sources on PRoot, rootfs
  artifacts, Hyprland, graphics, audio and input.
- [docs/LIMITATIONS.md](docs/LIMITATIONS.md) - known limits and untested parts.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) - bundled third-party files.

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)). The bundled Termux PRoot binary is
GPL-2.0-or-later.
