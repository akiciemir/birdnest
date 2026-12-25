#!/usr/bin/env bash
# openssl-src runs `make` by name; WinLibs ships only mingw32-make.
set -e
cd "$(dirname "$0")/.."

if ! command -v make >/dev/null; then
    mingw=$(command -v mingw32-make) || { echo "cargo.sh: neither make nor mingw32-make is on PATH" >&2; exit 1; }
    mkdir -p target/tools
    cp "$mingw" target/tools/make.exe
    PATH="$PWD/target/tools:$PATH"
fi

exec cargo "$@"
