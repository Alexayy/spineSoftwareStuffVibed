#!/usr/bin/env python3
"""Author, inspect and save a real animation in an isolated Codex or direct MCP session."""
import argparse
import base64
import itertools
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time
import shutil
import tomllib


def check(server, codex, directory, example):
    workspace = directory / "Luma art Ž"
    workspace.mkdir()
    config = subprocess.check_output([server, "--codex-config", "--workspace", workspace])
    settings = tomllib.loads(config.decode())["mcp_servers"]["luma"]
    command = [settings["command"], *settings["args"]]
    assert Path(command[0]).samefile(server) and Path(command[-1]).samefile(workspace)
    env = os.environ.copy()
    env.pop("LUMA_MCP_AUDIT_DIR", None)
    if codex:
        home = directory / "codex"
        home.mkdir()
        (home / "config.toml").write_bytes(config)
        env["CODEX_HOME"] = str(home)
        env["RUST_LOG"] = "error"
        command = [codex, "app-server"]
    with subprocess.Popen(command, env=env, cwd=directory, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf-8") as client:
        watchdog = threading.Timer(90, client.kill)
        watchdog.start()
        ids = itertools.count(1)

        def call(method, params, notification=False):
            req = dict(method=method, params=params, jsonrpc="2.0")
            if not notification:
                req["id"] = next(ids)
            client.stdin.write(json.dumps(req) + "\n")
            client.stdin.flush()
            if notification:
                return
            for line in client.stdout:
                reply = json.loads(line)
                if reply.get("id") == req["id"] and "method" not in reply:
                    if "error" in reply:
                        raise RuntimeError((method, reply["error"]))
                    return reply["result"]
            raise RuntimeError(f"Client closed during {method}")

        def tool(tool_name, image=False, **args):
            if codex:
                result = call("mcpServer/tool/call", dict(server="luma", tool=tool_name,
                              threadId=thread, arguments=args))
            else:
                result = call("tools/call", dict(name=tool_name, arguments=args))
            assert not result.get("isError"), (tool_name, str(result)[:600])
            if image:
                png = next(c for c in result["content"] if c["type"] == "image")
                data = base64.b64decode(png["data"], validate=True)
                assert data.startswith(b"\x89PNG\r\n\x1a\n")
                (directory / (tool_name + ".png")).write_bytes(data)
            return result["structuredContent"]

        try:
            init = dict(name="luma_check", version="1.0")
            if codex:
                call("initialize", dict(clientInfo=init, capabilities={"experimentalApi": True}))
                call("initialized", {}, True)
                thread = call("thread/start", dict(ephemeral=True, cwd=str(directory),
                                                   approvalPolicy="never", sandbox="read-only"))["thread"]["id"]
                info = call("mcpServerStatus/list", dict(threadId=thread, serverName="luma"))
                catalog = next(entry for entry in info["data"] if entry["name"] == "luma")
                names = set(catalog["tools"])
            else:
                call("initialize", dict(clientInfo=init, capabilities={}, protocolVersion="2025-11-25"))
                call("notifications/initialized", {}, True)
                names = {t["name"] for t in call("tools/list", {})["tools"]}
            assert {"draft_animation", "draft_rig", "commit_draft", "review_animation"} <= names, names
            catalog = tool("get_capabilities")
            assert set(catalog["skills"]) == {
                "luma-rigging", "luma-animator", "luma-publish", "luma-texture-cleanup"
            }
            for name in catalog["skills"]:
                guide = tool("get_capabilities", skill=name)["skill"]
                assert guide["name"] == name and f"name: {name}" in guide["text"]
                assert guide["uri"] == f"luma://skills/{name}"
                if not codex:
                    doc = call("resources/read", dict(uri=guide["uri"]))["contents"][0]
                    assert doc["text"] == guide["text"]
            tool("create_project", demo=True)
            tool("get_animation_context")
            keys = [dict(at=f, bone="role:root", y=y, ease="smooth")
                    for f, y in [(0, 0), (5, -7), (14, 38), (20, 51), (29, 45), (39, -5), (48, 0)]]
            for role, values in {
                "head": [(0, 0), (5, -8), (17, 12), (26, 6), (40, -8), (48, 0)],
                "torso": [(0, 0), (5, -9), (20, 5), (34, 1), (39, -7), (48, 0)],
                "scarf": [(0, 0), (9, 12), (22, -18), (34, 16), (44, -7), (48, 0)],
                "thigh_left": [(0, 0), (10, -8), (21, 27), (31, 16), (39, 0), (48, 0)],
                "shin_left": [(0, 0), (13, -12), (21, -56), (33, -25), (39, 0), (48, 0)]
            }.items():
                keys.extend(dict(at=t, bone="role:" + role, rotation=v, ease="smooth") for t, v in values)
            draft = tool("draft_animation", image=True, name="Lift", duration=48, fps=24, motion="wave",
                         looping=True, keys=keys, times=[0, 5, 14, 20, 29, 39, 48])
            assert draft["dry_run"] and tool("get_project")["revision"] == 0
            edit = tool("commit_draft", **draft["commit"])
            assert edit["revision"] == 1
            tool("review_animation", image=True, clip="Lift", times=[0, .25, .5, .75, 1, 1.25, 1.5, 1.75, 2],
                 probe="role:root", looping=True)
            guard = dict(document_id=edit["document_id"], expected_revision=1)
            tool("save_project", path="Lift.rigproj", **guard)
            inventory = tool("list_workspace", kind="project")
            assert [(f["path"], f["tool"]) for f in inventory["files"]] == [("Lift.rigproj", "open_project")]
            tool("close_project", **guard)
            reopened = tool("open_project", path="Lift.rigproj")
            assert reopened["document_id"] == edit["document_id"] and reopened["revision"] == 1
            assert tool("export_runtime", path="Runtime", **guard)["verified"]
            job = tool("export_images", path="Playback", format="gif", clip=edit["clip"],
                       frames=48 if example else 8, size=384 if example else 96, **guard)
            while job["state"] == "running":
                time.sleep(.1)
                job = tool("job_get", job_id=job["job_id"])
            assert job["state"] == "completed", job
            assert (workspace / "Playback" / "animation.gif").read_bytes().startswith(b"GIF")
            assert (workspace / "Lift.rigproj").stat().st_size > 0
            cli = server.with_name("luma-cli" + server.suffix)
            if cli.is_file():
                subprocess.run([cli, "validate", workspace / "Lift.rigproj"], check=True, stdout=subprocess.PIPE)
                subprocess.run([cli, "verify", workspace / "Runtime"], check=True, stdout=subprocess.PIPE)
            if example:
                example.mkdir(parents=True)
                shutil.copy2(workspace / "Lift.rigproj", example)
                shutil.copy2(workspace / "Playback" / "animation.gif", example / "Lift.gif")
                shutil.copy2(directory / "review_animation.png", example / "Lift-review.png")
            print(f"{'Codex' if codex else 'MCP'} passed with {len(names)} tools, two PNG reviews, save, reopen, GIF and runtime verification")
        finally:
            watchdog.cancel()
            client.stdin.close()
            try:
                client.wait(timeout=5)
            except subprocess.TimeoutExpired:
                client.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--codex", help="Path to a Codex CLI with app-server and mcpServer/tool/call support")
    parser.add_argument("--example", type=Path, help="Keep the project, contact sheet and animation in a NEW directory")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="luma-codex-") as temp:
        check(args.server.resolve(strict=True), args.codex, Path(temp), args.example)
