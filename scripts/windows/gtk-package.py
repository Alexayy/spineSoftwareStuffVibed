#!/usr/bin/env python3
"""Build and smoke-test a movable Windows GTK ZIP from a UCRT64 installation."""
import argparse
from collections import deque
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from package_adapters import check_skills, stage
TRIPLE = "x86_64-pc-windows-gnu"
EXES = ("luma-studio", "luma-cli", "luma-mcp")
BRIDGE = Path("adapters/godot/luma_bridge.dll")


def imports(text):
    names = re.findall(r"^\s*DLL Name:\s*([^\r\n]+)", text, re.MULTILINE | re.IGNORECASE)
    for entry in names:
        name = entry.strip().lower()
        if not re.fullmatch(r"[\w.+-]+\.dll", name):
            raise ValueError(f"Unexpected PE import {entry!r}")
        yield name


def dependencies(seeds, libraries, system, inspect):
    """Include plugin imports as well as all transitive executable imports."""
    pending = deque(seeds)
    seen = set()
    bundled = {}
    external = set()
    graph = {}
    while pending:
        binary = pending.popleft()
        if binary in seen:
            continue
        seen.add(binary)
        names = sorted(set(imports(inspect(binary))))
        graph[binary.name] = names
        for name in names:
            if name.startswith(("api-ms-win-", "ext-ms-win-")):
                external.add(name)
            elif name in libraries:
                if name not in bundled:
                    bundled[name] = libraries[name]
                    pending.append(libraries[name])
            elif name in system:
                external.add(name)
            else:
                raise FileNotFoundError(f"{binary.name} needs {name}, absent from UCRT64 and System32")
    return bundled, {"imports": graph, "system": sorted(external)}


def bundle_libraries(root, seeds, libraries, system, inspect):
    # The engine loads the adapter from its own project, with no desktop
    # launcher or access to Luma's bin directory. Resolve its closure separately.
    bridge = root / BRIDGE
    desktop, report = dependencies(seeds, libraries, system, inspect)
    adapter, plugin = dependencies([bridge], libraries, system, inspect)
    for target, dlls in ((root / "bin", desktop), (bridge.parent, adapter)):
        for source in dlls.values():
            copy_file(source, target / source.name)
    report["imports"].update(plugin["imports"])
    report["system"] = sorted(set(report["system"]) | set(plugin["system"]))
    report["adapter"] = {"path": BRIDGE.as_posix(), "dependencies": sorted(adapter)}
    return desktop, report


def self_test():
    programs = {key: Path(key) for key in ("studio.exe", "plugin.dll", "a.dll", "b.dll", "c.dll")}
    links = {"studio.exe": ["A.DLL", "KERNEL32.dll"], "plugin.dll": ["c.dll"],
             "a.dll": ["b.dll"], "b.dll": ["a.dll"], "c.dll": ["api-ms-win-core-x.dll"]}

    def show(path):
        return "".join(f"  DLL Name: {v}\r\n" for v in links[path.name])

    seeds = [programs["studio.exe"], programs["plugin.dll"]]
    dlls, report = dependencies(seeds, programs, {"kernel32.dll"}, show)
    assert sorted(dlls) == ["a.dll", "b.dll", "c.dll"]
    assert report["system"] == ["api-ms-win-core-x.dll", "kernel32.dll"]
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory) / "Luma test"
        paths = {name: Path(directory) / name for name in programs}
        for name, path in paths.items():
            path.write_text(name)
        links[BRIDGE.name] = ["a.dll", "KERNEL32.DLL"]
        copy_file(paths["plugin.dll"], root / BRIDGE)
        _, report = bundle_libraries(root, [paths["plugin.dll"]], paths, {"kernel32.dll"}, show)
        assert report["adapter"]["dependencies"] == ["a.dll", "b.dll"]
        assert sorted(p.name for p in (root / BRIDGE).parent.glob("*.dll")) == [
            "a.dll", "b.dll", BRIDGE.name]
        assert sorted(p.name for p in (root / "bin").glob("*.dll")) == ["c.dll"]
        assert report["system"] == ["api-ms-win-core-x.dll", "kernel32.dll"]
    for name, error in [("missing.dll", FileNotFoundError), ("../bogus.dll", ValueError)]:
        links["b.dll"] = [name]
        try:
            dependencies(seeds, programs, {"kernel32.dll"}, show)
        except error:
            continue
        raise AssertionError(f"Failed to reject {name}")
    print("Windows dependency traversal tests passed.")


def copy_file(src, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dest)


