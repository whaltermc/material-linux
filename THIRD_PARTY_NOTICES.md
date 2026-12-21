# Third-party notices

The app bundles these files from the Termux package repository
(`https://packages.termux.dev/apt/termux-main`, arm64 packages, fetched
2026-12-21). They are not stored in git; `scripts/fetch-android-runtime-deps.sh`
downloads them with pinned SHA-256 hashes.

| File in APK | Source package | Version | License |
| --- | --- | --- | --- |
| `libproot.so` | `proot` (Termux fork of PRoot, https://github.com/termux/proot) | 5.1.107-105 | GPL-2.0-or-later |
| `libprootloader.so` | `proot` (the PRoot loader) | 5.1.107-105 | GPL-2.0-or-later |
| `libtalloc.so` | `libtalloc` (Samba talloc) | 2.6.0 | LGPL-3.0-or-later |
| `libandroid-shmem.so` | `libandroid-shmem` (https://github.com/termux/libandroid-shmem) | 0.7 | BSD-3-Clause |

`libproot.so` is the unmodified Termux `proot` executable except that the
dynamic dependency name `libtalloc.so.2` is rewritten in place to
`libtalloc.so` (same byte length) so that Android extracts the library from the
APK. The patch is done by `scripts/fetch-android-runtime-deps.sh`.

The Rust crates in this repository use these third-party libraries under their
respective licenses (see `Cargo.lock` for exact versions): `serde`,
`serde_json`, `thiserror`, `sha2`, `hex`, `flate2`, `tar`, `walkdir`, `libc`,
`ureq` (with `rustls` and `ring`), `clap`, `jni` and development-only
`tempfile`.

The Android app uses AndroidX libraries (Apache-2.0): Compose, Material 3,
Activity, Lifecycle, Core.
