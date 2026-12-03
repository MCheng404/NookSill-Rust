#!/usr/bin/env bash
# 打包：构建一次，把 exe 与校验和按版本号命名后放进 dist/。
#
#   ./scripts/package.sh              # debug（版本形如 1.0.0-dev.60）
#   ./scripts/package.sh --release    # release（稳定版 1.0.0）
#   ./scripts/package.sh --pdb        # 附带调试符号（只有 debug 有）
#
# 产物是**裸文件**，不压包：
#   dist/NookSill-<ver>-win64[-debug].exe
#   dist/NookSill-<ver>-win64[-debug].exe.sha256
#   dist/NookSill-<ver>-win64[-debug].pdb          （--pdb 时）
#
# 版本号来自构建脚本写出的 `target/<triple>/<profile>/NOOKSILL_VERSION`，
# 不在这里重新推导 —— 产物名必须等于 exe 资源里那个版本号。

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MODE=debug
WANT_PDB=0
for arg in "$@"; do
    case "$arg" in
        --release) MODE=release ;;
        --pdb) WANT_PDB=1 ;;
        *) echo "用法: $0 [--release] [--pdb]" >&2; exit 2 ;;
    esac
done

FLAGS=()
[ "$MODE" = release ] && FLAGS=(--release)

# shellcheck source=env.sh
source "$ROOT/scripts/env.sh"

# A restored CI cache can contain the build-script fingerprint but not the
# side-effect file the script writes. Touching its source forces one rerun so
# NOOKSILL_VERSION always exists before it is read below.
touch "$ROOT/crates/nooksill-core/build.rs"
"$ROOT/scripts/build.sh" ${FLAGS[@]+"${FLAGS[@]}"} -p nooksill-gpu --bin nooksill-dock
"$ROOT/scripts/build.sh" ${FLAGS[@]+"${FLAGS[@]}"} -p nooksill-menu-hook

VERSION_FILE="target/$TARGET/$MODE/NOOKSILL_VERSION"
if [ ! -f "$VERSION_FILE" ]; then
    echo "缺少 $VERSION_FILE —— 构建脚本没有写出（先跑一次 ./scripts/build.sh）" >&2
    exit 1
fi
VERSION="$(tr -d '[:space:]' < "$VERSION_FILE")"

SUFFIX=""
[ "$MODE" = release ] || SUFFIX="-debug"
NAME="NookSill-$VERSION-win64$SUFFIX"

mkdir -p dist
EXE="dist/$NAME.exe"
rm -f "$EXE" "$EXE.sha256" "dist/$NAME.pdb"
cp "target/$TARGET/$MODE/nooksill-dock.exe" "$EXE"
# The global hook DLL stays mapped in other GUI processes. Keep at most two
# fixed slots: the versioned DLL and one `.next` copy for a locked file. The
# loader picks the newest `nooksill-menu-hook*.dll` beside the exe.
DLL="dist/nooksill-menu-hook-$VERSION.dll"
NEXT="dist/nooksill-menu-hook-$VERSION.next.dll"
for old in dist/nooksill-menu-hook*.dll; do
    [ -e "$old" ] || continue
    case "$old" in
        "$DLL" | "$NEXT") ;;
        *) rm -f "$old" || true ;;
    esac
done
rm -f "$NEXT" || true
if ! cp "target/$TARGET/$MODE/nooksill_menu_hook.dll" "$DLL" 2>/dev/null; then
    cp "target/$TARGET/$MODE/nooksill_menu_hook.dll" "$NEXT"
    DLL="$NEXT"
fi
echo "hook: $DLL"

if [ "$WANT_PDB" = 1 ] && [ -f "target/$TARGET/$MODE/nooksill_dock.pdb" ]; then
    # 调试器按 exe 里记的路径找 pdb，改名只影响"自动发现"；
    # 需要符号时手动加载同名 pdb 即可。
    cp "target/$TARGET/$MODE/nooksill_dock.pdb" "dist/$NAME.pdb"
fi

# `sha256sum` 的格式是「哈希 + 两个空格 + 文件名」，与 GitHub Release 上
# 其它项目一致：`sha256sum -c NookSill-....exe.sha256` 直接能验。
# `--text` 不能省：MSYS 默认按二进制模式写 `*文件名`，不少校验工具不认。
(cd dist && { sha256sum --text "$NAME.exe" 2>/dev/null || sha256sum "$NAME.exe"; } > "$NAME.exe.sha256")

# Portable zip: extract and run, no installer. Mirrors FluentSetup's win-x64
# archive: the executable and its runtime files sit at the archive root.
ZIP="dist/$NAME.zip"
rm -f "$ZIP" "$ZIP.sha256"
python - "$EXE" "$DLL" "$ZIP" <<'PY'
import pathlib, sys, zipfile

exe, dll, out = map(pathlib.Path, sys.argv[1:])
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    z.write(exe, "NookSill.exe")
    z.write(dll, dll.name)
    for extra in ("LICENSE", "README.md"):
        path = pathlib.Path(extra)
        if path.is_file():
            z.write(path, extra)
PY
(cd dist && { sha256sum --text "$NAME.zip" 2>/dev/null || sha256sum "$NAME.zip"; } > "$NAME.zip.sha256")

cat "$EXE.sha256"
cat "$ZIP.sha256"
