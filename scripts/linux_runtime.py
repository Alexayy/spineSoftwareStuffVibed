"""Stage the Debian-family GTK runtime, then verify loader paths after relocation."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

LOADER = "/lib64/ld-linux-x86-64.so.2"
SCHEMAS = Path("share/glib-2.0/schemas")
# Keep the loader and libc ABI together with the host and its graphics drivers.
HOST = {
    "libc.so.6", "libm.so.6", "libmvec.so.1", "libdl.so.2", "libpthread.so.0",
    "librt.so.1", "libresolv.so.2", "libutil.so.1", "libanl.so.1",
    "libgcc_s.so.1", "libstdc++.so.6", "ld-linux-x86-64.so.2",
}
LAUNCHER = """#!/bin/sh
set -eu
self=$(readlink -f -- "$0")
here=${self%/*}
case "$here" in
    *:*|*';'*) echo "Move Luma to a folder without colons or semicolons." >&2; exit 1 ;;
esac
export GSETTINGS_SCHEMA_DIR="$here/share/glib-2.0/schemas"
exec /lib64/ld-linux-x86-64.so.2 --library-path "$here/lib" "$here/libexec/luma-studio" "$@"
"""


def ensure(condition, message):
    if not condition:
        raise RuntimeError(message)


def output(*cmd):
    env = {k: v for k, v in os.environ.items() if not k.startswith("LD_")}
    env["LC_ALL"] = "C"
    return subprocess.check_output(cmd, env=env, text=True)


def linked(text):
    result = {}
    for line in text.splitlines():
        line = line.strip()
        if line.startswith(("linux-vdso.so.", LOADER + " ")):
            continue
        match = re.fullmatch(r"([A-Za-z0-9_+.-]+) => (/.*) \(0x[0-9a-fA-F]+\)", line)
        ensure(match, f"Unresolved or unrecognized loader entry: {line}")
        name, path = match.groups()
        ensure(name not in result, f"Duplicate dependency {name}")
        result[name] = Path(path)
    return result


def owners(paths):
    # usrmerge distributions may record an identical file under /lib or
    # /usr/lib. Search all candidates together, then require an exact match.
    aliases = {}
    for path in paths:
        real = path.resolve(strict=True)
        for candidate in {str(path), str(real)}:
            aliases[candidate] = real
            if candidate.startswith("/usr/lib/"):
                aliases[candidate[4:]] = real
            if candidate.startswith("/lib/"):
                aliases["/usr" + candidate] = real
    query = subprocess.run(["dpkg-query", "--search", *sorted(aliases)],
                           capture_output=True, text=True, env=dict(os.environ, LC_ALL="C"))
    if query.returncode not in (0, 1):
        raise RuntimeError(query.stderr)
    found = {}
    for line in query.stdout.splitlines():
        pkg, _, path = line.partition(": ")
        if path in aliases and Path(path).resolve() == aliases[path]:
            real = aliases[path]
            ensure(pkg == found.setdefault(real, pkg), f"Multiple package owners for {path}")
    missing = set(aliases.values()) - found.keys()
    ensure(not missing, f"Missing Debian package owners: {sorted(missing)}")
    return {path: found[path.resolve()] for path in paths}


def copy_notices(base, packages):
    fields = "\t".join("${" + field + "}" for field in
                       ("binary:Package", "Package", "Version", "source:Package", "source:Version", "Architecture"))
    listing = output("dpkg-query", "--show", "--showformat=" + fields + "\n", *sorted(packages))
    metadata = {}
    for row in listing.splitlines():
        key, name, version, source, source_version, arch = row.split("\t")
        notice = Path("/usr/share/doc") / name / "copyright"
        ensure(notice.is_file(), f"Missing copyright file for {key}. Install its documentation.")
        relative = Path("licenses/linux") / name / "copyright"
        (base / relative).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(notice, base / relative)
        metadata[key] = dict(package=name, version=version, source=source,
                             source_version=source_version, architecture=arch, copyright=str(relative))
    ensure(metadata.keys() == packages, "Incomplete Debian source package inventory")
    # Debian copyright notices frequently refer to these texts by absolute path.
    common = base / "licenses/linux/common-licenses"
    common.mkdir()
    for text in sorted(Path("/usr/share/common-licenses").iterdir()):
        if text.is_file():
            shutil.copyfile(text, common / text.name)
    return metadata


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stage(base):
    studio = base / "luma-studio"
    app = base / "libexec/luma-studio"
    app.parent.mkdir()
    studio.rename(app)
    deps = linked(output("ldd", app))
    bundled = {name: path for name, path in deps.items() if name not in HOST}
    ensure("libgtk-4.so.1" in bundled, "GTK runtime missing from the desktop build")
    schemas = sorted((Path("/usr") / SCHEMAS).glob("org.gtk.gtk4.*.gschema.xml"))
    ensure(schemas, "Install libgtk-4-common to provide GTK 4 settings schemas")
    sources = {Path("lib") / name: path for name, path in bundled.items()}
    sources.update({SCHEMAS / path.name: path for path in schemas})
    packages = owners(sources.values())
    metadata = copy_notices(base, set(packages.values()))
    records = {}
    for relative, source in sorted(sources.items()):
        dest = base / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
        records[str(relative)] = dict(package=packages[source], sha256=digest(dest))
    subprocess.run(["glib-compile-schemas", "--strict", base / SCHEMAS], check=True)
    manifest = dict(loader=LOADER, build_libc=os.confstr("CS_GNU_LIBC_VERSION"),
                    host_libraries=sorted(deps.keys() & HOST), packages=metadata, files=records,
                    compiled_schemas_sha256=digest(base / SCHEMAS / "gschemas.compiled"))
    (base / "linux-runtime.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n",
                                              encoding="utf-8")
    studio.write_text(LAUNCHER, encoding="utf-8")
    studio.chmod(0o755)
    verify(base)


def verify(base):
    base = base.resolve()
    info = json.loads((base / "linux-runtime.json").read_text(encoding="utf-8"))
    ensure(info["loader"] == LOADER, "Unexpected dynamic loader")
    ensure((base / "luma-studio").read_text(encoding="utf-8") == LAUNCHER,
           "Unexpected studio launcher")
    ensure(os.access(base / "luma-studio", os.X_OK), "Launcher lacks execute permission")
    for relative, record in info["files"].items():
        ensure(digest(base / relative) == record["sha256"], f"Corrupt dependency {relative}")
        package = info["packages"][record["package"]]
        ensure(package["source_version"] and (base / package["copyright"]).stat().st_size,
               f"Missing package information for {relative}")
    ensure(digest(base / SCHEMAS / "gschemas.compiled") == info["compiled_schemas_sha256"],
           "Compiled schema cache changed")
    libs = base / "lib"
    expected = {Path(k).name for k in info["files"] if k.startswith("lib/")}
    ensure("libgtk-4.so.1" in expected and expected.isdisjoint(HOST), "Invalid library inventory")
    ensure({f.name for f in libs.iterdir()} == expected, "Unexpected or missing bundled libraries")
    actual = linked(output(LOADER, "--library-path", libs, "--list", base / "libexec/luma-studio"))
    ensure(actual.keys() - HOST == expected, "Desktop dependency graph changed")
    for name in sorted(expected):
        ensure(actual[name] == libs / name, f"Using external {name}: {actual[name]}")
    for name in ("luma-cli", "luma-mcp", "luma-player", "luma-godot", "adapters/godot/libluma_bridge.so"):
        deps = linked(output(LOADER, "--list", base / name))
        ensure(deps.keys() <= HOST, f"Unexpected dependencies for {name}: {deps.keys() - HOST}")
    print(f"Verified {len(expected)} bundled desktop libraries from {len(info['packages'])} Debian packages.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", type=Path, required=True, help="Extracted portable archive")
    verify(parser.parse_args().check)
