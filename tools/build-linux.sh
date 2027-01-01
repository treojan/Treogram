#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

if [[ "$(uname -s)" != Linux || "$(uname -m)" != x86_64 ]]; then
    printf 'Build the Linux archive on x86-64 Linux.\n' >&2
    exit 1
fi

archive=dist/treogram-linux-x86_64.tar.gz
size_limit=20000000
mkdir -p dist target/dist
export BLOOD_CPU=generic
(
    cd blood
    blood build treogram.linux.main --release -o ../target/dist/treogram-core
    ../target/dist/treogram-core --bundle ../target/dist/treogram
)
chmod +x target/dist/treogram
target/dist/treogram --treogram-self-test

temporary_archive=$(mktemp "$archive.XXXXXX")
trap 'rm -f -- "$temporary_archive"' EXIT
tar -czf "$temporary_archive" -C target/dist treogram
size=$(stat -c '%s' "$temporary_archive")
if (( size > size_limit )); then
    printf 'Linux archive is %s bytes, above the %s-byte limit.\n' "$size" "$size_limit" >&2
    exit 1
fi
chmod 644 "$temporary_archive"
mv -f -- "$temporary_archive" "$archive"
printf '%s (%s bytes)\n' "$archive" "$size"
