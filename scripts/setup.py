#!/usr/bin/env python3
"""Fetch the pinned CPU engine and prepare Sámi Scribe's two offline models."""

import argparse
import hashlib
from http.client import HTTPException
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "native"))
from prepare_diar import SHA256 as DIAR_DOWNLOAD_SHA, convert

PARAKEET = "01abde80dd018570f7590bf59fcb46a495e8c0c2"
GGML = "e705c5fed490514458bdd2eaddc43bd098fcce9b"
ASR_URL = (
    "https://huggingface.co/NbAiLab/nb-sami-asr-north-parakeet-e20-lr1p25e-3-g4/"
    "resolve/a0719a7512a9b85f1d6ec7e608b1d9a976d9016e/"
    "nb-sami-asr-north-parakeet-e20-lr1p25e-3-g4-q5_k.parakeet"
)
DIAR_URL = (
    "https://huggingface.co/nvidia/Nemotron-3-Diarization/"
    "resolve/52a432672732425e4c19765b9fec9b5810e6f4ba/Nemotron-3-Diarization.q8_0.gguf"
)
ASR_DOWNLOAD_SHA = "dc395d2c07d359c6ebe82fdbfb31407c9f6ba28c0fa465d09024140f346b948c"
ASR_SHA = "1046856044c069cb20781c6d4a9e398eebc68ec64edd85daf43b7190f0184aa0"
DIAR_SHA = "351365ebf8129f4d1a9863082bb61e7cce2488a72d4deda93fce1a3869d2230c"
BLOCK = 1024 * 1024


def git(path, *args):
    return subprocess.check_output(["git", "-C", str(path), *args], text=True).strip()


def check_checkout(path, commit):
    if not (path / ".git").exists() or git(path, "rev-parse", "HEAD") != commit:
        raise RuntimeError(f"Expected commit {commit} at {path}. Choose a fresh PARAKEET_DIR.")
    if git(path, "status", "--porcelain", "--untracked-files=no", "--ignore-submodules=all"):
        raise RuntimeError(f"Local changes found at {path}. Choose a fresh PARAKEET_DIR.")


def prepare_sources(path):
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=path.parent) as temp:
            checkout = Path(temp) / "parakeet.cpp"
            checkout.mkdir()
            git(checkout, "init", "-q")
            git(checkout, "remote", "add", "origin", "https://github.com/mudler/parakeet.cpp.git")
            git(checkout, "fetch", "--depth=1", "--no-tags", "origin", PARAKEET)
            git(checkout, "checkout", "-q", "--detach", PARAKEET)
            checkout.rename(path)
    check_checkout(path, PARAKEET)
    ggml = path / "third_party" / "ggml"
    if not (ggml / ".git").exists():
        git(path, "submodule", "update", "--init", "--depth=1", "--", "third_party/ggml")
    check_checkout(ggml, GGML)
    print(f"Verified parakeet.cpp and ggml in {path}")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(BLOCK), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download(url, output, expected):
    for attempt in range(3):
        try:
            print(f"Downloading {url.rsplit('/', 1)[-1]}", flush=True)
            with urlopen(url, timeout=120) as response, output.open("wb") as file:
                size = 0
                for chunk in iter(lambda: response.read(BLOCK), b""):
                    file.write(chunk)
                    size += len(chunk)
                    if size % (100 * BLOCK) == 0:
                        print(f"  {size // BLOCK} MiB", flush=True)
            if sha256(output) != expected:
                raise OSError("Downloaded model failed SHA-256 verification")
            return
        except (HTTPException, OSError):
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)


def unpack_asr(package, output):
    # The self-extracting archive contains executable code. Read only the
    # specific GGUF member as data, and never run the downloaded program.
    with zipfile.ZipFile(package) as archive:
        with archive.open("model.gguf") as src, output.open("wb") as dst:
            shutil.copyfileobj(src, dst, length=BLOCK)


def prepare_model(path, url, download_sha, model_sha, prepare):
    if path.is_file() and sha256(path) == model_sha:
        print(f"Verified {path}")
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as temp:
        raw = Path(temp) / "download"
        prepared = Path(temp) / path.name
        download(url, raw, download_sha)
        prepare(raw, prepared)
        if sha256(prepared) != model_sha:
            raise RuntimeError(f"Prepared {path.name} failed SHA-256 verification")
        prepared.replace(path)
    print(f"Prepared {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources-only", action="store_true", help="Skip model downloads")
    args = parser.parse_args()
    sources = Path(os.environ.get("PARAKEET_DIR", ROOT / "vendor" / "parakeet.cpp"))
    models = Path(os.environ.get("SAMI_MODELS", ROOT / "models"))
    prepare_sources(sources.expanduser().resolve())
    if not args.sources_only:
        models = models.expanduser().resolve()
        prepare_model(models / "asr.gguf", ASR_URL, ASR_DOWNLOAD_SHA, ASR_SHA, unpack_asr)
        prepare_model(models / "diar.gguf", DIAR_URL, DIAR_DOWNLOAD_SHA, DIAR_SHA, convert)


if __name__ == "__main__":
    try:
        main()
    except (OSError, HTTPException, RuntimeError, subprocess.CalledProcessError,
            ValueError, zipfile.BadZipFile) as error:
        sys.exit(f"Setup failed: {error}")
