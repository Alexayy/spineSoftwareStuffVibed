#!/usr/bin/env python3
"""Build a portable Win64 editor, CLI, MCP server, example, guides and notices."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import zipfile
from package_adapters import stage

ROOT = Path(__file__).resolve().parents[1]
TRIPLE = "x86_64-pc-windows-msvc"


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, encoding="utf-8").strip()


def pe_check(path, subsystem=None):
    data = path.read_bytes()
    if data[:2] != b"MZ":
        raise ValueError(f"Expected a Windows executable at {path}")
    pe = struct.unpack_from("<I", data, 60)[0]
    machine, count = struct.unpack_from("<HH", data, pe + 4)
    optional = pe + 24
    if (data[pe:pe+4] != b"PE\0\0" or machine != 0x8664 or not count or
            struct.unpack_from("<H", data, optional)[0] != 0x20b):
        raise ValueError(f"Expected an x64 PE32+ image in {path}")
    dll = path.suffix.lower() == ".dll"
    characteristics = struct.unpack_from("<H", data, pe + 22)[0]
    if bool(characteristics & 0x2000) != dll:
        raise ValueError(f"PE DLL flag disagrees with the file type in {path}")
    # The MSVC and cross linkers may select different subsystems for a DLL.
    if not dll and struct.unpack_from("<H", data, optional + 68)[0] != subsystem:
        raise ValueError(f"Wrong executable subsystem in {path}")
    sections = optional + struct.unpack_from("<H", data, pe + 20)[0]

    def offset(rva):
        for i in range(count):
            _, start, length, off = struct.unpack_from("<IIII", data, sections + i*40 + 8)
            if start <= rva < start + length:
                return off + rva - start
        raise ValueError("Invalid PE section address")

    if dll:
        exports = offset(struct.unpack_from("<I", data, optional + 112)[0])
        count_names = struct.unpack_from("<I", data, exports + 24)[0]
        names = offset(struct.unpack_from("<I", data, exports + 32)[0])
        symbols = set()
        for i in range(count_names):
            pos = offset(struct.unpack_from("<I", data, names + 4 * i)[0])
            symbols.add(data[pos:data.index(0, pos)].decode())
        required = {"luma_request_v1", "luma_free_v1", "luma_rgba_v1", "luma_godot_init"}
        if required - symbols:
            raise ValueError(f"Missing runtime symbols {required - symbols}")

    table = offset(struct.unpack_from("<I", data, optional+120)[0])
    imports = set()
    while True:
        name = struct.unpack_from("<I", data, table + 12)[0]
        if not name:
            break
        p = offset(name)
        imports.add(data[p:data.index(0, p)].decode().lower())
        table += 20
    allowed = {"advapi32.dll", "bcrypt.dll", "bcryptprimitives.dll", "comdlg32.dll", "gdi32.dll",
               "kernel32.dll", "msvcrt.dll", "ntdll.dll", "ole32.dll", "shell32.dll", "user32.dll",
               "userenv.dll", "ucrtbase.dll", "ws2_32.dll", "dbghelp.dll"}
    extra = {v for v in imports - allowed if not v.startswith("api-ms-win-")}
    if not imports or extra:
        raise ValueError(f"Unexpected portable DLL requirements {extra}")
    return sorted(imports)


def notices(base, meta):
    tree = run("cargo", "tree", "--locked", "--target", TRIPLE, "-p", "luma-portable", "-p",
               "luma-automation", "-p", "luma-bridge", "-p", "luma-runtime",
               "--prefix", "none", "--edges", "normal,build", "--no-dedupe")
    needed = set(re.findall(r"^(?!luma-)([\w-]+) v([^\s]+)", tree, re.M))
    lines = ["# Windows build dependencies", "", "The editor uses Windows system DLLs. Upstream notices are included under licenses.", ""]
    files = base / "licenses"
    for p in meta["packages"]:
        key = p["name"], p["version"]
        if key not in needed:
            continue
        needed.remove(key)
        src = Path(p["manifest_path"]).parent
        dest = files / src.name
        dest.mkdir(parents=True)
        lines.append(f"- {src.name} ({p['license']})")
        for f in src.iterdir():
            if f.is_file() and f.name.upper().startswith(("LICENSE","LICENCE","COPYING","COPYRIGHT","NOTICE")):
                shutil.copyfile(f, dest / f.name)
        if not any(dest.iterdir()):
            shutil.copyfile(src / "Cargo.toml", dest / "Cargo.toml")
            if "Apache-2.0" in p["license"]:
                shutil.copyfile(ROOT / "scripts/windows/Apache-2.0.txt", dest / "Apache-2.0.txt")
            else:
                raise ValueError(f"Review license for {src.name}")
    if needed:
        raise ValueError(f"Missing source manifests {needed}")
    rust = Path(run("rustc","--print","sysroot")) / "share/doc/rust"
    if (rust/"COPYRIGHT-library.html").is_file():
        shutil.copyfile(rust/"COPYRIGHT-library.html", files/"COPYRIGHT-library.html")
    (base/"THIRD_PARTY_NOTICES.md").write_text("\n".join(lines)+"\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cross", action="store_true", help="Use the completed scripts/windows/cross.sh build")
    args = parser.parse_args()
    host = re.search(r"^host: (.+)$", run("rustc", "-vV"), re.M)[1]
    if not args.cross:
        if host != TRIPLE:
            parser.error("Use a Windows x64 MSVC host or build with scripts/windows/cross.sh and pass --cross")
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", TRIPLE,
                        "-p", "luma-portable", "-p", "luma-automation", "--bins"], check=True, cwd=ROOT)
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", TRIPLE,
                        "-p", "luma-bridge", "--lib"], check=True, cwd=ROOT)
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", TRIPLE,
                        "-p", "luma-runtime", "--example", "player", "--example", "godot"],
                       check=True, cwd=ROOT)
    meta = json.loads(run("cargo","metadata","--format-version","1","--locked","--filter-platform",host))
    target = Path(meta["target_directory"])
    src = (target / "portable" if args.cross else target) / TRIPLE / "release"
    version = next(p["version"] for p in meta["packages"] if p["name"] == "luma-portable")
    name = f"Luma-{version}-Windows-x64"
    archive = target / (name + ".zip")
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        base = Path(tmp) / name
        work = base / "Workspace"
        work.mkdir(parents=True)
        imports = {}
        for binary in ("luma-portable", "luma-cli", "luma-mcp"):
            out = base / (("luma-studio" if binary == "luma-portable" else binary) + ".exe")
            shutil.copy2(src/(binary+".exe"), out)
            imports[out.name] = pe_check(out, 2 if binary=="luma-portable" else 3)
        for example in ("player", "godot"):
            out = base / f"luma-{example}.exe"
            shutil.copy2(src / "examples" / f"{example}.exe", out)
            imports[out.name] = pe_check(out, 3)
        dll = stage(base, src / "luma_bridge.dll", version)
        imports[dll.name] = pe_check(dll)
        (base / "system-dlls.json").write_text(json.dumps(imports,indent=2)+"\n")
        cli = target / "release/luma-cli" if args.cross else base / "luma-cli.exe"
        run(cli, "demo", work/"Beacon.rigproj")
        run(cli, "validate", work/"Beacon.rigproj")
        (base/"Connect Codex.cmd").write_text((ROOT/"scripts/windows/connect-codex.cmd").read_text(),newline="\r\n")
        shutil.copy2(ROOT/"docs/windows.md", base/"START-HERE.md")
        for doc in ["automation.md","artist-tools.md","codex.md","formats.md","evaluation.md","godot.md","unity.md","interchange-qa.md"]:
            shutil.copy2(ROOT/"docs"/doc,base/doc)
        (base/"scripts").mkdir(exist_ok=True)
        shutil.copy2(ROOT/"scripts/check-interchange.py",base/"scripts/check-interchange.py")
        (base / "Examples").mkdir()
        for example in ("Lift.rigproj", "Lift.gif", "README.md"):
            shutil.copy2(ROOT / "examples" / example, base / "Examples" / example)
        notices(base,meta)
        hashes = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.relative_to(base).as_posix()}"
                  for f in sorted(base.rglob("*")) if f.is_file()]
        (base/"SHA256SUMS.txt").write_bytes(("\n".join(hashes)+"\n").encode())
        with zipfile.ZipFile(Path(tmp)/archive.name,"w",zipfile.ZIP_DEFLATED,compresslevel=9) as z:
            for f in sorted(base.rglob("*")):
                if f.is_file():
                    z.write(f, f.relative_to(tmp))
        (Path(tmp)/archive.name).replace(archive)
        shutil.copy2(base/"luma-studio.exe",target/"luma-studio.exe")
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_suffix(".zip.sha256").write_bytes(f"{checksum}  {archive.name}\n".encode())
    print(archive, checksum)


if __name__ == "__main__":
    main()