def resources(prefix, root):
    for sub in ("share/glib-2.0/schemas", "share/icons/Adwaita", "share/icons/hicolor",
                "share/mime", "share/licenses", "share/gtk-4.0", "etc/gtk-4.0",
                "etc/fonts", "share/fontconfig"):
        source = prefix / sub
        if source.is_dir():
            shutil.copytree(source, root / sub)
    for name in ("gtk40", "glib20", "gdk-pixbuf", "gtk40-properties"):
        for source in (prefix / "share/locale").glob(f"*/LC_MESSAGES/{name}.mo"):
            copy_file(source, root / source.relative_to(prefix))
    schemas = root / "share/glib-2.0/schemas"
    subprocess.run([prefix / "bin/glib-compile-schemas.exe", schemas], check=True)
    for required in ("share/glib-2.0/schemas/gschemas.compiled", "share/icons/Adwaita/index.theme",
                     "share/mime/mime.cache"):
        if not (root / required).is_file():
            raise FileNotFoundError(f"Missing GTK runtime resource {required}")
    for sub in ("lib/gdk-pixbuf-2.0", "lib/gio/modules", "lib/gtk-4.0"):
        for source in (prefix / sub).rglob("*.dll"):
            copy_file(source, root / source.relative_to(prefix))
    if (root / "lib/gdk-pixbuf-2.0").exists():
        tool = "bin/gdk-pixbuf-query-loaders.exe"
        copy_file(prefix / tool, root / tool)
    if (root / "lib/gio/modules").exists():
        tool = "bin/gio-querymodules.exe"
        copy_file(prefix / tool, root / tool)


