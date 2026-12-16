#!/usr/bin/env python3
"""Build a self-contained desktop package with both offline models."""
import argparse
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUT = Path(os.environ.get("CARGO_TARGET_DIR", ROOT/"target")).resolve()
MODELS = Path(os.environ.get("SAMI_MODELS", ROOT/"models")).resolve()
ASSETS = ROOT/"assets"
APP = "Sámi Scribe"


def run(*cmd):
    subprocess.run(list(map(str, cmd)), check=True, cwd=ROOT)


def icon(dest):
    with tempfile.TemporaryDirectory() as work:
        icons = Path(work)/"Scribe.iconset"
        icons.mkdir()
        for width in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                size = width * scale
                suffix = "@2x" if scale == 2 else ""
                run("sips", "-z", size, size, ASSETS/"icon.png", "--out",
                    icons/f"icon_{width}x{width}{suffix}.png")
        run("iconutil", "-c", "icns", icons, "-o", dest)


def build(target=None):
    cmd = ["cargo", "build", "--release", "--locked", "-p", "sami-scribe"]
    if target:
        cmd.extend(["--target", target])
    run(*cmd)
    return OUT/(target or "")/"release"/("sami-scribe.exe" if os.name == "nt" else "sami-scribe")


def resources(dest):
    (dest/"models").mkdir(parents=True, exist_ok=True)
    for name in ("asr.gguf", "diar.gguf"):
        shutil.copyfile(MODELS/name, dest/"models"/name)
    shutil.copyfile(ASSETS/"NOTICE.txt", dest/"NOTICE.txt")


def macos(universal):
    dest = ROOT/"dist"/"macos"/(APP+".app")
    bundle = dest/"Contents"
    binary = bundle/"MacOS"/"sami-scribe"
    binary.parent.mkdir(parents=True, exist_ok=True)
    if universal:
        targets = ["aarch64-apple-darwin", "x86_64-apple-darwin"]
        run("lipo", "-create", *(build(t) for t in targets), "-output", binary)
    else:
        shutil.copy(build(), binary)
    res = bundle/"Resources"
    resources(res)
    icon(res/"Scribe.icns")
    with (bundle/"Info.plist").open("wb") as file:
        plistlib.dump(dict(
            CFBundleName=APP, CFBundleDisplayName=APP, CFBundleExecutable=binary.name,
            CFBundleIdentifier="no.nb.samiscribe.desktop", CFBundlePackageType="APPL",
            CFBundleShortVersionString="0.1.0", CFBundleVersion="1", CFBundleIconFile="Scribe",
            LSMinimumSystemVersion="12.0", NSHighResolutionCapable=True,
            NSMicrophoneUsageDescription="Transcribe Northern Sámi speech on this Mac while recording.",
        ), file)
    run("codesign", "--force", "--sign", "-", dest)
    run("codesign", "--verify", "--strict", dest)
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--universal", action="store_true", help="Build both Mac architectures")
    args = parser.parse_args()
    if not (MODELS/"diar.gguf").exists() or not (MODELS/"asr.gguf").exists():
        parser.error("Run python3 scripts/setup.py before packaging")
    if platform.system() == "Darwin":
        print(macos(args.universal))
    else:
        if args.universal:
            parser.error("--universal applies to macOS only")
        package = ROOT/"dist"/(platform.system().lower()+"-"+platform.machine().lower())
        package.mkdir(parents=True, exist_ok=True)
        shutil.copy(build(), package)
        resources(package)
        shutil.copyfile(ASSETS/"icon.png", package/"icon.png")
        print(package)
