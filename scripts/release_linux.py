#!/usr/bin/env python3
"""Build a native Linux executable with an embedded, relocatable desktop runtime."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from linux_runtime import check_glibc, collect, LIBDIR, WEBKIT_PATH
from release_desktop import EXE, NAME, OUT, ROOT, check_arch, sample, stage, upload
from setup import ASR_SHA, DIAR_SHA, sha256

PACKAGE = OUT / (NAME + "-glibc2.35.run")


def relocate(root):
    # Production WebKit ignores WEBKIT_EXEC_PATH. Replace just its compiled
    # libexec path, preserving ELF offsets and any trailing path components.
    old = os.fsencode(WEBKIT_PATH)
    new = b"/proc/self/cwd/lib/webkit2gtk-4.1".ljust(len(old), b"/")
    if len(new) != len(old):
        raise ValueError(f"WebKit helper path too short: {old}")
    webkit, = (root / "lib").glob("libwebkit2gtk-4.1.so.*")
    data = webkit.read_bytes()
    if old not in data:
        raise ValueError(f"WebKit helper path missing: {old}")
    webkit.write_bytes(data.replace(old, new))
    for rel in ("gdk-pixbuf-2.0/2.10.0/loaders.cache", "gtk-3.0/3.0.0/immodules.cache"):
        cache = root / "lib" / rel
        text = cache.read_text()
        if str(LIBDIR) not in text:
            raise ValueError(f"Could not relocate {rel}")
        cache.write_text(text.replace(str(LIBDIR), "@SCRIBE_LIB@"))
    (root / "licenses/WebKit-path.txt").write_text(
        f"The packaged WebKitGTK library replaces {old.decode()} with {new.decode()} "
        "for its helper processes. See scripts/release_linux.py and scripts/portable.\n"
    )


def build(temp):
    root = temp / "bundle"
    stage(root)
    collect(root, root / EXE)
    relocate(root)
    check_glibc(root)
    for name, digest in [("asr.gguf", ASR_SHA), ("diar.gguf", DIAR_SHA)]:
        if sha256(root / "models" / name) != digest:
            raise RuntimeError(f"Unexpected model: {name}")
    payload = temp / "payload.zip"
    with zipfile.ZipFile(payload, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
        for path in sorted(root.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(root))
    print("Unpacked bytes:", sum(p.stat().st_size for p in root.rglob("*") if p.is_file()), flush=True)
    env = dict(os.environ, SAMI_PAYLOAD_SHA256=sha256(payload), SAMI_PAYLOAD_BYTES=str(payload.stat().st_size))
    subprocess.run(["cargo", "build", "--release", "--locked", "--manifest-path",
                    ROOT / "scripts/portable/Cargo.toml", "--target-dir", temp / "launcher"], check=True, env=env)
    shutil.copy(temp / "launcher/release/scribe-launcher", PACKAGE)
    check_glibc(PACKAGE)
    with PACKAGE.open("ab") as dest, payload.open("rb") as src:
        shutil.copyfileobj(src, dest, length=1024 * 1024)
    check_arch(PACKAGE)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--build", action="store_true", help="Package inside the Ubuntu 22.04 builder")
    mode.add_argument("--test", action="store_true", help="Test the packaged binary on the Docker host")
    mode.add_argument("--upload", action="store_true", help="Attach to the matching draft release")
    args = parser.parse_args()
    if args.upload:
        upload(PACKAGE)
    elif args.build:
        OUT.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory() as work:
            build(Path(work))
    else:
        check_arch(PACKAGE)
        with tempfile.TemporaryDirectory() as work:
            subprocess.run([ROOT / "scripts/test_portable_linux.sh", PACKAGE, sample(Path(work))], check=True)
        print(sha256(PACKAGE), PACKAGE.name)
