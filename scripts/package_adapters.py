"""Stage public examples, runtime adapters and opt-in agent skills for every desktop distribution."""
import argparse
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "adapters"
SKILLS = ("luma-rigging", "luma-animator", "luma-publish", "luma-texture-cleanup",
          "optional/sts2-animation", "optional/sts2-godot-integration")
PRINCIPLES = (
    "Squash and Stretch", "Anticipation", "Staging", "Straight Ahead Action and Pose to Pose",
    "Follow Through and Overlapping Action", "Slow In and Slow Out", "Arcs", "Secondary Action",
    "Timing", "Exaggeration", "Solid Drawing", "Appeal",
)
SKILL_FILES = [Path("skills/README.md")] + [
    Path("skills") / name / file
    for name in SKILLS for file in ("SKILL.md", "agents/openai.yaml")
]


def check_skills(base):
    """Check the extracted files without relying on the source checkout."""
    actual = {path.relative_to(base) for path in (base / "skills").rglob("*") if path.is_file()}
    changed = actual.symmetric_difference(SKILL_FILES)
    if changed:
        raise RuntimeError(f"Missing or unexpected skill files: {sorted(map(str, changed))}")
    for path in SKILL_FILES:
        text = (base / path).read_text(encoding="utf-8")
        if not text.strip():
            raise RuntimeError(f"Empty skill file: {path}")
        if path.name == "SKILL.md":
            if f"name: {path.parent.name}" not in text.splitlines() or "[TODO" in text:
                raise RuntimeError(f"Invalid skill name or unfinished content in {path}")
            missing = [p for p in PRINCIPLES if p not in text]
            if missing:
                raise RuntimeError(f"Missing animation principles in {path}: {missing}")


def stage(base, library, version):
    # Ship only the published files. Leave activation to the receiving project.
    for path in SKILL_FILES:
        (base / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / path, base / path)
    check_skills(base)

    # Never discover projects recursively. A checkout can contain private work.
    examples = base / ("Examples" if library.suffix == ".dll" else "examples")
    for example in ("README.md", "Lift.rigproj", "Lift.gif", "EmberMage/README.md",
                    "EmberMage/EmberMage.rigproj", "EmberMage/source/Mage.png",
                    "EmberMage/source/mask-plan.json"):
        (examples / example).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / "examples" / example, examples / example)

    root = base / "adapters"
    for name, suffixes in (("godot", {".gd", ".godot", ".tscn"}),
                           ("unity", {".cs", ".shader"})):
        dest = root / name
        dest.mkdir(parents=True, exist_ok=True)
        for src in (SOURCE / name).iterdir():
            if src.is_file() and src.suffix in suffixes:
                shutil.copy2(src, dest / src.name)
    (root / "VERSION").write_text(version + "\n", encoding="ascii")
    shutil.copy2(SOURCE / "luma_bridge.h", root)
    shutil.copy2(SOURCE / "godot/luma.gdextension.in", root / "godot/luma.gdextension")
    dll = root / "godot" / library.name
    shutil.copy2(library, dll)
    return dll


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-skills", type=Path, required=True, help="Extracted desktop archive")
    check_skills(parser.parse_args().check_skills)
