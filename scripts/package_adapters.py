"""Stage the same runtime adapters for every desktop distribution."""
from pathlib import Path
import shutil

SOURCE = Path(__file__).resolve().parents[1] / "adapters"


def stage(base, library, version):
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
