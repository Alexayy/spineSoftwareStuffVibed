#!/usr/bin/env bash
# Exercise the local build without relying on Cargo paths or an existing project.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
archive=${1:?"Pass the locally built .tar.gz archive"}
actual=$(sha256sum -- "$archive")
if [[ $(cat -- "$archive.sha256") != "${actual%% *}  ${archive##*/}" ]]; then
    echo "Archive checksum or basename mismatch" >&2
    exit 1
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/Luma package Ž.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
tar xzf "$archive" --strip-components=1 -C "$work"
cd "$work"
python3 "$repo/scripts/package_adapters.py" --check-skills "$work"
test -s docs/authoring.md
test -s docs/godot.md
test -s docs/unity.md
test -s adapters/godot/luma.gdextension
test -s adapters/godot/luma_live.gd
test -s adapters/unity/LumaPlayer.cs
test -s adapters/unity/LumaRuntime.cs
test -s adapters/unity/LumaAttachment.shader
test -s adapters/luma_bridge.h
test -s docs/IMPLEMENTATION_STATUS.md
test -s docs/workspace.png
test -s THIRD_PARTY_NOTICES.md
test -d licenses
test -s examples/README.md
test -s examples/Lift.gif
test -s examples/EmberMage/README.md
test -s examples/EmberMage/source/Mage.png
test -s examples/EmberMage/source/mask-plan.json
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
if [[ "$archive" == *-portable.tar.gz || -f linux-runtime.json ]]; then
    python3 "$repo/scripts/linux_runtime.py" --check "$work"
    if [[ ${LUMA_CHECK_DESKTOP:-0} == 1 ]]; then
        python3 scripts/check-live.py ./luma-studio
    fi
fi
./luma-cli validate examples/Lift.rigproj
./luma-cli validate examples/EmberMage/EmberMage.rigproj
python3 scripts/check-codex.py ./luma-mcp
./luma-cli demo beacon.rigproj
./luma-cli validate beacon.rigproj
legacy="$repo/crates/io/tests/fixtures/beacon-v1.rigproj"
./luma-cli migrate "$legacy" migrated.rigproj --dry-run > dry.json
test ! -e migrated.rigproj
./luma-cli migrate "$legacy" migrated.rigproj --create > created.json
python3 - <<'PY'
import hashlib
import json
from pathlib import Path
dry, created = [json.loads(Path(p).read_text()) for p in ("dry.json", "created.json")]
assert dry["dry_run"] is True and created["dry_run"] is False
report = created["migration"]
assert dry["migration"] == report and (report["from"], report["to"]) == (1, 2)
data = Path("migrated.rigproj").read_bytes()
assert len(data) == report["bytes"] and hashlib.sha256(data).hexdigest() == report["sha256"]
PY
./luma-cli render migrated.rigproj preview.png --size 192 --ticks 30000
./luma-cli export beacon.rigproj runtime
./luma-cli verify runtime
python3 "$repo/scripts/check-bridge.py" adapters/godot/libluma_bridge.so runtime "$(cat adapters/VERSION)"
./luma-player runtime Walk
./luma-godot runtime
if command -v godot >/dev/null; then
    godot --headless --path adapters/godot --script live_smoke.gd -- "$work/runtime" "$(cat adapters/VERSION)"
    godot --headless --path adapters/godot --script smoke.gd -- "$work/runtime"
fi
./luma-mcp --stdio --workspace "$work" > replies.jsonl <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"package-smoke","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_project","arguments":{"demo":true}}}
RPC
python3 - <<'PY'
import json
with open("replies.jsonl") as replies:
    init, catalog, sample = [json.loads(line)["result"] for line in replies]
assert init["protocolVersion"] == "2025-11-25"
tools = {item["name"] for item in catalog["tools"]}
assert {"get_project", "import_audio", "apply_commands", "render_preview", "save_project", "export_runtime"} <= tools
assert not sample["isError"] and sample["structuredContent"]["rigs"][0]["clips"] == 10
print(f"Package smoke passed with {len(tools)} headless MCP tools and the ten-clip demo.")
PY
