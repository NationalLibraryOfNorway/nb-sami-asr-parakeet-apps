#!/usr/bin/env python3
"""Check all interface catalogs with the Python standard library, without the models."""
from collections import Counter
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
LANGUAGES = ("en", "se", "nb", "nn")
PLACEHOLDER = re.compile(r"\{\w+\}|%(?:\d+\$)?(?:@|[ds])")


def unique(entries):
    mapping = {}
    for key, value in entries:
        if key in mapping:
            raise ValueError(f"Duplicate key {key}")
        mapping[key] = value
    return mapping


def android(lang):
    directory = "values" if lang == "en" else f"values-{lang}"
    xml = ET.parse(ROOT / "android/app/src/main/res" / directory / "strings.xml")
    return unique((item.attrib["name"], "".join(item.itertext()))
                  for item in xml.findall("string") if item.get("translatable") != "false")


def iphone(lang, name):
    path = ROOT / "ios/SamiScribe" / f"{lang}.lproj" / f"{name}.strings"
    strings = re.sub(r"/\*.*?\*/", "", path.read_text(encoding="utf-8"), flags=re.S)
    entries = []
    for line in strings.splitlines():
        if line.strip():
            match = re.fullmatch(r'\s*"([^"]+)"\s*=\s*"(.+)"\s*;\s*', line)
            if not match:
                raise ValueError(f"{path}: invalid entry {line}")
            entries.append(match.groups())
    return unique(entries)


def check(name, catalogs):
    if set(catalogs) != set(LANGUAGES) or not catalogs["en"]:
        raise ValueError(f"Missing language in {name}")
    english = catalogs["en"]
    for lang, strings in catalogs.items():
        diff = strings.keys() ^ english.keys()
        if diff:
            raise ValueError(f"{name}/{lang}: unexpected or missing keys {sorted(diff)}")
        for key, text in strings.items():
            tokens = Counter(PLACEHOLDER.findall(text))
            if not text.strip() or tokens != Counter(PLACEHOLDER.findall(english[key])):
                raise ValueError(f"{name}/{lang}/{key}: empty translation or incorrect parameters")
    print(f"{name}: {len(english)} keys × {len(catalogs)} languages")


def main():
    ui = ROOT / "desktop/ui"
    desktop = json.loads((ui / "locales.json").read_text(encoding="utf-8"), object_pairs_hook=unique)
    check("Desktop", desktop)
    page = (ui / "index.html").read_text(encoding="utf-8")
    keys = set(re.findall(r'data-(?:i18n|title|aria)="(\w+)"', page))
    if keys - desktop["en"].keys():
        raise ValueError(f"Missing HTML labels: {keys - desktop['en'].keys()}")
    if re.findall(r'<option value="(\w+)" lang=', page) != list(LANGUAGES):
        raise ValueError("Check desktop language menu")
    phone = {lang: android(lang) for lang in LANGUAGES}
    ios = {lang: iphone(lang, "Localizable") for lang in LANGUAGES}
    check("Android", phone)
    check("iPhone", ios)
    check("iPhone permissions", {lang: iphone(lang, "InfoPlist") for lang in LANGUAGES})
    for lang in LANGUAGES:
        notice = desktop[lang]["experimentalNotice"]
        if not (notice == phone[lang]["disclaimer"] == ios[lang]["experimental"]):
            raise ValueError(f"Experimental notice differs across platforms for {lang}")
        labels = (desktop[lang]["speaker"].replace("{n}", "1"),
                  phone[lang]["speaker"].replace("%1$d", "1"), ios[lang]["speaker"] + " 1")
        if len(set(labels)) != 1:
            raise ValueError(f"Speaker labels differ across platforms for {lang}: {labels}")


if __name__ == "__main__":
    main()
