# Import reliability checks

[The import suite](../crates/io/tests/import_fuzz.rs) runs as part of normal Cargo testing. It generates 512 numbered cases per test, 3,072 attempts total. The inputs come from small, original fixtures. Each attempt passes fewer than 4 KiB to the public byte importer. Texture and page requests go to in-memory callbacks that check sibling filenames and serve only the fixture art. The harness opens no project, starts no external codec, and writes no user files.

Run the default sweep with per-format totals.

```sh
cargo test --offline --locked -p luma-io --test import_fuzz -- --nocapture
```

Increase the number per test for a longer run. The limit is 1,000,000 per test.

```sh
LUMA_IMPORT_CASES=100000 cargo test --offline --locked -p luma-io --test import_fuzz -- --nocapture
```

## Reproduce a failure

The harness reports the test name and zero-based case number when a decoder panics or an invariant fails. For example, this command reconstructs one skeleton, including its expected deformed positions, without running earlier cases.

```sh
LUMA_IMPORT_CASE=72 cargo test --offline --locked -p luma-io --test import_fuzz skeleton_json -- --exact --nocapture
```

Use the failing commit and lockfile. Each case starts a fresh xorshift64 generator seeded by the case index. Case zero is a valid control. A single-case selection overrides the sweep length. Fresh project and asset IDs do not enter the generated inputs or expected properties. The sweep counts attempts, including repeated inputs. A valid change to a name, color or coordinate can succeed. Rejected cases must return a nonempty diagnostic.

## What the checks cover

The shared byte mutations truncate, flip bits, replace bytes, overwrite runs, remove or duplicate slices and insert boundary numbers, path components and invalid UTF-8. Structured variations also keep outer headers valid to reach deeper decoder paths.

| Test | Additional variations and checks |
|---|---|
| `layered_psd` | Changes record bytes and plane payloads in [two synthetic layers](../crates/io/tests/support/psd.rs) using raw, PackBits, ZIP and ZIP prediction. Checks decoded asset validity, layer counts, registration, opacity and aggregate pixel limits |
| `skeleton_json` | Mutates typed fields including influence counts, bone references, triangle indices, timelines and sparse deforms. Samples accepted clips at the start, midpoint and endpoint. For valid variations, compares the linked mesh's second vertex against a direct calculation using the source angles and sparse displacement |
| `modern_skeleton_json` | Mutates 4.x bone rotation, split color and alpha timelines, draw order and attachment deformation. Valid controls check multi-turn angles, world positions, and every color component against analytic samples. |
| `text_atlas` | Generates non-square crops, four rotations, trim offsets and extreme coordinates. Projects each source texel into the restored canvas and checks RGBA and untouched transparent area |
| `png_image` | Recomputes the IHDR checksum after changing the declared width. Zero and over-limit widths must fail. Validates dimensions and pixel buffers on success |
| `jpeg_image` | Changes bytes past the signature, including tables and scan data. Checks successful images against dimension and buffer limits |

See [archive and save regression tests](../crates/io/src/regression.rs), [PSD truncation checks](../crates/io/tests/layers.rs) and [interchange examples](../crates/io/tests/interchange.rs) for complementary tests with specific expected outcomes.

The suite bounds the number and input size of test cases. Decoder resource limits still apply. It does not enforce per-case CPU or RSS quotas, provide coverage-guided fuzzing or establish compatibility with external production assets.

## Local verification

The unoptimized Rust 1.100.0 test build on x86-64 Linux finished the standard sweep in 0.13 seconds and the extended sweep in 25.45 seconds, excluding compilation. Both ran the six tests in parallel under the default Cargo test runner. The following counts are from the extended sweep. No case panicked or failed a property.

| Format | Accepted and checked | Rejected with a diagnostic |
|---|---:|---:|
| PSD | 49,512 | 50,488 |
| Legacy skeleton JSON | 36,047 | 63,953 |
| Modern skeleton JSON | 34,673 | 65,327 |
| Text atlas | 35,369 | 64,631 |
| PNG | 20,284 | 79,716 |
| JPEG | 69,304 | 30,696 |
| **Total** | **245,189** | **354,811** |

The single-case command above also passed. Timings describe this run only. Decoder tolerance for damaged metadata can change between library releases. The suite checks the output properties independently of these counts.
