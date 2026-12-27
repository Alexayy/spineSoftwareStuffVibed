"""Verify this run's portable pair, then publish the workspace version once."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def verified_pair(directory, version):
    assets = []
    for name in (f"Luma-{version}-Windows-x64.zip",
                 f"luma-{version}-x86_64-unknown-linux-gnu-portable.tar.gz"):
        archive = directory / name
        checksum = directory / (name + ".sha256")
        with archive.open("rb") as data:
            digest = hashlib.file_digest(data, "sha256").hexdigest()
        if not archive.stat().st_size or checksum.read_text("ascii").splitlines() != [f"{digest}  {name}"]:
            raise ValueError(f"Invalid or mismatched checksum for {name}")
        assets.extend([archive, checksum])
    return assets


def lookup(repo, path):
    result = subprocess.run(["gh", "api", f"repos/{repo}/{path}"], capture_output=True, text=True)
    if result.returncode and "HTTP 404" in result.stderr:
        return None
    result.check_returncode()
    return json.loads(result.stdout)


def publish(repo, sha, ref, version, assets):
    tag = f"v{version}"
    if ref.startswith("refs/tags/") and ref != f"refs/tags/{tag}":
        raise ValueError(f"Tag must match Cargo.toml ({tag})")
    release = lookup(repo, f"releases/tags/{tag}")
    if release:
        expected = {asset.name for asset in assets}
        uploaded = {a["name"] for a in release["assets"] if a["state"] == "uploaded"}
        if release["draft"] or not expected.issubset(uploaded):
            raise RuntimeError(f"Inspect the incomplete {tag} release before retrying")
        print(f"{tag} already published. Retaining its original commit and downloads.")
        return
    if lookup(repo, f"git/ref/tags/{tag}"):
        if lookup(repo, f"commits/{tag}")["sha"] != sha:
            raise RuntimeError(f"Existing tag {tag} identifies a different commit")
    # gh stages assets in a draft and publishes once all uploads finish.
    notes = f"""Download the archive for your operating system and extract the entire folder.

* **Windows x64**. Open `luma-studio.exe`. This is the compact Win32 editor.
* **Linux x86_64**. Run `./luma-studio` from a graphical session on a system with glibc 2.39 or newer. GTK is bundled.

Both include a demo, CLI, Codex MCP server, player, Godot export tool and engine adapters.
See the [quick start](https://github.com/{repo}/blob/{tag}/README.md) and [Codex setup](https://github.com/{repo}/blob/{tag}/docs/codex.md). The adjacent .sha256 files verify the archives.
"""
    subprocess.run(["gh", "release", "create", tag, "--repo", repo, "--target", sha,
                    "--title", f"Luma Studio {version}", "--notes", notes, *assets], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--check", action="store_true", help="Verify locally without contacting GitHub")
    args = parser.parse_args()
    with (ROOT / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["workspace"]["package"]["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        parser.error("Only stable workspace versions can be published automatically")
    assets = verified_pair(args.directory, version)
    print(f"Validated both portable archives for {version}")
    if not args.check:
        publish(os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SHA"],
                os.environ["GITHUB_REF"], version, assets)


if __name__ == "__main__":
    main()
