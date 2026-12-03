#!/usr/bin/env bash
# Fast local mirror of .github/workflows/build.yml.
#
# Default: source gates, fmt, release-artifact shape and the menu-hook probe.
# --full adds clippy and the workspace tests. The Windows toolchain is used
# through cargo.exe, so this must run inside WSL on /mnt/<drive>/....
#
# Usage:
#   ./scripts/ci-local-wsl.sh
#   ./scripts/ci-local-wsl.sh --full
#   ./scripts/ci-local-wsl.sh --channel beta
#   ./scripts/ci-local-wsl.sh --no-artifact

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MODE=quick
CHANNEL=auto
CHECK_ARTIFACT=1
while [ $# -gt 0 ]; do
    case "$1" in
        --full) MODE=full; shift ;;
        --quick) MODE=quick; shift ;;
        --channel)
            CHANNEL="${2:-}"
            shift 2 || shift
            ;;
        release | beta) CHANNEL="$1"; shift ;;
        --no-artifact) CHECK_ARTIFACT=0; shift ;;
        *) echo "usage: $0 [--full] [--channel release|beta] [--no-artifact]" >&2; exit 2 ;;
    esac
done

if ! grep -qi microsoft /proc/version 2>/dev/null; then
    echo "warning: not running under WSL; Windows exe probe may fail" >&2
fi

PYTHON=python3
command -v "$PYTHON" >/dev/null 2>&1 || PYTHON=python
CARGO_BIN=cargo.exe
if ! command -v "$CARGO_BIN" >/dev/null 2>&1; then
    CARGO_BIN=cargo
fi
TARGET=x86_64-pc-windows-msvc

status=0
echo "== 1/5 source gates =="
./scripts/check-comments.sh --self-test && ./scripts/check-comments.sh || status=1
./scripts/check-size.sh --self-test && ./scripts/check-size.sh || status=1
./scripts/check-commit-msg.sh --self-test || status=1

echo "== 2/5 fmt =="
"$CARGO_BIN" fmt --all -- --check || status=1

echo "== 3/5 workflow asset rules =="
"$PYTHON" - <<'PY' || status=1
from pathlib import Path

text = Path(".github/workflows/build.yml").read_text(encoding="utf-8")
checks = {
    "portable verifier": "verify-portable-zip.py",
    "zip sidecar": "dist/*.zip.sha256",
    "probe step": "--run-probe",
    "setup asset": "dist/setup/*.exe",
}
for label, needle in checks.items():
    if needle not in text:
        raise SystemExit(f"missing {label}: {needle}")
if "dist/*.exe" in text:
    raise SystemExit("bare exe is still uploaded as a release asset")
print("workflow ok")
PY

if [ "$MODE" = full ]; then
    echo "== 4/5 clippy =="
    "$CARGO_BIN" clippy --target "$TARGET" --workspace --all-targets -- -D warnings || status=1
    echo "== 5/5 tests =="
    "$CARGO_BIN" test --target "$TARGET" --workspace --lib --tests || status=1
else
    echo "== 4/5 clippy =="
    echo "skipped (--full enables clippy)"
    echo "== 5/5 tests =="
    echo "skipped (--full enables tests)"
fi

if [ "$CHECK_ARTIFACT" = 1 ]; then
    echo "== portable artifact =="
    case "$CHANNEL" in
        release) pattern='dist/NookSill-*-win64.zip' ;;
        beta) pattern='dist/NookSill-*-win64-debug.zip' ;;
        auto) pattern='dist/NookSill-*-win64*.zip' ;;
    esac
    zip="$(ls -t $pattern 2>/dev/null | head -1 || true)"
    if [ -z "$zip" ]; then
        echo "missing $pattern; run ./scripts/package.sh --release on Windows first" >&2
        status=1
    else
        echo "artifact: $zip"
        "$PYTHON" ./scripts/verify-portable-zip.py "$zip" --run-probe || status=1
        if find src crates scripts .github -type f -newer "$zip" -print -quit 2>/dev/null | grep -q .; then
            echo "warning: source is newer than the zip; rebuild before publishing" >&2
        fi
        setup="$(ls -t dist/setup/*.exe 2>/dev/null | head -1 || true)"
        if [ -n "$setup" ]; then
            echo "installer: $setup"
            if [ -n "${FSETUP:-}" ] && [ -f "$FSETUP" ]; then
                "$FSETUP" inspect "$setup" | grep -q "OK" || status=1
            fi
        elif [ "$CHANNEL" = release ]; then
            echo "missing dist/setup/*.exe; build the installer before publishing" >&2
            status=1
        fi
    fi
fi

echo
if [ "$status" -eq 0 ]; then
    echo "local workflow passed."
else
    echo "local workflow failed." >&2
fi
exit "$status"
