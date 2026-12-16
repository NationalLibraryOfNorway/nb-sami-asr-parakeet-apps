"""Collect Ubuntu 22.04's GTK3/WebKitGTK runtime and check its host glibc requirements."""
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess


TRIPLET = f"{platform.machine()}-linux-gnu"
LIBDIR = Path("/usr/lib") / TRIPLET
WEBKIT_PATH = LIBDIR / "webkit2gtk-4.1"
PIXBUF = LIBDIR / "gdk-pixbuf-2.0/2.10.0"
GTK = LIBDIR / "gtk-3.0/3.0.0"
SCHEMAS = Path("/usr/share/glib-2.0/schemas")


def check_glibc(path: Path):
    """Audit the launcher or every ELF in a staged package, including dlopen modules."""
    count = 0
    highest = ()
    for binary in path.rglob("*") if path.is_dir() else [path]:
        if not binary.is_file():
            continue
        with binary.open("rb") as stream:
            if stream.read(4) != b"\x7fELF":
                continue
        count += 1
        versions = subprocess.check_output(
            ["readelf", "--wide", "--version-info", binary], env=dict(os.environ, LC_ALL="C"), text=True,
        )
        # Inspect imported versions only. Also reject newer nonnumeric ABI tags
        # such as GLIBC_ABI_DT_RELR and dependencies on glibc's private ABI.
        needs = versions.partition("Version needs section")[2]
        for tag in re.findall(r"Name:\s+GLIBC_(\S+)", needs):
            if not re.fullmatch(r"\d+(?:\.\d+)+", tag) or tuple(map(int, tag.split("."))) > (2, 35):
                raise RuntimeError(f"{binary} requires GLIBC_{tag}, incompatible with glibc 2.35")
            highest = max(highest, tuple(map(int, tag.split("."))))
    if not highest:
        raise RuntimeError(f"Found no glibc version requirements in {path}")
    print(f"Checked {count} ELF files, highest required GLIBC_{'.'.join(map(str, highest))}", flush=True)


def dependencies(binaries):
    """ldd already walks DT_NEEDED transitively. Retain the requested SONAME."""
    libraries = {}
    env = dict(os.environ, LC_ALL="C")
    env.pop("LD_LIBRARY_PATH", None)
    env.pop("LD_PRELOAD", None)
    for binary in binaries:
        for line in subprocess.check_output(["ldd", binary], text=True, env=env).splitlines():
            name, arrow, location = line.strip().partition(" => ")
            if not arrow:  # Linux vDSO and the system ELF interpreter
                continue
            path = Path(location.rsplit(" (", 1)[0])
            if not path.is_absolute() or Path(name).name != name:
                raise RuntimeError(f"Unresolved dependency of {binary}: {line}")
            path = path.resolve(strict=True)
            if libraries.setdefault(name, path) != path:
                raise RuntimeError(f"Conflicting libraries for {name}")
    return libraries


def package_owners(files):
    """Batch the lookup and account for /lib and /usr/lib being merged."""
    owners = {}
    for prefix in ("/usr", ""):
        pending = set(files) - owners.keys()
        if not pending:
            break
        paths = {prefix + str(path).removeprefix("/usr"): path for path in pending}
        result = subprocess.run(["dpkg-query", "-S", *sorted(paths)], capture_output=True, text=True)
        if result.returncode not in (0, 1):
            raise RuntimeError(result.stderr)
        for line in result.stdout.splitlines():
            package, _, name = line.partition(": ")
            if name in paths:
                owners[paths[name]] = package
    missing = set(files) - owners.keys()
    if missing:
        raise RuntimeError(f"Could not identify Ubuntu package for {sorted(missing)}")
    return owners


