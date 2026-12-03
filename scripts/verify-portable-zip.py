#!/usr/bin/env python3
"""Validate a portable NookSill release zip without opening the GUI."""

import argparse
import hashlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

NAME = re.compile(r"NookSill-.+-win64(?:-debug)?\.zip$", re.IGNORECASE)
HOOK = re.compile(r"nooksill-menu-hook.*\.dll$", re.IGNORECASE)
REQUIRED = ("NookSill.exe", "LICENSE", "README.md")


def fail(message):
    print(f"ERROR: {message}", file=sys.stderr)
    return 1


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def check_sidecar(path):
    sidecar = path.with_name(path.name + ".sha256")
    if not sidecar.exists():
        return fail(f"missing checksum file: {sidecar.name}")
    token = sidecar.read_text(encoding="utf-8").split()
    if not token or len(token[0]) != 64:
        return fail(f"invalid checksum file: {sidecar.name}")
    actual = sha256(path)
    if token[0].lower() != actual:
        return fail(f"checksum mismatch: {sidecar.name}")
    print(f"sha256={actual}")
    return 0


def check_entries(path):
    with zipfile.ZipFile(path) as archive:
        entries = archive.infolist()
    names = []
    for info in entries:
        name = info.filename.replace("\\", "/")
        if name.startswith("/") or ".." in name.split("/"):
            return fail(f"unsafe archive entry: {info.filename}")
        if info.is_dir():
            continue
        if info.file_size <= 0:
            return fail(f"empty archive entry: {info.filename}")
        names.append((name, info.file_size))
    lookup = {name: size for name, size in names}
    for required in REQUIRED:
        if required not in lookup:
            return fail(f"missing {required}")
    hooks = [name for name in lookup if HOOK.fullmatch(pathlib.Path(name).name)]
    if len(hooks) != 1:
        return fail(f"expected one hook DLL, found {hooks}")
    print(f"entries={len(names)} exe={lookup['NookSill.exe']} hook={hooks[0]}")
    return 0


def run_probe(path):
    root = path.parent / f".nooksill-probe-{os.getpid()}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir()
    try:
        with zipfile.ZipFile(path) as archive:
            archive.extractall(root)
        exe = root / "NookSill.exe"
        result = subprocess.run(
            [str(exe), "--menu-hook-probe"],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        output = (result.stdout or "") + (result.stderr or "")
        print(output.strip())
        if result.returncode != 0 or "ok=true" not in output:
            return fail("menu-hook probe failed")
        return 0
    finally:
        shutil.rmtree(root, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("zip", type=pathlib.Path)
    parser.add_argument("--run-probe", action="store_true")
    parser.add_argument("--no-checksum", action="store_true")
    args = parser.parse_args()
    path = args.zip.resolve()
    if not path.is_file():
        return fail(f"missing zip: {path}")
    if not NAME.fullmatch(path.name):
        return fail(f"unexpected zip name: {path.name}")
    status = check_entries(path)
    if status:
        return status
    if not args.no_checksum:
        status = check_sidecar(path)
        if status:
            return status
    if args.run_probe:
        status = run_probe(path)
        if status:
            return status
    print(f"portable zip ok: {path.name}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
