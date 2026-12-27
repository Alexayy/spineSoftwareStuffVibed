#!/usr/bin/env python3
"""Exercise MCP against an isolated, real GTK editor window on a test display."""
import json
import os
from pathlib import Path
import threading
import subprocess
import sys
import tempfile
import time
import uuid


def check(child):
    index = 0

    def request(method, params, notification=False):
        nonlocal index
        packet = dict(jsonrpc="2.0", method=method, params=params)
        if not notification:
            index += 1
            packet["id"] = index
        child.stdin.write(json.dumps(packet) + "\n")
        child.stdin.flush()
        if notification:
            return
        watchdog = threading.Timer(20, child.kill)
        watchdog.start()
        try:
            line = child.stdout.readline()
        finally:
            watchdog.cancel()
        if not line:
            raise RuntimeError(f"Editor disconnected during {method}")
        reply = json.loads(line)
        assert reply["id"] == index and "result" in reply, reply
        return reply["result"]

    def tool(name, args=None, error=None):
        result = request("tools/call", dict(name=name, arguments=args or {}))
        body = result["structuredContent"]
        if error:
            assert result["isError"] and body["code"] == error, body
        else:
            assert not result["isError"], body
        return body

    info = request("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                     clientInfo=dict(name="native-check", version="1")))
    assert info["protocolVersion"] == "2025-11-25"
    request("notifications/initialized", {}, notification=True)
    tools = {entry["name"] for entry in request("tools/list", {})["tools"]}
    assert {"get_project", "apply_commands", "undo", "redo"} <= tools
    assert not {"open_project", "save_project", "export_runtime", "import_audio"} & tools
    skills = tool("get_capabilities")["skills"]
    assert set(skills) == {"luma-rigging", "luma-animator", "luma-publish", "luma-texture-cleanup"}
    for name in skills:
        guide = tool("get_capabilities", dict(skill=name))["skill"]
        assert guide["uri"] == f"luma://skills/{name}"
        assert request("resources/read", dict(uri=guide["uri"]))["contents"][0]["text"] == guide["text"]
    doc = tool("get_project")
    guard = dict(document_id=doc["document_id"], expected_revision=0)
    rig = doc["rigs"][0]
    bone = dict(id=str(uuid.uuid4()), name="Live control", parent=rig["root"], length=75)
    batch = dict(**guard, commands=[dict(type="add_bone", rig=rig["id"], bone=bone)])
    draft = tool("apply_commands", dict(**batch, dry_run=True))
    assert draft["rigs"][0]["bones"] == rig["bones"] + 1
    assert tool("get_project")["revision"] == 0
    assert tool("apply_commands", batch)["revision"] == 1
    tool("apply_commands", batch, error="REVISION_CONFLICT")
    assert tool("undo", dict(guard, expected_revision=1))["rigs"][0]["bones"] == rig["bones"]
    assert tool("redo", dict(guard, expected_revision=2))["revision"] == 3
    items = tool("get_project", {"section": "bones"})["bones"]["items"]
    assert any(b["id"] == bone["id"] and b["name"] == bone["name"] for b in items)
    assert tool("get_history")["undo_total"] == 1
    # Create a clip by bone name, then tell the actual editor to show it.
    lift = tool("draft_animation", dict(name="Live Lift", duration=24, fps=24,
                keys=[dict(at=0, bone="Live control", y=0),
                      dict(at=12, bone="Live control", y=20)]))
    result = tool("commit_draft", lift["commit"])
    assert result["revision"] == 4
    show = dict(document_id=doc["document_id"], expected_revision=4,
                clip="Live Lift", fps=24, at=12)
    assert tool("show_animation", show)["view"]["tick"] == doc["ticks_per_second"] // 2
    tool("show_animation", dict(show, expected_revision=3), error="REVISION_CONFLICT")
    assert tool("show_animation", dict(show, at=0, play=True))["view"]["play"]
    assert tool("get_project")["revision"] == 4
    assert tool("get_history")["undo_total"] == 2
    child.stdin.close()
    time.sleep(.4)
    assert child.poll() is None, "EOF must not discard the editor"
    print(f"Live studio passed with {len(tools)} tools, revision 4, two undo entries and live playback.", flush=True)
    return bone["id"]


def check_recovery(process, cli, original, before, control):
    # Leave the actual autosave interval intact. Kill only the test process
    # after it publishes recovery metadata in the disposable data directory.
    recovery = original.parent / "luma-studio" / "recovery"
    deadline = time.monotonic() + 150
    print("Waiting for the default two-minute autosave.", flush=True)
    while time.monotonic() < deadline:
        assert process.poll() is None
        info = next(recovery.glob("*/info.json"), None)
        if info and json.loads(info.read_text())["revision"] == 4:
            break
        time.sleep(.1)
    else:
        raise TimeoutError("No automatic snapshot of revision 4")
    process.kill()
    process.wait(timeout=5)
    assert original.read_bytes() == before
    path = info.parent / "snapshot.rigproj"
    doc = json.loads(subprocess.check_output([cli, "inspect", path]))
    assert doc["revision"] == 4
    assert any(b["id"] == control for b in doc["project"]["rigs"][0]["bones"])
    print("Recovery passed after process termination. Source unchanged and revision 4 reopened.", flush=True)


if __name__ == "__main__":
    exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/luma-studio").resolve()
    with tempfile.TemporaryDirectory(prefix="luma-live-") as home:
        env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=home, XDG_CACHE_HOME=home,
                   XDG_DATA_HOME=home, GSETTINGS_BACKEND="memory", LUMA_RENDERER="cpu")
        display = (int(env["WAYLAND_SOCKET"]),) if "WAYLAND_SOCKET" in env else ()
        crash_check = "--check-recovery" in sys.argv[2:]
        project = Path(home) / "manual.rigproj"
        cli = exe.with_name("luma-cli" + exe.suffix)
        if crash_check:
            subprocess.run([cli, "demo", project], check=True, stdout=subprocess.DEVNULL)
            before = project.read_bytes()
        process = subprocess.Popen([exe, project if crash_check else "--new", "--live-stdio"], env=env, pass_fds=display,
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        try:
            control = check(process)
            if crash_check:
                check_recovery(process, cli, project, before, control)
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
