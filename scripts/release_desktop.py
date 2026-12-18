#!/usr/bin/env python3
"""Bundle a native Windows or Ubuntu build and test both models after extraction."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import tempfile
import wave
import zipfile

from setup import ASR_SHA, DIAR_SHA, download, sha256

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "dist" / "releases"
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "desktop/Cargo.toml").read_text(), re.M)[1]
WINDOWS = platform.system() == "Windows"
ARCH = {"x64": "x64", "amd64": "x64", "x86_64": "x64", "arm64": "arm64", "aarch64": "arm64"}[
    os.getenv("RUNNER_ARCH", platform.machine()).lower()
]
DEB_ARCH = "amd64" if ARCH == "x64" else "arm64"
NAME = f"SamiScribe-{VERSION}-" + ("Windows-" if WINDOWS else "Linux-") + ARCH
PACKAGE = OUT / (NAME + (".zip" if WINDOWS else ".deb"))
EXE = "sami-scribe.exe" if WINDOWS else "sami-scribe"


def check_arch(binary):
    with binary.open("rb") as stream:
        if WINDOWS:
            stream.seek(60)
            stream.seek(struct.unpack("<I", stream.read(4))[0])
            assert stream.read(4) == b"PE\0\0"
            expected = 0x8664 if ARCH == "x64" else 0xAA64
        else:
            assert stream.read(5) == b"\x7fELF\x02"
            stream.seek(18)
            expected = 62 if ARCH == "x64" else 183
        if struct.unpack("<H", stream.read(2))[0] != expected:
            raise RuntimeError(f"Incorrect native architecture for {ARCH}")


def check_branding(executable):
    """Reject stale builds or missing native icon resources before upload."""
    assets = ROOT / "assets"
    binary = executable.read_bytes()
    if (assets / "icon.svg").read_bytes() not in binary:
        raise RuntimeError("The packaged interface does not contain the current logo")
    if WINDOWS:
        # The resource compiler stores each ICO frame separately in the PE.
        ico = (assets / "icon.ico").read_bytes()
        count = struct.unpack_from("<H", ico, 4)[0]
        for index in range(count):
            size, offset = struct.unpack_from("<II", ico, 6 + index * 16 + 8)
            frame = ico[offset:offset + size]
            if not size or len(frame) != size or frame not in binary:
                raise RuntimeError(f"Missing Windows icon frame {index}")
    elif (assets / "icon.png").read_bytes() not in binary:
        raise RuntimeError("Missing Linux window icon")
    print("Verified embedded logo and native icon", flush=True)


def stage(dest):
    models = Path(os.getenv("SAMI_MODELS", ROOT / "models"))
    (dest / "models").mkdir(parents=True)
    for name in ("asr.gguf", "diar.gguf"):
        shutil.copyfile(models / name, dest / "models" / name)
    shutil.copyfile(ROOT / "assets/NOTICE.txt", dest / "NOTICE.txt")
    target = Path(os.getenv("CARGO_TARGET_DIR", ROOT / "target"))
    shutil.copy(target / "release" / EXE, dest / EXE)
    check_arch(dest / EXE)
    check_branding(dest / EXE)


def windows_bundle(temp):
    dest = temp / NAME
    stage(dest)
    (dest / "Start here.txt").write_text(
        "Extract the whole ZIP and open sami-scribe.exe. Keep the models folder next to it.\n"
        "The desktop interface uses Microsoft Edge WebView2. Both models run offline.\n"
        "Choose Audio files to preview and arrange recordings, or Live mic to record.\n"
        "For several files, turn on Continuous timestamps to export one combined transcript.\n"
        "Select a timestamped segment to play from it. Export as TXT, JSON, SRT or VTT.\n"
        "Turn on Speaker labels before you start. See NOTICE.txt for credits.\n",
        encoding="utf-8",
    )
    with zipfile.ZipFile(PACKAGE, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
        for path in sorted(dest.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(temp))
    with zipfile.ZipFile(PACKAGE) as archive:
        archive.extractall(temp / "extracted")
    return temp / "extracted" / NAME


def debian_bundle(temp):
    package = temp / "pkg"
    dest = package / "usr/lib/sami-scribe"
    stage(dest)
    (package / "usr/bin").mkdir()
    (package / "usr/bin/sami-scribe").symlink_to("../lib/sami-scribe/sami-scribe")
    icon = package / "usr/share/icons/hicolor/1024x1024/apps/sami-scribe.png"
    icon.parent.mkdir(parents=True)
    shutil.copyfile(ROOT / "assets/icon.png", icon)
    entry = package / "usr/share/applications/sami-scribe.desktop"
    entry.parent.mkdir(parents=True)
    entry.write_text("""[Desktop Entry]
