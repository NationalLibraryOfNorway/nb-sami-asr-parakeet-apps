"""Repackage NVIDIA's official Nemotron-3-Diarization Q8_0 for parakeet.cpp.

This is a layout adapter for the pinned GGUF only. It copies tensor bytes
verbatim, translates the metadata and tensor names, and supplies the implicit
non-periodic Hann analysis window expected by parakeet.cpp. No ML libraries,
checkpoint unpickling, re-quantization, or execution of downloaded code.
"""
import argparse
import hashlib
import math
from pathlib import Path
import shutil
import struct

SHA256 = "08456d9e22cd9a323c0364d98375f3746d6e68507ebb705cd46438c534c7a3a1"
UINT32, FLOAT32, BOOL, STRING = 4, 6, 7, 8
TYPES = {UINT32: "<I", FLOAT32: "<f", BOOL: "<?"}
ALIGNMENT = 32


def read_value(src, fmt):
    return struct.unpack(fmt, src.read(struct.calcsize(fmt)))[0]


def read_string(src):
    return src.read(read_value(src, "<Q")).decode("utf-8")


def pack_string(value):
    data = value.encode("utf-8")
    return struct.pack("<Q", len(data)) + data


def translate_keys(src, count):
    keys = {}
    rename = {
        "encoder.d_ff": "encoder.ff_dim",
        "encoder.conv_kernel_size": "encoder.conv_kernel",
        "transformer.hidden_size": "diar.tf_d_model",
        "preprocessor.features": "preprocessor.n_mels",
        "num_speakers": "diar.n_speakers",
        "upsample_factor": "diar.upsample_factor",
        "learnable_silence": "diar.use_learnable_sil_emb",
    }
    for _ in range(count):
        name = read_string(src)
        kind = read_value(src, "<I")
        value = read_string(src) if kind == STRING else read_value(src, TYPES[kind])
        if name.startswith("sortformer."):
            name = name[len("sortformer."):]
            name = rename.get(name, name)
            if name.startswith(("scoring.", "streaming.")):
                name = "diar." + name.split(".", 1)[1]
            if not name.startswith(("encoder.", "preprocessor.", "diar.")):
                continue
            name = "parakeet." + name
        keys[name] = (kind, value)
    pre = "parakeet.preprocessor."
    sr = keys[pre + "sample_rate"][1]
    length = round(sr * keys.pop(pre + "window_size")[1])
    stride = round(sr * keys.pop(pre + "window_stride")[1])
    keys.update({
        "general.architecture": (STRING, "parakeet"),
        "parakeet.arch": (STRING, "diarization"),
        "parakeet.encoder.self_attention_model": (STRING, "rope"),
        pre + "win_length": (UINT32, length),
        pre + "hop_length": (UINT32, stride),
        pre + "mag_power": (FLOAT32, 2.0),
        "parakeet.diar.frame_resolution_sec": (FLOAT32, stride / sr),
        "parakeet.diar.streaming_mode": (BOOL, True),
    })
    return keys


def tensor_name(name):
    if name == "preprocessor.fb":
        return "preprocessor.featurizer.fb"
    if name.startswith("encoder."):
        return name
    if name.startswith("head."):
        name = name[len("head."):]
    return "sortformer_modules." + name


def convert(source, output):
    if source.resolve() == output.resolve():
        raise ValueError("The source and output must be separate files")
    with source.open("rb") as src:
        digest = hashlib.sha256()
        for block in iter(lambda: src.read(1048576), b""):
            digest.update(block)
        if digest.hexdigest() != SHA256:
            raise ValueError("Expected the pinned NVIDIA Nemotron-3-Diarization.q8_0.gguf")
        length = src.tell()
        src.seek(0)
        magic, version, tensors, count = struct.unpack("<4sIQQ", src.read(24))
        keys = translate_keys(src, count)
        output.parent.mkdir(exist_ok=True, parents=True)
        with output.open("wb") as dst:
            dst.write(struct.pack("<4sIQQ", magic, version, tensors + 1, len(keys)))
            for key, (kind, value) in keys.items():
                dst.write(pack_string(key) + struct.pack("<I", kind))
                dst.write(pack_string(value) if kind == STRING else struct.pack(TYPES[kind], value))
            for _ in range(tensors):
                name = tensor_name(read_string(src))
                dims = read_value(src, "<I")
                dst.write(pack_string(name) + struct.pack("<I", dims))
                dst.write(src.read(8 * dims + 12))  # shape, type, relative offset

            src.seek(-src.tell() % ALIGNMENT, 1)
            offset = length - src.tell()
            window = keys["parakeet.preprocessor.win_length"][1]
            dst.write(pack_string("preprocessor.featurizer.window"))
            dst.write(struct.pack("<IQIQ", 1, window, 0, offset))
            dst.write(bytes(-dst.tell() % ALIGNMENT))
            shutil.copyfileobj(src, dst)
            for i in range(window):
                w = 0.5 - 0.5 * math.cos(2 * math.pi * i / (window - 1))
                dst.write(struct.pack("<f", w))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    convert(args.source, args.output)
