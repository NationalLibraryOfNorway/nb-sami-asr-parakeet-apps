"""Verify artifacts from a completed portable build before extending an existing release."""
import hashlib
import os
from pathlib import Path
import shutil
import zipfile

from release_desktop import ROOT, VERSION
from setup import ASR_SHA, DIAR_SHA, sha256


def verify(arch, machine):
    name = f"SamiScribe-{VERSION}-Linux-{arch.lower()}-glibc2.35.run"
    package = ROOT / "dist/incoming" / f"portable-{arch}" / name
    digest = sha256(package)
    if digest != os.environ[arch]:
        raise ValueError(f"{name} does not match the test log")
    with package.open("rb") as stream:
        header = stream.read(20)
        if header[:6] != b"\x7fELF\x02\x01" or int.from_bytes(header[18:20], "little") != machine:
            raise ValueError(f"Incorrect ELF architecture for {name}")
    with zipfile.ZipFile(package) as archive:
        if archive.read("NOTICE.txt") != (ROOT / "assets/NOTICE.txt").read_bytes():
            raise ValueError("Unexpected notices")
        for model, expected in [("asr.gguf", ASR_SHA), ("diar.gguf", DIAR_SHA)]:
            with archive.open("models/" + model) as file:
                if hashlib.file_digest(file, "sha256").hexdigest() != expected:
                    raise ValueError(f"Unexpected {model} in {name}")
    shutil.move(package, ROOT / "dist/verified" / name)
    print(f"Verified architecture, models and notices for {name}: {digest}")
    return f"{digest}  {name}\n"


if __name__ == "__main__":
    checksums = verify("ARM64", 183) + verify("X64", 62)
    (ROOT / "dist/verified/SHA256SUMS-glibc2.35.txt").write_text(checksums)
