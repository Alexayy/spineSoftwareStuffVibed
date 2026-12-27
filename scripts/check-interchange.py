"""Exercise the real importer, renderer and both runtime readers on local art."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BINARY = "luma-cli.exe" if os.name == "nt" else "luma-cli"
DEFAULT_CLI = ROOT / BINARY
if not DEFAULT_CLI.is_file():
    DEFAULT_CLI = ROOT / "target" / "debug" / BINARY


class CheckFailed(Exception):
    pass


def require(condition, message):
    if not condition:
        raise CheckFailed(message)


def run(config, *args):
    cmd = [str(config.cli), *map(str, args)]
    try:
        result = subprocess.run(
            cmd, capture_output=True, timeout=config.timeout, stdin=subprocess.DEVNULL
        )
    except subprocess.TimeoutExpired as exc:
        raise CheckFailed(f"{args[0]} exceeded {config.timeout}s") from exc
    if result.returncode:
        error = result.stderr.decode("utf-8", errors="replace").strip()
        raise CheckFailed(error[:2048] or f"{args[0]} exited with {result.returncode}")
    return json.loads(result.stdout)


def collect(root):
    """Treat every JSON as an intended test input, including malformed exports."""
    require(root.is_dir(), "Provide an existing directory of skeleton exports")
    files = []

    def on_error(error):
        raise error

    for folder, dirs, names in os.walk(root, onerror=on_error, followlinks=False):
        for name in dirs + names:
            path = Path(folder) / name
            meta = path.lstat()
            require(not stat.S_ISLNK(meta.st_mode) and not (
                getattr(meta, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
            ), f"Links are unsupported in a test corpus: {path.relative_to(root)}")
            require(stat.S_ISDIR(meta.st_mode) or stat.S_ISREG(meta.st_mode),
                    f"Expected an ordinary file or directory: {path.relative_to(root)}")
            if stat.S_ISREG(meta.st_mode) and path.suffix == ".json":
                files.append(path)
    require(files, "No lowercase .json skeleton exports found in the supplied corpus")
    return sorted(files)


def texture_args(source):
    atlas = source.with_suffix(".atlas")
    images = source.parent / "images"
    require(not (atlas.exists() and images.exists()),
            "Ambiguous textures. Keep the matching .atlas or the images directory.")
    if atlas.is_file():
        return "atlas", ["--atlas", atlas]
    if images.is_dir():
        return "images", ["--images", images]
    return "siblings", []


def png_digest(path):
    contents = path.read_bytes()
    require(contents.startswith(b"\x89PNG\r\n\x1a\n") and contents[-8:-4] == b"IEND",
            f"Missing or incomplete PNG {path.name}")
    return hashlib.sha256(contents).hexdigest()


def check(config, source, dest, case):
    dest.mkdir()
    project = dest / "converted.rigproj"
    bundle = dest / "runtime"
    case["stage"] = "textures"
    case["textures"], options = texture_args(source)
    command = ["convert", source, project, *options]
    case["stage"] = "dry-run"
    preview = run(config, *command, "--dry-run")
    require(preview["dry_run"] and not project.exists(), "Dry run wrote a project")
    case["conversion"] = preview["conversion"]
    case["stage"] = "convert"
    created = run(config, *command, "--create")
    require(not created["dry_run"] and created["conversion"] == preview["conversion"],
            "Saved conversion report differs from dry run")
    case["stage"] = "validate"
    validated = run(config, "validate", project)
    require(validated["valid"] and validated["revision"] == 0, "Invalid imported revision")
    model = run(config, "inspect", project)["project"]
    require(len(model["rigs"]) == 1 and validated["document_id"] == model["id"],
            "Reloaded project identity or rig count changed")
    rig = model["rigs"][0]
    for field in ("bones", "attachments", "slots", "clips"):
        require(len(rig[field]) == case["conversion"][field], f"Reloaded {field} count differs")
    require(len(model["assets"]) == case["conversion"]["assets"], "Reloaded asset count differs")
    case["stage"] = "export"
    require(run(config, "export", project, bundle)["verified"], "Runtime export failed")
    case["stage"] = "verify"
    verification = run(config, "verify", bundle)
    require(verification["valid"] and verification["rigs"] == 1 and
            verification["assets"] == len(model["assets"]), "Runtime verification failed")
    case["runtime"] = verification
    case["stage"] = "setup"
    setup = dest / "setup.png"
    run(config, "render", project, setup, "--setup", "--size", 256)
    case["setup_sha256"] = png_digest(setup)
    case["clips"] = []
    for number, clip in enumerate(rig["clips"], 1):
        case["stage"] = f"sheet {number}"
        sheet = dest / f"clip-{number:04}.png"
        run(config, "sheet", project, sheet, "--clip", clip["id"], "--size", 160, "--frames", 6)
        case["clips"].append(dict(name=clip["name"], ticks=clip["duration"],
                                  sheet=sheet.name, sha256=png_digest(sheet)))
    if config.baseline is not None:
        case["stage"] = "baseline"
        expected = config.baseline.get(case["source"])
        require(expected is not None, "Missing case in reference report")
        fields = ("textures", "conversion", "runtime", "setup_sha256", "clips")
        changed = [key for key in fields if expected.get(key) != case[key]]
        require(not changed, "Changed from baseline: " + ", ".join(changed))
    case["stage"] = "complete"


def evaluate(config, corpus, work, retain=False):
    files = collect(corpus)
    results = []
    for i, source in enumerate(files, 1):
        case = dict(source=source.relative_to(corpus).as_posix(), stage="start")
        dest = work / f"case-{i:04}"
        try:
            check(config, source, dest, case)
        except (CheckFailed, OSError, ValueError, TypeError, KeyError) as exc:
            case["error"] = str(exc).replace(str(corpus), "<corpus>").replace(str(work), "<work>")
        if retain:
            case["directory"] = dest.name
        elif dest.is_dir():
            shutil.rmtree(dest)
        results.append(case)
    if config.baseline is not None:
        missing = set(config.baseline).difference(row["source"] for row in results)
        results.extend(dict(source=path, stage="baseline", error="Source missing from corpus")
                       for path in sorted(missing))
    failed = sum("error" in row for row in results)
    return dict(total=len(results), passed=len(results) - failed, failed=failed, cases=results)


def self_test(config, work):
    """Three original rigs share one texture rendered locally by the editor core."""
    root = work / "cases"
    root.mkdir()
    project = work / "seed.rigproj"
    texture = work / "texture.png"
    run(config, "demo", project)
    run(config, "render", project, texture, "--setup", "--size", 32)
    for version, kind in [("3.8.24", "siblings"), ("4.1.9", "images"), ("4.2.1", "atlas")]:
        case = root / version
        case.mkdir()
        images = case
        if kind == "images":
            images = case / "images"
            images.mkdir()
        if kind == "atlas":
            (case / "dial.atlas").write_text(
                "page.png\nsize: 32,32\nneedle\nbounds: 0,0,32,32\n", encoding="utf-8"
            )
        shutil.copyfile(texture, images / ("page.png" if kind == "atlas" else "needle.png"))
        angle = "angle" if version.startswith("3.") else "value"
        rig = {
            "skeleton": {"spine": version},
            "bones": [{"name": "root"}, {"name": "dial", "parent": "root", "length": 16}],
            "slots": [{"name": "face", "bone": "dial", "attachment": "needle"}],
            "skins": [{"name": "default", "attachments": {
                "face": {"needle": {"width": 32, "height": 32}}
            }}],
            "animations": {"Turn": {"bones": {"dial": {"rotate": [
                {"time": 0, angle: 0}, {"time": 1, angle: 35}
            ]}}}}
        }
        (case / "dial.json").write_text(json.dumps(rig), encoding="utf-8")
    report = evaluate(config, root, work)
    if report["failed"] == 0:
        require(report["total"] == 3 and all(len(c["clips"]) == 1 for c in report["cases"]),
                "Fixture count or animation count changed")
        require(len({c["setup_sha256"] for c in report["cases"]}) == 1,
                "Fixture layouts produced different setup frames")
        require(len({c["clips"][0]["sha256"] for c in report["cases"]}) == 1,
                "Equivalent clip timelines rendered different sheets")
        bad = root / "3.8.24"
        (bad / "needle.png").unlink()
        failure = evaluate(config, bad, work)
        require(failure["failed"] == 1 and failure["cases"][0]["stage"] == "dry-run",
                "Missing artwork did not fail conversion")
        report["missing_texture_rejected"] = True
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--corpus", type=Path, help="Dedicated directory of local JSON exports")
    inputs.add_argument("--self-test", action="store_true", help="Generate three local sample rigs")
    parser.add_argument("--cli", type=Path, default=DEFAULT_CLI, help="Path to the built luma-cli")
    parser.add_argument("--output", type=Path, help="Fresh directory outside the corpus for artifacts")
    parser.add_argument("--timeout", type=int, default=120, help="Seconds per CLI command")
    parser.add_argument("--baseline", type=Path, help="Previously reviewed successful report.json")
    args = parser.parse_args()
    if args.timeout < 1 or (args.self_test and (args.output or args.baseline)):
        parser.error("Use a positive timeout and supply --output or --baseline only with --corpus")
    try:
        args.cli = args.cli.resolve(strict=True)
        require(args.cli.is_file(), "Expected a luma-cli executable")
        if args.self_test:
            with tempfile.TemporaryDirectory(prefix="luma-fixtures-") as temp:
                report = self_test(args, Path(temp))
        else:
            root = args.corpus.resolve(strict=True)
            if args.baseline:
                previous = json.loads(args.baseline.read_text(encoding="utf-8"))
                require(isinstance(previous, dict) and previous.get("failed") == 0 and
                        isinstance(previous.get("cases"), list) and previous["cases"],
                        "Expected a successful reference report with cases")
                require(all(isinstance(row, dict) and isinstance(row.get("source"), str)
                            and row.get("stage") == "complete" for row in previous["cases"]),
                        "Invalid reference case")
                args.baseline = {row["source"]: row for row in previous["cases"]}
                require(len(args.baseline) == len(previous["cases"]), "Repeated reference case")
            if args.output:
                dest = args.output.resolve()
                require(dest != root and root not in dest.parents,
                        "Choose a new output directory outside the source corpus")
                dest.mkdir()
                report = evaluate(args, root, dest, retain=True)
                (dest / "report.json").write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
            else:
                with tempfile.TemporaryDirectory(prefix="luma-interchange-") as temp:
                    report = evaluate(args, root, Path(temp))
    except (CheckFailed, OSError, ValueError) as exc:
        print(f"Interchange check failed: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(report, indent=2))
    return int(report["failed"] > 0)


if __name__ == "__main__":
    sys.exit(main())
