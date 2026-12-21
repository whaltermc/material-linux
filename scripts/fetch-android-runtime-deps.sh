#!/usr/bin/env bash
# Fetch the PRoot files for arm64 Android from the Termux package repository.
#
# Termux maintains PRoot for Android (ptrace based, no root). The APK packages
# these files as lib*.so in the read-only native library directory, because
# Android 10+ blocks executing files from writable app directories.
#
# Output (android/app/src/main/jniLibs/arm64-v8a):
#   libproot.so           PRoot executable (Termux build, PIE, Android linker64)
#   libprootloader.so     statically linked PRoot loader (PROOT_LOADER)
#   libtalloc.so          talloc library used by PRoot
#   libandroid-shmem.so   Android shm emulation used by PRoot
#
# The libtalloc.so.2 dependency of libproot.so is rewritten in place to
# libtalloc.so so Android's package manager extracts it as a native library.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/android/app/src/main/jniLibs/arm64-v8a"
WORK="${TMPDIR:-/tmp}/material-linux-proot-fetch"
BASE="https://packages.termux.dev/apt/termux-main"

PROOT_DEB="pool/main/p/proot/proot_5.1.107.105_aarch64.deb"
PROOT_SHA="da329490a50b9708d3be17357013cb3cd1c20b84c1849b51d437cb19ea2b1439"
TALLOC_DEB="pool/main/libt/libtalloc/libtalloc_2.6.0_aarch64.deb"
TALLOC_SHA="9e1a28ccd53d96cf3f45ee51275f006f642cada4ee551dc38a1a96d4978d753d"
SHMEM_DEB="pool/main/liba/libandroid-shmem/libandroid-shmem_0.7_aarch64.deb"
SHMEM_SHA="0da3a24d558b93c92bcf8d611e0826a99ff96e396b148e6cdf33b47c47c57ff6"

mkdir -p "$WORK" "$OUT"

fetch() {
    local path="$1" sha="$2" file
    file="$WORK/$(basename "$path")"
    if [ ! -f "$file" ] || ! echo "$sha  $file" | sha256sum -c --status; then
        curl -fsSL --retry 3 -o "$file.part" "$BASE/$path"
        echo "$sha  $file.part" | sha256sum -c - >&2
        mv "$file.part" "$file"
    fi
    echo "$file"
}

extract_deb() {
    local deb="$1" dir="$2"
    rm -rf "$dir"
    mkdir -p "$dir"
    if command -v dpkg-deb >/dev/null 2>&1; then
        dpkg-deb -x "$deb" "$dir"
    else
        (cd "$dir" && ar x "$deb" && tar -xf data.tar.*)
    fi
}

PROOT_FILE="$(fetch "$PROOT_DEB" "$PROOT_SHA")"
TALLOC_FILE="$(fetch "$TALLOC_DEB" "$TALLOC_SHA")"
SHMEM_FILE="$(fetch "$SHMEM_DEB" "$SHMEM_SHA")"

extract_deb "$PROOT_FILE" "$WORK/proot"
extract_deb "$TALLOC_FILE" "$WORK/talloc"
extract_deb "$SHMEM_FILE" "$WORK/shmem"

TERMUX_USR="data/data/com.termux/files/usr"

install -m 755 "$WORK/proot/$TERMUX_USR/bin/proot" "$OUT/libproot.so"
install -m 755 "$WORK/proot/$TERMUX_USR/libexec/proot/loader" "$OUT/libprootloader.so"
install -m 755 "$WORK/talloc/$TERMUX_USR/lib/libtalloc.so.2.6.0" "$OUT/libtalloc.so"
install -m 755 "$WORK/shmem/$TERMUX_USR/lib/libandroid-shmem.so" "$OUT/libandroid-shmem.so"

# Rewrite DT_NEEDED "libtalloc.so.2" -> "libtalloc.so" (same length, in place).
python3 - "$OUT/libproot.so" <<'PY'
import sys

path = sys.argv[1]
data = open(path, "rb").read()
old = b"libtalloc.so.2\x00"
new = b"libtalloc.so\x00\x00\x00"  # same length as old (15 bytes)
count = data.count(old)
if count == 0 and data.count(new) == 1:
    print("libproot.so already patched")
elif count == 1:
    open(path, "wb").write(data.replace(old, new))
    print("patched libtalloc.so.2 -> libtalloc.so in libproot.so")
else:
    sys.exit(f"unexpected libtalloc reference count: {count}")
PY

echo
echo "PRoot files are ready in $OUT:"
ls -l "$OUT"
echo
echo "Checksums:"
(cd "$OUT" && sha256sum libproot.so libprootloader.so libtalloc.so libandroid-shmem.so)
