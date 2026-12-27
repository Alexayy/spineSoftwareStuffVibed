#!/usr/bin/env bash
# Explicitly run by the operator. Never replace a registered server silently.
set -euo pipefail
base=$(cd "$(dirname "$0")/.." && pwd)
bin=$base
if [[ ! -x "$bin/luma-mcp" ]]; then bin="$base/target/release"; fi
if [[ ! -x "$bin/luma-mcp" ]]; then echo 'Build luma-automation in release mode first.' >&2; exit 1; fi
cli=${CODEX_BIN:-codex}
if ! command -v "$cli" >/dev/null && [[ -x /usr/lib/chatgpt/resources/codex ]]; then cli=/usr/lib/chatgpt/resources/codex; fi
if [[ ${1:-} == --live-stdio ]]; then
    id=luma_live
    shift
    args=(--live-stdio)
    [[ $# == 0 ]] || args+=("$(realpath -e "$1")")
    cmd=("$bin/luma-studio" "${args[@]}")
else
    id=luma
    root=${1:-"$bin/Workspace"}
    mkdir -p "$root"
    if [[ $# == 0 && ! -e "$root/Beacon.rigproj" && -x "$bin/luma-cli" ]]; then
        "$bin/luma-cli" demo "$root/Beacon.rigproj" >/dev/null
    fi
    args=(--workspace "$(realpath -e "$root")")
    cmd=("$bin/luma-mcp" --stdio "${args[@]}")
fi
"$bin/luma-mcp" --codex-config "${args[@]}"
if ! command -v "$cli" >/dev/null;then
    echo 'Codex CLI unavailable. Copy the block above into your Codex config.toml.' >&2; exit 1
fi
servers=$("$cli" mcp list --json)
if python3 -c 'import json,sys;sys.exit(any(s["name"]==sys.argv[1] for s in json.load(sys.stdin)))' "$id" <<<"$servers";then
    "$cli" mcp add "$id" -- "${cmd[@]}"
else
    echo "Could not add $id. Check the existing Codex server list. No settings changed." >&2
    exit 1
fi