Type=Application
Name=Sámi Scribe
Comment=Transcribe Northern Sámi audio offline
Exec=sami-scribe
Icon=sami-scribe
Terminal=false
Categories=AudioVideo;Audio;
""", encoding="utf-8")
    (temp / "debian").mkdir()
    (temp / "debian/control").write_text("Source: sami-scribe\n")
    deps = subprocess.check_output(["dpkg-shlibdeps", "-O", dest / EXE], cwd=temp, text=True)
    deps = next(line.split("=", 1)[1] for line in deps.splitlines() if line.startswith("shlibs:Depends="))
    size = sum(f.stat().st_size for f in package.rglob("*") if f.is_file()) // 1024
    (package / "DEBIAN").mkdir()
    (package / "DEBIAN/control").write_text(f"""Package: sami-scribe
Version: {VERSION}
Architecture: {DEB_ARCH}
Section: sound
Priority: optional
Maintainer: Sámi Scribe <NationalLibraryOfNorway@users.noreply.github.com>
Homepage: https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps
Installed-Size: {size}
Depends: {deps}
Description: Offline Northern Sámi transcription
 Includes Parakeet Q5_K and optional Nemotron speaker labels.
""", encoding="utf-8")
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zzstd", "-z3", "--build", package, PACKAGE], check=True)
    subprocess.run(["dpkg-deb", "--info", PACKAGE], check=True)
    subprocess.run(["dpkg-deb", "-x", PACKAGE, temp / "extracted"], check=True)
    installed_icon = temp / "extracted" / icon.relative_to(package)
    if installed_icon.read_bytes() != (ROOT / "assets/icon.png").read_bytes():
        raise RuntimeError("Incorrect application menu icon in DEB")
    return temp / "extracted/usr/lib/sami-scribe"


def sample(temp):
    fixture = temp / "sample.wav"
    with wave.open(str(fixture), "wb") as result:
        result.setparams((1, 2, 16000, 0, "NONE", ""))
        for ref, digest in [
            ("female", "bced0bee6c74a3bdbb37307d5e126c5f50e0ffcd2d1d437a489ee6b52a2a8e22"),
            ("male", "4c7a38d29c06eccc481ead49a9d1da551db846f0ed52a2dc19ac9c5e3b91672b"),
        ]:
            wav = temp / (ref + ".wav")
            download(f"https://huggingface.co/spaces/NbAiLab/f5-tts-north-sami/resolve/main/ref_{ref}.wav", wav, digest)
            with wave.open(str(wav)) as source:
                result.writeframes(source.readframes(source.getnframes()))
            if ref == "female":
                result.writeframes(b"\0" * 19200)
    return fixture


def verify(dest, temp):
    for name, digest in [("asr.gguf", ASR_SHA), ("diar.gguf", DIAR_SHA)]:
        if sha256(dest / "models" / name) != digest:
            raise RuntimeError(f"Unexpected model in package: {name}")
    check_arch(dest / EXE)
    fixture = sample(temp)
    env = os.environ.copy()
    env.pop("SAMI_MODELS", None)
    for mode in [[], ["--live"]]:
        proc = subprocess.run([dest / EXE, "--transcribe", fixture, "--speakers", *mode],
                              cwd=temp, env=env, stdout=subprocess.PIPE, check=True, timeout=360)
        segments = json.loads(proc.stdout)["segments"]
        if not segments or len({s["speaker"] for s in segments if s.get("speaker")}) < 2:
            raise RuntimeError("Two speaker test failed")
        if not all(s["text"].strip() and 0 <= s["start"] <= s["end"] for s in segments):
            raise RuntimeError("Transcript validation failed")
        print("Verified", "live replay" if mode else "file", len(segments), "segments", flush=True)


def upload(package=PACKAGE):
    tag = os.environ["RELEASE_TAG"]
    if tag != "v" + VERSION:
        raise ValueError(f"Require draft tag v{VERSION}")
    result = subprocess.check_output(["gh", "release", "view", tag, "--json", "isDraft"], text=True)
    if not json.loads(result)["isDraft"]:
        raise ValueError("Only upload to a draft")
    subprocess.run(["gh", "release", "upload", tag, package], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upload", action="store_true", help="Upload a previously tested package to RELEASE_TAG")
    if parser.parse_args().upload:
        upload()
    else:
        OUT.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory() as work:
            scratch = Path(work)
            installed = windows_bundle(scratch) if WINDOWS else debian_bundle(scratch)
            verify(installed, scratch)
        print(sha256(PACKAGE), PACKAGE.name)
