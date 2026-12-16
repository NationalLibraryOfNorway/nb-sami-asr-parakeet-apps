#!/usr/bin/env python3
"""Measure per-clip word error rate on an existing local WebDataset tar shard.

Only aggregate counts are printed. No Hugging Face login or network required.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import time


def words(text):
    return re.findall(r"\w+", text.casefold())


def edits(reference, hypothesis):
    row = list(range(len(hypothesis) + 1))
    for i, expected in enumerate(reference):
        previous, row = row, [i + 1]
        for j, observed in enumerate(hypothesis):
            row.append(min(row[-1] + 1, previous[j + 1] + 1, previous[j] + (observed != expected)))
    return row[-1]


def evaluate(args):
    started = time.monotonic()
    reference_words = errors = clips = 0
    with tarfile.open(args.shard) as archive, tempfile.TemporaryDirectory() as work:
        clip = Path(work)/"sample.wav"
        for item in archive.getmembers():
            if not (item.isfile() and item.name.endswith(".wav")):
                continue
            metadata = archive.getmember(item.name[:-4] + ".json")
            if not metadata.isfile() or metadata.size > 1048576 or item.size > 100 * 1048576:
                raise ValueError("Expected short WAV files and JSON metadata")
            with archive.extractfile(metadata) as file:
                reference = words(json.load(file)["text"])
            with archive.extractfile(item) as file:
                clip.write_bytes(file.read())
            # Every process starts with a fresh speaker cache and ASR window.
            cmd = [args.binary.resolve(), "--transcribe", clip]
            if args.live:
                cmd.append("--live")
            output = subprocess.run(cmd, check=True, capture_output=True)
            segments = json.loads(output.stdout)["segments"]
            hypothesis = words(" ".join(s["text"] for s in segments))
            errors += edits(reference, hypothesis)
            reference_words += len(reference)
            clips += 1
            if args.limit and clips >= args.limit:
                break
    if not reference_words:
        raise ValueError("No reference words found in paired WAV and JSON files")
    print(json.dumps(dict(clips=clips, reference_words=reference_words, word_edits=errors,
                          wer=errors/reference_words, elapsed_seconds=round(time.monotonic()-started, 2))))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to the Mac or Linux sami-scribe executable")
    parser.add_argument("shard", type=Path, help="Local tar or tar.gz with matching .wav and .json members")
    parser.add_argument("--limit", type=int, help="Stop after this many clips")
    parser.add_argument("--live", action="store_true", help="Unpaced microphone-mode replay")
    evaluate(parser.parse_args())