def write_licenses(directory, packages):
    directory.mkdir(parents=True, exist_ok=True)
    fields = "${binary:Package}\t${Version}\t${source:Package}\t${source:Version}\n"
    records = subprocess.check_output(["dpkg-query", "-W", "-f", fields, *sorted(packages)], text=True)
    (directory / "packages.tsv").write_text(
        "package\tversion\tsource\tsource_version\n" + records, encoding="utf-8"
    )
    sources = {tuple(row.split("\t")[2:]) for row in records.splitlines()}
    (directory / "sources.txt").write_text(
        "Ubuntu source packages for the bundled libraries, including upstream sources and distribution patches.\n"
        + "".join(f"https://launchpad.net/ubuntu/+source/{name}/{version}\n"
                  for name, version in sorted(sources)), encoding="utf-8"
    )
    for package in packages:
        name = package.split(":")[0]
        shutil.copyfile(Path("/usr/share/doc") / name / "copyright", directory / f"{name}.copyright")
    shutil.copytree("/usr/share/common-licenses", directory / "common-licenses")


def collect(root: Path, executable: Path):
    """Stage runtime files, leaving WebKit and the two module caches for the launcher to relocate."""
    helpers = sorted(WEBKIT_PATH.glob("WebKit*Process"))
    for process in ("WebKitNetworkProcess", "WebKitWebProcess"):
        if WEBKIT_PATH / process not in helpers:
            raise RuntimeError(f"Missing WebKit helper {process} in {WEBKIT_PATH}")
    modules = [
        *helpers,
        WEBKIT_PATH / "injected-bundle/libwebkit2gtkinjectedbundle.so",
        LIBDIR / "gio/modules/libdconfsettings.so",
        *sorted((PIXBUF / "loaders").glob("*.so")),
        *sorted((GTK / "immodules").glob("*.so")),
    ]
    sources = {root / "lib" / path.relative_to(LIBDIR): path.resolve(strict=True) for path in modules}
    for name, path in dependencies([executable, *modules]).items():
        sources[root / "lib" / name] = path

    # Even software-rendered WebKit can require a working EGL vendor. Keep all
    # Mesa-only dependencies off LD_LIBRARY_PATH when the host has its own driver.
    mesa = root / "mesa"
    drivers = [LIBDIR / name for name in ("libEGL_mesa.so.0", "libGLESv2.so.2", "dri/swrast_dri.so")]
    for path in drivers:
        sources[mesa / path.relative_to(LIBDIR)] = path.resolve(strict=True)
    for name, path in dependencies(drivers).items():
        if root / "lib" / name not in sources:
            sources[mesa / name] = path
    sources[mesa / "50_mesa.json"] = Path("/usr/share/glvnd/egl_vendor.d/50_mesa.json")

    # Compile only the relevant schemas rather than inheriting the build host's desktop settings.
    data = subprocess.check_output(
        ["dpkg-query", "-L", "libgtk-3-common", "gsettings-desktop-schemas", "libasound2-data"],
        text=True,
    )
    for path in map(Path, data.splitlines()):
        if (path.parent == SCHEMAS or path.is_relative_to("/usr/share/alsa")) and path.is_file():
            sources[root / path.relative_to("/usr")] = path
    for face in ("Sans", "Sans-Bold", "SansMono", "Serif"):
        font = Path(f"/usr/share/fonts/truetype/dejavu/DejaVu{face}.ttf")
        sources[root / "share/fonts" / font.name] = font

    owners = package_owners(sources.values())
    packages = set()
    for dest, path in sources.items():
        package = owners[path]
        if package.split(":")[0] == "libc6":
            continue  # The host provides glibc and its matching dynamic loader.
        packages.add(package)
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(path, dest)
    write_licenses(root / "licenses", packages)

    for cache in (PIXBUF / "loaders.cache", GTK / "immodules.cache"):
        if os.fsencode(LIBDIR) not in cache.read_bytes():
            raise RuntimeError(f"Unexpected module paths in {cache}")
        shutil.copyfile(cache, root / "lib" / cache.relative_to(LIBDIR))
    subprocess.run(["gio-querymodules", root / "lib/gio/modules"], check=True)
    subprocess.run(["glib-compile-schemas", "--strict", root / SCHEMAS.relative_to("/usr")], check=True)
    (root / "fonts.conf").write_text("""<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir prefix="relative">share/fonts</dir>
  <cachedir prefix="xdg">fontconfig</cachedir>
  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>
  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>
  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>
</fontconfig>
""", encoding="utf-8")
