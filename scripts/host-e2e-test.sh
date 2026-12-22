#!/usr/bin/env bash
# End-to-end test of the runtime on an x86_64 Linux host.
#
# Uses a static upstream PRoot build (proot-me) and the Ubuntu 24.04 amd64 base
# rootfs. The catalog itself is ARM64, so this test imports a local x86_64
# archive instead of using `install`.
#
# Checked: verified import, PRoot command execution with a clean guest
# environment, bind-mounted resolv.conf, interactive PTY shell, backup,
# restore, execution from the restored instance, removal.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/material-linux-e2e"
mkdir -p "$WORK"

PROOT_URL="https://github.com/proot-me/proot/releases/download/v5.5.0/proot"
PROOT_SHA="db185300a9daabbce86aca7632d8c7fdc4249f6f153171954013b70c5f491ec0"
UBUNTU_URL="https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/ubuntu-base-24.04.5-base-amd64.tar.gz"
UBUNTU_SHA="e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86"

fetch() {
    local url="$1" sha="$2" file="$3"
    if [ ! -f "$file" ] || ! echo "$sha  $file" | sha256sum -c --status; then
        curl -fsSL --retry 3 -o "$file.part" "$url"
        echo "$sha  $file.part" | sha256sum -c -
        mv "$file.part" "$file"
    fi
}

fetch "$PROOT_URL" "$PROOT_SHA" "$WORK/proot"
chmod +x "$WORK/proot"
fetch "$UBUNTU_URL" "$UBUNTU_SHA" "$WORK/ubuntu-amd64.tar.gz"

cd "$ROOT"
cargo build -p rt-cli
CLI="$ROOT/target/debug/material-linux-rt"
DATA="$WORK/data"
rm -rf "$DATA"
ARGS=(--data-root "$DATA" --proot "$WORK/proot")

fail() { echo "FAIL: $*" >&2; exit 1; }

echo "1/7 import"
"$CLI" "${ARGS[@]}" import "$WORK/ubuntu-amd64.tar.gz" ubuntu-test 2>/dev/null | grep -q '"distro_id": "ubuntu"' || fail "import"

echo "2/7 run a command in the guest"
OUT=$("$CLI" "${ARGS[@]}" run ubuntu-test --capture -- /bin/sh -c 'head -1 /etc/os-release; uname -m; echo "home=$HOME user=$USER"; tail -1 /etc/resolv.conf; echo data > /root/f && cat /root/f' 2>/dev/null)
echo "$OUT" | grep -q 'PRETTY_NAME' || fail "os-release key: $OUT"
echo "$OUT" | grep -q 'Ubuntu 24.04.5 LTS' || fail "os-release value: $OUT"
echo "$OUT" | grep -q 'x86_64' || fail "uname: $OUT"
echo "$OUT" | grep -q 'home=/root user=root' || fail "guest environment: $OUT"
echo "$OUT" | grep -q 'nameserver 8.8.8.8' || fail "resolv.conf bind: $OUT"
echo "$OUT" | grep -q 'data' || fail "write in rootfs: $OUT"

echo "3/7 interactive stdio and exit code"
set +e
"$CLI" "${ARGS[@]}" run ubuntu-test -- /bin/sh -c 'echo stdio-ok; exit 7' > "$WORK/stdio.out" 2>&1
CODE=$?
set -e
[ "$CODE" -eq 7 ] || fail "exit code was $CODE, expected 7"
grep -q 'stdio-ok' "$WORK/stdio.out" || fail "interactive output"

echo "4/7 interactive PTY shell"
set +e
printf 'test -t 1 && echo pty-ok-$((40+2))\nexit 5\n' | "$CLI" "${ARGS[@]}" shell ubuntu-test > "$WORK/pty.out" 2>&1
CODE=$?
set -e
[ "$CODE" -eq 5 ] || fail "pty shell exit code was $CODE, expected 5"
grep -q 'pty-ok-42' "$WORK/pty.out" || fail "pty shell output: $(cat "$WORK/pty.out")"

echo "5/7 timeout kills the guest process"
OUT=$("$CLI" "${ARGS[@]}" run ubuntu-test --capture --timeout-ms 800 -- /bin/sh -c 'sleep 10; echo never' 2>/dev/null || true)
echo "$OUT" | grep -q '"timed_out": true' || fail "timeout: $OUT"

echo "6/7 backup and restore"
BACKUP="$WORK/backup.tar.gz"
"$CLI" "${ARGS[@]}" backup ubuntu-test --out "$BACKUP" 2>/dev/null | grep -q '"sha256"' || fail "backup"
"$CLI" "${ARGS[@]}" verify ubuntu-test | grep -q '"rootfs_present": true' || fail "verify"
"$CLI" "${ARGS[@]}" restore "$BACKUP" ubuntu-copy 2>/dev/null | grep -q '"name": "ubuntu-copy"' || fail "restore"
OUT=$("$CLI" "${ARGS[@]}" run ubuntu-copy --capture -- /bin/sh -c 'echo restored-$((40+2))' 2>/dev/null)
echo "$OUT" | grep -q 'restored-42' || fail "run restored: $OUT"

echo "7/7 readiness report never claims a desktop can start"
"$CLI" "${ARGS[@]}" readiness ubuntu-copy | grep -q '"can_start_desktop": false' || fail "readiness"

"$CLI" "${ARGS[@]}" remove ubuntu-copy >/dev/null 2>&1
[ "$("$CLI" "${ARGS[@]}" list | grep -c '"name"')" -eq 1 ] || fail "remove"

echo "OK: host end-to-end test passed (data in $DATA)"
