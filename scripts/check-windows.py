#!/usr/bin/env python3
"""Check an extracted ZIP and run both servers on Windows. Use a host CLI for cross verification."""
import argparse
import hashlib
import os
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from package_adapters import check_skills


def check_players(player, godot, bundle):
    subprocess.run([player, bundle, "Walk"], check=True, timeout=60)
    subprocess.run([godot, bundle, "24", "--skin", "Lagoon", "--clip", "Walk", "--clip", "Idle"],
                   check=True, timeout=60)
    stream = json.loads((bundle / "playback.rigpose.json").read_text(encoding="utf-8"))
    assert stream["version"] == 1 and stream["fps"] == 24 and stream["ticks_per_second"] == 120000
    assert stream["manifest_sha256"] == hashlib.sha256((bundle / "manifest.json").read_bytes()).hexdigest()
    assert {clip["name"] for clip in stream["clips"]} == {"Walk", "Idle"}
    assert [skin["name"] for skin in stream["skins"]] == ["Lagoon"]
    variants = stream["skins"][0]["clips"]
    assert len(variants) == len(stream["clips"]) == 2
    for clip, variant in zip(stream["clips"], variants):
        assert clip["id"] == variant["id"] and clip["duration"] == variant["duration"]
        assert len(clip["samples"]) > 1 and clip["samples"][0]["draws"]
        assert [s["tick"] for s in clip["samples"]] == [s["tick"] for s in variant["samples"]]


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("archive", type=Path)
parser.add_argument("--host-cli", type=Path)
args = parser.parse_args()
archive = args.archive.resolve(strict=True)
checksum = archive.with_suffix(".zip.sha256").read_text().split()[0]
assert hashlib.sha256(archive.read_bytes()).hexdigest() == checksum
with tempfile.TemporaryDirectory(prefix="Luma portable Ž ") as tmp:
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None
        z.extractall(tmp)
    base = Path(tmp) / archive.stem
    check_skills(base)
    for row in (base / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines():
        digest, name = row.split("  ", 1)
        assert hashlib.sha256((base / name).read_bytes()).hexdigest() == digest, name
    for name in ["Connect Codex.cmd", "START-HERE.md", "codex.md", "Workspace/Beacon.rigproj",
                 "luma-studio.exe", "luma-cli.exe", "luma-mcp.exe", "artist-tools.md",
                 "luma-player.exe", "luma-godot.exe", "godot.md", "unity.md",
                 "adapters/godot/luma_bridge.dll", "adapters/godot/luma.gdextension",
                 "adapters/godot/luma_live.gd", "adapters/unity/LumaPlayer.cs",
                 "adapters/unity/LumaRuntime.cs", "adapters/unity/LumaAttachment.shader",
                 "adapters/luma_bridge.h"]:
        assert (base/name).is_file(), name
    assert {p.name for p in (base / "Examples").iterdir()} == {"Lift.rigproj", "Lift.gif", "README.md", "EmberMage"}
    for f in ["README.md", "source/Mage.png", "source/mask-plan.json"]:
        assert (base / "Examples/EmberMage" / f).is_file(), f
    imports = json.loads((base / "system-dlls.json").read_text())
    assert "user32.dll" in imports["luma-studio.exe"]
    for binary in ("luma-player.exe", "luma-godot.exe", "luma_bridge.dll"):
        assert "kernel32.dll" in imports[binary], binary
    version = (base/"adapters/VERSION").read_text().strip()
    assert archive.stem == f"Luma-{version}-Windows-x64"
    if os.name == "nt":
        cli = base / "luma-cli.exe"
        subprocess.run([base / "luma-studio.exe", "--check-window"], timeout=45, check=True)
        for exe in ["luma-mcp.exe", "luma-studio.exe"]:
            subprocess.run([sys.executable, Path(__file__).with_name("check-codex.py"), base/exe],
                           timeout=120, check=True)
        subprocess.run([sys.executable, Path(__file__).with_name("check-live.py"), base/"luma-studio.exe"],
                       timeout=120, check=True)
    else:
        if not args.host_cli:
            parser.error("Pass --host-cli PATH to check the example on a non-Windows host")
        cli = args.host_cli.resolve(strict=True)
        print("Cross check only. Windows executable launch skipped.")
    for cmd in [["validate", "Workspace/Beacon.rigproj"], ["validate","Examples/Lift.rigproj"],
                ["validate", "Examples/EmberMage/EmberMage.rigproj"],
                ["render", "Workspace/Beacon.rigproj", "first.png", "--size", "128"],
                ["export", "Workspace/Beacon.rigproj", "out"], ["verify", "out"]]:
        subprocess.run([cli, *cmd], cwd=base, check=True, timeout=45, stdout=subprocess.PIPE)
    if os.name == "nt":
        check_players(base / "luma-player.exe", base / "luma-godot.exe", base / "out")
        subprocess.run([sys.executable, Path(__file__).with_name("check-bridge.py"),
                        base/"adapters/godot/luma_bridge.dll", base/"out", version], check=True, timeout=60)
    assert (base / "first.png").read_bytes().startswith(b"\x89PNG")
print("Archive, checksums, example, render and runtime verification passed")