def install_binaries(root, prefix, build):
    for name in EXES:
        copy_file(build / f"release/{name}.exe", root / f"bin/{name}.exe")
    for name in ("player", "godot"):
        copy_file(build / f"release/examples/{name}.exe", root / f"bin/luma-{name}.exe")

    def inspect(path):
        return subprocess.check_output([prefix / "bin/objdump.exe", "-p", path],
                                       text=True, encoding="utf-8", errors="replace",
                                       env=dict(os.environ, LC_ALL="C"))

    seeds = sorted(root.rglob("*.exe")) + sorted((root / "lib").rglob("*.dll"))
    libraries = {p.name.lower(): p for p in (prefix / "bin").glob("*.dll")}
    system = {p.name.lower() for p in (Path(os.environ["SystemRoot"]) / "System32").glob("*.dll")}
    bundled, report = bundle_libraries(root, seeds, libraries, system, inspect)
    if not any("gtk-4" in name for name in bundled):
        raise RuntimeError("Could not find the GTK DLL dependency of the desktop")
    (root / "dlls.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    if (root / "lib/gio/modules").exists():
        subprocess.run([root / "bin/gio-querymodules.exe", root / "lib/gio/modules"], check=True)
    print(f"Bundled {len(bundled)} imported DLLs plus runtime modules.")


def notices(root, packages):
    rows = []
    for package in packages:
        if not package["source"]:
            continue
        key = package["name"] + "-" + package["version"]
        rows.append({"crate": key, "license": package["license"], "source": package["source"]})
        origin = Path(package["manifest_path"]).parent
        dest = root / "licenses/rust" / key
        for src in origin.iterdir():
            if src.is_file() and src.name.upper().startswith(
                    ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE")):
                copy_file(src, dest / src.name)
        if not dest.exists():
            copy_file(origin / "Cargo.toml", dest / "Cargo.toml")
    (root / "licenses/cargo.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")


def launcher(root):
    # Build the loader index from the extracted location. Absolute paths from
    # the build host are invalid after the user relocates the distribution.
    lines = ["@echo off", "setlocal DisableDelayedExpansion",
             'set "PATH=%~dp0bin;%PATH%"', 'set "XDG_DATA_DIRS=%~dp0share"',
             'set "GSETTINGS_SCHEMA_DIR=%~dp0share\\glib-2.0\\schemas"']
    for loaders in (root / "lib/gdk-pixbuf-2.0").glob("*/loaders"):
        sub = str(loaders.relative_to(root))
        lines += [f'set "GDK_PIXBUF_MODULEDIR=%~dp0{sub}"',
                  f'set "GDK_PIXBUF_MODULE_FILE=%~dp0{sub}\\..\\loaders.cache"',
                  '"%~dp0bin\\gdk-pixbuf-query-loaders.exe" > "%GDK_PIXBUF_MODULE_FILE%"',
                  "if errorlevel 1 exit /b 1"]
    lines += ['"%~dp0bin\\luma-studio.exe" %*', 'exit /b %errorlevel%']
    (root / "Luma Studio.cmd").write_bytes(("\r\n".join(lines) + "\r\n").encode("ascii"))


def smoke(root, work, prefix):
    """No UCRT64 PATH, no preinstalled GTK configuration, fresh profile."""
    check_skills(root)
    system = Path(os.environ["SystemRoot"])
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(
        ("MSYS", "MINGW", "GTK", "GIO_", "GDK_", "XDG_", "GSETTINGS_"))}
    env.update(PATH=os.pathsep.join(map(str, (root / "bin", system / "System32", system))),
               GSK_RENDERER="cairo", LUMA_RENDERER="cpu", GSETTINGS_BACKEND="memory",
               HOME=str(work), APPDATA=str(work), LOCALAPPDATA=str(work),
               XDG_DATA_DIRS=str(root / "share"), GSETTINGS_SCHEMA_DIR=str(root / "share/glib-2.0/schemas"))
    command = system / "System32/cmd.exe"
    subprocess.run(f'"{command}" /d /c call "Luma Studio.cmd" --help', cwd=root, env=env,
                   check=True, timeout=60)
    for loaders in (root / "lib/gdk-pixbuf-2.0").glob("*/loaders"):
        cache = loaders.parent / "loaders.cache"
        if not cache.is_file() or not cache.stat().st_size:
            raise RuntimeError("The launcher failed to generate the pixbuf loader index")
        env["GDK_PIXBUF_MODULEDIR"] = str(loaders)
        env["GDK_PIXBUF_MODULE_FILE"] = str(cache)
    cli = root / "bin/luma-cli.exe"
    studio = root / "bin/luma-studio.exe"
    for args in ([studio, "--help"], [cli, "demo", "beacon.rigproj"], [cli, "validate", "beacon.rigproj"],
                 [cli, "render", "beacon.rigproj", "preview.png", "--size", "192"],
                 [cli, "export", "beacon.rigproj", "runtime"], [cli, "verify", "runtime"],
                 [root / "bin/luma-player.exe", "runtime", "Walk"],
                 [root / "bin/luma-godot.exe", "runtime"], [root / "bin/luma-mcp.exe", "--codex-config", "--live-stdio"]):
        subprocess.run(args, cwd=work, env=env, check=True, timeout=60)
    if not (work / "preview.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"):
        raise RuntimeError("CLI smoke test did not produce a PNG")
    # A separate static executable ensures that the MSYS2 Python interpreter's
    # own runtime DLLs cannot satisfy imports missing from the adapter folder.
    probe = work / "check-bridge.exe"
    subprocess.run([prefix / "bin/gcc.exe", "-std=c11", "-municode", "-static",
                    ROOT / "scripts/windows/gtk-smoke-bridge.c", "-o", probe],
                   check=True, timeout=60)
    subprocess.run([probe, root / BRIDGE], cwd=work,
                   env=dict(env, PATH=os.pathsep.join(map(str, (system / "System32", system)))),
                   check=True, timeout=60)
    # Run the existing protocol test inside this interpreter. Launching MSYS2
    # Python from a process with the restricted PATH would mask missing DLLs.
    import runpy
    check = runpy.run_path(str(ROOT / "scripts/check-live.py"))["check"]
    child = subprocess.Popen([studio, "--new", "--live-stdio"], cwd=work, env=env,
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             text=True, encoding="utf-8")
    try:
        check(child)
    finally:
        child.kill()
        child.wait(timeout=10)


def package(prefix):
    if sys.platform != "win32" or os.environ.get("MSYSTEM") != "UCRT64":
        raise SystemExit("Run gtk.sh inside the Windows MSYS2 UCRT64 shell")
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TRIPLE],
        cwd=ROOT, encoding="utf-8"))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "luma-studio")
    build = Path(meta["target_directory"])
    output = ROOT / "target/windows-gtk"
    output.mkdir(exist_ok=True, parents=True)
    name = f"luma-{version}-windows-gtk-x64"
    with tempfile.TemporaryDirectory(dir=output) as temp:
        root = Path(temp) / name
        resources(prefix, root)
        stage(root, build / "release/luma_bridge.dll", version)
        install_binaries(root, prefix, build)
        notices(root, meta["packages"])
        launcher(root)
        copy_file(build / "msys2-packages.txt", root / "msys2-packages.txt")
        copy_file(ROOT / "README.md", root / "README.md")
        copy_file(ROOT / "scripts/check-interchange.py",root / "scripts/check-interchange.py")
        for src in (ROOT / "docs").rglob("*"):
            if src.is_file() and src.suffix in {".md", ".gif", ".png"}:
                copy_file(src, root / src.relative_to(ROOT))
        archive = Path(temp) / f"{name}.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
            for file in sorted(root.rglob("*")):
                if file.is_file():
                    z.write(file, file.relative_to(root.parent))
        with tempfile.TemporaryDirectory(prefix="Luma check ") as fresh:
            with zipfile.ZipFile(archive) as z:
                z.extractall(fresh)
            smoke(Path(fresh) / name, Path(fresh), prefix)
        with archive.open("rb") as stream:
            sha = hashlib.file_digest(stream, "sha256").hexdigest()
        dest = archive.replace(output / archive.name)
        dest.with_suffix(".zip.sha256").write_text(f"{sha}  {dest.name}\n", encoding="ascii")
        print(dest, sha)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--prefix", type=Path)
    args = parser.parse_args()
    if args.self_test:
        self_test()
    elif args.prefix:
        package(args.prefix)
    else:
        parser.error("pass --prefix or --self-test")
