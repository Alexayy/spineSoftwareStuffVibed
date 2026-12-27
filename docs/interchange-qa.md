# Validate a local skeleton export corpus

Run this from the repository root with Python 3.9 or newer and a built `luma-cli`. The script uses only the Python standard library and the local executable. It sends no data over the network. Only use exported assets you have permission to process.

## Run the synthetic checks

```sh
cargo build --locked --offline -p luma-automation --bin luma-cli
python3 scripts/check-interchange.py --self-test
```

The self-test creates three equivalent two-bone rigs in a temporary directory and renders the texture using Luma's bundled demo. The 3.8.24 case uses a sibling PNG, 4.1.9 uses an images directory and 4.2.1 uses a text atlas. Each contains a rotation animation. The test compares setup and six-frame contact sheet hashes across all three versions. It also removes a required texture to check that dry-run conversion fails. The expected report has `passed` equal to 3, `failed` equal to 0 and `missing_texture_rejected` true.

The extracted Windows and Linux archives include the same script and CLI. From the folder containing the executables, run `python scripts/check-interchange.py --self-test`. The script detects the packaged CLI. Skip the Cargo build in that case.

## Supply production assets

Prepare a dedicated local directory. Each lowercase `.json` file anywhere below it becomes a test case, including malformed and unsupported exports. Keep unrelated JSON, private project files, generated outputs and reports elsewhere. The scanner rejects links, reparse points and special files. Use a separate subdirectory for each character, choosing one layout per case.

| Example paths relative to the corpus | Texture lookup |
| --- | --- |
| `fox/fox.json`, `fox/tail.png` | PNG files next to the skeleton |
| `owl/owl.json`, `owl/images/wing.png` | PNG files in a sibling `images` directory |
| `kite/kite.json`, `kite/kite.atlas`, `kite/page.png` | Text atlas with the skeleton's filename stem and sibling PNG pages |

A matching atlas and an images directory in the same case are ambiguous. Separate them into two cases when checking both. The converter supports [specific exported JSON features](formats.md#importing-public-runtime-exports). A matching version alone does not guarantee that every timeline or attachment is supported.

To run without retaining output, supply a path explicitly. Replace the sample locations with local paths.

```sh
python3 scripts/check-interchange.py --corpus "/data/luma-skeleton-corpus"
```

To review a build, supply a fresh output directory outside the corpus. Its parent must already exist.

```sh
python3 scripts/check-interchange.py --cli target/debug/luma-cli \
  --corpus "/data/luma-skeleton-corpus" --output "/data/luma-review-01"
```

On Windows, point the script at the portable CLI executable.

```powershell
py -3 scripts/check-interchange.py --cli "C:\Luma\luma-cli.exe" --corpus "D:\Art\Exports" --output "D:\QA\Review01"
```

The script compares dry-run and saved conversion reports, reopens and validates each project, checks entity counts, exports a runtime package and verifies its JSON and binary versions agree. It renders a setup frame and a six-frame contact sheet for every clip using the base skin. With `--output`, each numbered case directory contains the project, runtime package and review images where those steps completed. The top-level `report.json` maps original relative paths to output directories and records warnings, counts, clip durations, PNG hashes and any failed stage. The default timeout is 120 seconds per command. Adjust it with `--timeout` for large assets.

Inspect the conversion warnings and compare the images with the source artwork, especially attachment registration, clipping, slot order, deformations and poses near contacts. The checks establish consistency for these samples. They cannot establish visual equivalence at every time or in every skin.

## Repeat in private CI

After reviewing a successful report, keep it as a local reference. The following invocation checks the same corpus against it, including case additions and removals, warnings, counts, clip metadata and image bytes. Use the same build target and encoder versions for reproducible hashes.

```sh
python3 scripts/check-interchange.py --corpus "/data/luma-skeleton-corpus" \
  --baseline "/data/luma-review-01/report.json" --output "/data/luma-review-02"
```

Exit status 0 means all cases passed. Status 1 means at least one case failed, with individual failures in the JSON report. Status 2 indicates a configuration, I/O or self-test error. The script prints the report to standard output. Keep logs and artifacts on an approved private runner because they can contain artwork, animation names, filenames and diagnostics.
