"""Build a fresh mixed-mode fixture and exercise the real Godot scene tree."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid

ADAPTER = Path(__file__).resolve().parent
ROOT = ADAPTER.parents[1]


def run(*args, env=None, capture=False):
    result = subprocess.run(
        args, cwd=ROOT, env=env, timeout=180, check=True,
        stdout=subprocess.PIPE if capture else None,
    )
    if capture:
        return json.loads(result.stdout)


def fixture(rig):
    def uid():
        return str(uuid.uuid4())

    edits = []

    def edit(kind, **fields):
        edits.append(dict(type=kind, rig=rig["id"], **fields))

    for slot, blend in zip(rig["slots"], ("add", "multiply", "screen")):
        slot["blend"] = blend
        slot["dark"] = [0.25, 0.5, 0.75, 1]
        edit("put_slot", slot=slot)
    hit = [[-20, -30], [20, -30], [20, 30], [-20, 30]]
    mask = [[-75, -80], [75, -80], [75, 0], [55, 0], [55, 100], [-75, 100]]
    extra = []
    for kind, points in (("hit", hit), ("clip", mask)):
        attachment, slot = uid(), uid()
        name = "Adapter " + kind
        edit("put_slot", slot=dict(
            id=slot, name=name, bone=rig["bones"][0]["id"],
            attachment=attachment, color=[1, 1, 1, 1], blend="normal",
        ))
        edit("put_attachment", attachment=dict(
            id=attachment, name=name, slot=slot, shape=dict(kind=kind, points=points),
        ))
        if kind == "hit":
            # The alternate appearance changes gameplay and bone membership,
            # not only artwork. Old v1 readers still see the base sample.
            skin = rig["skins"][0]
            alternate, optional = uid(), uid()
            skin["mappings"][attachment] = alternate
            skin["bones"] = [optional]
            edit("add_bone", bone=dict(id=optional, name="Optional", length=12,
                                       parent=rig["bones"][0]["id"]))
            edit("put_attachment", attachment=dict(
                id=alternate, name="Offset hitbox", slot=slot,
                shape=dict(kind="hit", points=[[x + 60, y] for x, y in hit]),
            ))
            edit("put_skin", skin=skin)
            edit("put_skin", skin=dict(id=uid(), name="Echo", mappings={attachment: alternate}))
        extra.append(slot)
    edit("draw_order", order=extra + [s["id"] for s in rig["slots"]])
    return edits


def main():
    with tempfile.TemporaryDirectory(prefix="luma-godot-") as directory:
        tmp = Path(directory)
        engine = shutil.which("godot")
        if not engine:
            raise SystemExit("Put the Godot 4 executable on PATH as godot")
        env = os.environ.copy()
        for key in ("XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR", "HOME"):
            sub = tmp / key
            sub.mkdir(mode=0o700)
            env[key] = str(sub)
        adapter = tmp / "adapter"
        shutil.copytree(ADAPTER, adapter, ignore=shutil.ignore_patterns(".godot", "*.uid"))
        cargo = ("cargo", "run", "--quiet", "--offline", "--locked")
        cli = (*cargo, "-p", "luma-automation", "--bin", "luma-cli", "--")
        demo = tmp / "test.rigproj"
        run(*cli, "demo", demo, capture=True)
        model = run(*cli, "inspect", demo, capture=True)
        commands = tmp / "commands.json"
        commands.write_text(json.dumps(fixture(model["project"]["rigs"][0])), encoding="utf-8")
        run(*cli, "apply", demo, commands, "--overwrite", capture=True)
        package = tmp / "package"
        run(*cli, "export", demo, package, capture=True)
        # A second, unbaked build adds a real two-bone IK chain to the arm.
        rig = model["project"]["rigs"][0]
        bones = {b["name"]: b["id"] for b in rig["bones"]}
        target = str(uuid.uuid4())
        commands.write_text(json.dumps([
            dict(type="add_bone", rig=rig["id"], bone=dict(
                id=target, name="Hand goal", parent=bones["Root"], length=0,
                rest=dict(x=-35, y=12))),
            dict(type="put_constraint", rig=rig["id"], constraint=dict(
                id=str(uuid.uuid4()), name="Reach", mix=1,
                solver=dict(kind="ik", bone=bones["arm left"], child=bones["forearm left"],
                            target=target, bend_positive=True))),
        ]), encoding="utf-8")
        live = tmp / "unbaked"
        run(*cli, "apply", demo, commands, "--overwrite", capture=True)
        run(*cli, "export", demo, live, capture=True)
        run("cargo", "build", "--locked", "--offline", "-p", "luma-bridge")
        meta = run("cargo", "metadata", "--offline", "--locked", "--format-version", "1",
                   "--no-deps", capture=True)
        library = {"win32": "luma_bridge.dll", "darwin": "libluma_bridge.dylib"}.get(
            sys.platform, "libluma_bridge.so")
        shutil.copy2(Path(meta["target_directory"]) / "debug" / library, adapter)
        shutil.copy2(adapter / "luma.gdextension.in", adapter / "luma.gdextension")
        run(engine, "--headless", "--path", adapter, "--script", "res://live_test.gd",
            "--", live, env=env)
        compile_stream = (*cargo, "-p", "luma-runtime", "--example", "godot", "--")
        fixed, legacy, selected, broken = [tmp / name for name in ("fixed", "legacy", "selected", "broken")]
        for dest in (fixed, legacy, selected, broken):
            shutil.copytree(package, dest)
        rig = model["project"]["rigs"][0]
        stream = "playback.rigpose.json"
        rejected = subprocess.run(
            (*compile_stream, package, "--skin", "No such skin"), cwd=ROOT,
            capture_output=True, timeout=180,
        )
        assert rejected.returncode != 0 and b"Unknown skin" in rejected.stderr
        assert not (package / stream).exists()
        run(*compile_stream, package)
        original = (package / stream).read_bytes()
        rejected = subprocess.run(
            (*compile_stream, package, "--base-only", "--clip", "Idle"), cwd=ROOT,
            capture_output=True, timeout=180,
        )
        assert rejected.returncode != 0 and (package / stream).read_bytes() == original
        assert not list(package.glob(".luma-*.tmp"))
        run(*compile_stream, fixed, "12", rig["id"], rig["skins"][0]["id"], "--clip", "Walk")
        run(*compile_stream, selected, "--skin", "Lagoon", "--clip", "Idle", "--clip", "Walk")
        run(*compile_stream, legacy, "--base-only", "--clip", "Walk")
        old = json.loads((legacy / stream).read_bytes())
        assert "skins" not in old
        old.pop("bones")
        for clip in old["clips"]:
            clip.pop("id")
            for sample in clip["samples"]:
                for field in ("hits", "transforms", "inactive"):
                    sample.pop(field, None)
        (legacy / stream).write_text(json.dumps(old), encoding="utf-8")
        invalid = json.loads((selected / stream).read_bytes())
        invalid["skins"][0]["clips"][0]["samples"][1]["tick"] += 1
        (broken / stream).write_text(json.dumps(invalid), encoding="utf-8")
        for script in ("smoke.gd", "acceptance.gd"):
            run(engine, "--headless", "--path", adapter, "--script", f"res://{script}",
                "--", package, env=env)
        run(engine, "--headless", "--path", adapter, "--script", "res://skins.gd",
            "--", package, fixed, selected, legacy, broken, env=env)
        run(engine, "--headless", "--path", adapter, "--quit-after", "3", "--", selected, env=env)


if __name__ == "__main__":
    main()
