#!/usr/bin/env bash
# Run every quality check of the workspace. Must run on Linux (WSL), never Windows.
# The step `summaries` of check.ps1 is not here: it needs PowerShell.
#
# Usage:
#   scripts/check.sh         copy the repo to ~/.cache/wsl-builds/mygearpanel and run
#                            fmt check, clippy, tests and docs there
#   scripts/check.sh --fix   run `cargo fmt --all` in the real repo (rewrites files)
#
# Why a copy: building from /mnt/c is several times slower than from the Linux
# disk, and it keeps Linux build artifacts out of the Windows checkout.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(dirname "$SCRIPT_DIR")"
BUILD_DIR="${HOME}/.cache/wsl-builds/mygearpanel"

if [[ "${1:-}" == "--fix" ]]; then
    echo "==> cargo fmt --all (in ${REPO_DIR})"
    cd "$REPO_DIR"
    cargo fmt --all
    echo "OK   fmt applied"
    exit 0
elif [[ $# -gt 0 ]]; then
    echo "unknown argument: $1 (only --fix is supported)" >&2
    exit 2
fi

# Fresh copy every run so we never test stale files. `target` is kept in the
# copy (rsync --delete excludes it) so incremental builds stay fast.
mkdir -p "$BUILD_DIR"
if command -v rsync >/dev/null 2>&1; then
    rsync -a --delete --exclude target --exclude .git "$REPO_DIR"/ "$BUILD_DIR"/
else
    find "$BUILD_DIR" -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
    tar -C "$REPO_DIR" --exclude=./target --exclude=./.git -cf - . | tar -C "$BUILD_DIR" -xf -
fi
cd "$BUILD_DIR"

# mygearpanel-win is empty on Linux (all its code is `#[cfg(windows)]`), so
# these checks cover mygearpanel-ui, the app logic and the rest. The Windows
# backend is checked by scripts/check.ps1 and the Windows CI job.
failed=0

# run_step NAME COMMAND...: runs a command and prints OK/FAIL without stopping.
run_step() {
    local name="$1"
    shift
    echo "==> ${name}"
    if "$@"; then
        echo "OK   ${name}"
    else
        echo "FAIL ${name}"
        failed=1
    fi
}

run_step "fmt" cargo fmt --all --check
run_step "clippy" cargo clippy --workspace --all-targets -q -- -D warnings
run_step "test" cargo test --workspace -q
run_step "doc" env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps -q
# Markdown links and docs/DEVICES.md (same as the `docs` step of check.ps1).
run_step "docs" cargo test -q -p mygearpanel-core --test markdown_links -p mygearpanel-logitech --test devices_doc -p mygearpanel-steelseries --test devices_doc -p mygearpanel-turtlebeach --test devices_doc

if [[ $failed -ne 0 ]]; then
    echo "CHECKS FAILED (formatting? run scripts/check.ps1 --fix)"
    exit 1
fi
echo "ALL CHECKS PASSED"
