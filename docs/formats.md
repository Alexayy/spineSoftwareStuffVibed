# Luma data formats

The editor version, saved document revision and format version are separate numbers. Time uses 120,000 integer ticks per second. IDs are UUIDs. A file from an unsupported reader version is rejected. Data files never contain executable scripts. The checksums below detect accidental corruption. They do not authenticate a file's author.

## Project

A `.rigproj` is a bounded, canonical ZIP32 archive. Use the [project reader and writer](../crates/io/src/lib.rs) to edit it. [The archive reader](../crates/io/src/archive.rs) accepts only the stored entries and headers this writer produces. A generic ZIP tool can inspect the contents. Repacking may produce an unreadable file. Entries are checked in memory without extracting paths onto the filesystem.

| Entry | Meaning |
|---|---|
| `manifest.json` | Format `luma.project`, `schema_version` and `minimum_reader_version` both 2, `ticks_per_second` set to 120000, creator version, project UUID, revision and SHA-256 digests of document and index |
| `document.json` | Editable project with asset metadata, rigs, hierarchy, slots, attachments, skins, constraints, animation tracks, curves and events |
| `assets/index.json` | Object with `images` (ordered asset UUID and PNG SHA-256 pairs) and `stereo_pcm_48000` (PCM digest to stereo frame count) |
| `assets/blobs/<sha256>.png` | Original decoded RGBA pixels encoded as PNG, shared by identical content |
| `assets/blobs/<sha256>.pcm` | Stereo signed 16-bit little-endian samples at 48 kHz, referenced by event sound digest |

Limits include a 336 MiB archive, 32 MiB document JSON, 4,096 assets, 4,096 pixels per side and 64 Mi pixels combined. Original JPEG or PSD source bytes, source file associations, UI selection, camera and undo history are excluded. Use [motion files](motions.md) to share poses, clips and presets independently.

Saving validates a round trip in memory before publishing. The writer takes an advisory directory lock, checks the existing project identity and revision, and retains the previous valid file as `.rigproj.bak` when replacing it. Temporary files are verified before publication. A conflict requires reopening the latest version or saving a separate copy. These checks cover cooperating writers. Disk failure, concurrent replacement by other programs and power loss still need additional fault testing.

### Version migration

The [v1 reader](../crates/io/src/migration.rs) accepts the original image list and implicit 120,000 Hz clock. It supplies defaults for absent optional fields. The [migration test](../crates/io/tests/migration.rs) compares an archived v1 Beacon project to its original rendered frame and verifies repeatable output. Opening a project leaves the source intact. Saving writes v2. Unknown versions, mismatched reader requirements, a different timebase or conflicting sound references fail validation.

```sh
target/release/luma-cli migrate old.rigproj copy.rigproj --dry-run
target/release/luma-cli migrate old.rigproj copy.rigproj --create
```

Both commands require an unused destination and verify a complete round trip before returning a report. Migration preserves IDs and revision. Dry run reports the digest and byte count without creating a file.

### Event audio

The [audio importer](../crates/io/src/audio.rs) passes a WAV, MP3 or OGG byte stream of at most 32 MiB to the corresponding system FFmpeg demuxer. It converts the first sound stream to 48 kHz stereo PCM. Each sound may last up to 60 seconds. The writer limits decoded audio to 96 MiB and shares blobs by digest. The archive holds at most 4,096 combined image and sound blobs. The reader checks the length and digest before rebuilding each cue and its waveform. Reopening a project needs no external audio decoder.

## Artwork

PNG and JPEG inputs must match their extension. The reader converts them to RGBA8. The [layer importer](../crates/io/src/psd.rs) handles version 1 RGB PSD files with 8-bit channels, up to 128 MiB and 1,024 layer records. It supports raw, PackBits, ZIP and ZIP with prediction. Raster layers retain canvas registration and visibility. It flattens the group hierarchy and reports approximations or missing raster data. Review effects, masks, group opacity, adjustments and unsupported blending in the source editor. It does not recreate editable text or vector layers.

## Runtime

Export into a **new directory**. The [packer](../crates/io/src/bundle.rs) writes a temporary bundle and loads it through both [standalone decoders](../crates/runtime/src/lib.rs) before publication. The `luma.bundle` manifest stores version 1 and the SHA-256 digests of the three data files.

| File | Contents |
|---|---|
| `skeleton.rig.json` | Human-readable skeletons, timebase, source UUID, name and version |
| `skeleton.rigbin` | Magic bytes `LUMARIG` and 0x01, little-endian 32-bit uncompressed length, 32-byte SHA-256 digest, zlib-compressed compact JSON |
| `textures.rigatlas.json` | Page filenames, dimensions, digests, asset names and IDs, packed rectangles, trim offsets, original dimensions and clockwise rotation |
| `page-0000.png` and following pages | Straight-alpha sRGB atlas textures using nearest sampling |
| `<sha256>.pcm` | Optional event PCM at the root of a bundle published with sound. Both loaders check the frame count and SHA-256 digest |

Runtime data keeps its own v1 version. By default sound events contain metadata and empty sample buffers. Set the profile's `audio` flag for sample data. The host chooses whether to play each cue. Earlier runtime readers may reject new attachment or channel variants.

The packer trims clear black padding, keeps hidden RGB values, shares identical texture content and extrudes borders. A very large texture may fit import limits but exceed the atlas limit with padding. The current Rust loader reconstructs the original RGBA buffers. The [Godot example](../crates/runtime/examples/godot.rs) adds a separate `playback.rigpose.json` stream for one chosen rig and skin. This is sampled mesh playback, distinct from a single editable `.rigpose` snapshot.

## Export profiles and batches

**Publish** opens the desktop profile editor. [The shared reader](../crates/io/src/profile.rs) accepts a UTF-8 `.rigexport.json` file up to 32 KiB with `format` set to `luma.export`, `version` set to 1 and a nonempty `name`. Unknown fields and versions fail validation. Profiles carry settings only. Each invocation supplies a fresh destination. Both runtime and media directories include the applied `profile.rigexport.json`.

| Fields | Meaning |
|---|---|
| `media` | Null selects the runtime package. Other values appear in the media table |
| `audio` | Defaults to false. Enable for runtime sidecars or an AVI or MOV stereo mix. Other media reject this option |
| `rig`, `clip`, `skin` | UUIDs or null. Media defaults to first rig, first clip and base skin. A runtime profile keeps all unfiltered items and requires a rig to filter clips or skins. It retains clips referenced by driver and slider constraints and art referenced by rig attachments |
| `size`, `frames`, `start_tick`, `end_tick`, `include_last` | Square side in pixels, sample count, first tick, final tick or null for clip end, and endpoint behavior |
| `background`, `supersample` | Null for transparent or four straight RGBA bytes. The renderer accepts 1×, 2× or 4× sampling per axis and downsamples in premultiplied color before compositing |
| `loops`, `jpeg_quality` | GIF and APNG total plays, 0 for continuous, up to 65,535. JPEG quality from 1 through 100, default 95 |
| `page_size`, `padding`, `extrusion` | For runtime and packed frames, use null for automatic page sizing or a side from 3 through 4096 pixels. Padding from 0 through 32 must fit. The edge extrusion cannot exceed padding. Both default to 1 |
| `trim`, `rotate`, `aliases` | Enable removal of clear black borders, quarter turns and sharing identical images. All default to true |

The editor can load profiles pinned to the current selection. Clear the selection checkboxes to reuse a preset across different projects. The CLI batch command processes 1 to 64 saved projects in input order. Each output has a directory such as `project-0000`. The `luma.batch` version 1 manifest `batch.json` records project name, UUID, input SHA-256, revision and output directory. An error or cancellation before publication discards the staged batch.

## Media

The [image exporter](../crates/io/src/media.rs) uses one camera fitted to the union of sampled bounds. Sample `i` uses `start + floor((end - start) * i / steps)`. Normally `steps` equals the frame count, excluding a duplicate loop endpoint. With `include_last`, it equals the frame count minus one. The last frame then receives a full extra exposure. A zero-length range uses 30 fps. The `frames.json` manifest records sample ticks, camera and rational seconds per frame. For MOV or AVI with audio enabled, the mixer rounds each cue start to the nearest sample, includes tails overlapping the start of a trim and clips the mix to the video duration. Cues on the end tick start only if that frame is included. Per-event gain and balance apply before summing and clamping to signed 16-bit PCM. The mixed track is limited to 120 seconds and a bounded total of overlapping samples. [Audio tests](../crates/io/tests/audio.rs) compare extracted samples after encoding both containers.

| Media | Files and limitations |
|---|---|
| `png`, `jpeg` | One numbered file per frame. PNG preserves transparency. JPEG fills remaining transparency with black |
| `sheet` | Regular grid in `sheet.png` with cell rectangles |
| `packed` | Variable rectangles on PNG pages with a `textures.rigatlas.json` index. Each frame must reconstruct exactly before publication |
| `gif` | `animation.gif` uses palette quantization, an alpha threshold of 128 and cumulative rounding to centiseconds. Each delay must fit 1 through 65,535 centiseconds |
| `apng` | `animation.png` stores full RGBA frames. The reduced delay numerator and denominator must each fit 16 bits |
| `psd` | `frames.psd` stores one full-size raster layer per sample with index and tick. The first frame is visible and supplies the merged preview. Other layers are hidden. This RGB8 PSD v1 writer is limited to 128 MiB and omits the authoring rig and timeline |
| `mov`, `avi` | `animation.mov` or `animation.avi` requires the optional system program `/usr/bin/ffmpeg` with PNG encoding and the corresponding muxer. Luma pipes RGBA to a fixed lossless PNG codec at 1/60 through 240 fps with 32-bit rational timing. Player codec and alpha support vary |

The shared exporter accepts up to 1,024 frames with sides up to 4,096 pixels. Supersampled raster limits are 64 Mi pixels per frame and 256 Mi pixels in total. Sheets and packed frame atlases have a 64 Mi pixel limit. See [automation](automation.md) for tighter MCP limits and command examples. The [pipeline tests](../crates/io/tests/pipeline.rs) cover media decoding, timing, profile reuse, filtering, cancellation and failures. The video round trip runs when the system tools are present.

## Importing public runtime exports

Use artwork and data you have permission to convert. The [JSON adapter](../crates/io/src/interchange.rs) targets a subset of the public [Spine JSON export format](https://en.esotericsoftware.com/spine-json-format). It reads numeric patch versions of `3.8.x`, `4.1.x` and `4.2.x` from `skeleton.spine`, with an 8 MiB input limit. A recognized version still has to pass the feature checks below. The conversion report flags patches outside the synthetic fixture set. It creates a fresh project with new IDs. It cannot open private editor projects, read vendor binary exports or write vendor data. Tests use original synthetic examples. See [local corpus checks](interchange-qa.md) to test your own exports and compare render hashes. External production fidelity remains unverified.

Choose **Publish → Import exported skeleton JSON…** for adjacent PNG textures. Review the conversion report before opening the copy in a new window. Save it as a new `.rigproj`. Texture names must be individual filenames without directory components. The adapter adds `.png` if absent. Embedded image and audio directory hints never control file access. CLI conversion also accepts an explicit image directory or a text atlas.

### JSON versions and limits

The shared geometry reader checks counts before expanding weights and sparse keys. Aggregate limits include 200,000 tracks and 2,000,000 expanded keys. The newer timeline reader handles one-axis translation, shear and scale, multi-turn rotation with `value`, `drawOrder`, linked mesh `timelines`, attachment deformation maps and per-component absolute time/value Bézier handles. It rejects ambiguous collisions, unsupported fields and curves with an excursion between equal endpoint values. Add an intermediate key for those excursions.

The 4.x reader handles `rgb`, `rgba`, `alpha`, `rgb2` and `rgba2`. Split RGB and alpha timelines must have matching key times after rounding. A partial color track fills untouched components from setup, so applying it over a lower animation layer can replace that layer’s tint. A transform constraint needs equal X/Y mixes within translation and scale. Use linear or stepped 4.x constraint keys. Files with unsupported solver or attachment types fail conversion.

### Shared setup and 3.8 motion

The importer treats positions as local art pixels, angles as degrees and positive Y as up. It stores coordinates as double precision numbers and rounds seconds to the nearest of 120,000 ticks per second. Clip duration ends at the last key or event. Duplicate JSON keys, unknown fields, dangling references, ambiguous times after rounding and unsupported versions stop conversion. The conversion report records assumptions and omitted data.

| Data | Converted | Limits and losses |
|---|---|---|
| Skeleton and slots | Parent-first bones, normal or translation-only inheritance, setup transforms, slot order, four blend modes, light and dark tint | Source display colors, directories, editor metadata and history are omitted. Dark RGB has full strength. The alpha component of a dark RGBA key sets its strength |
| Skins | Default and replacement attachments, conditional bones, IK and transform constraints | Conditional members require `skin: true` and membership in at least one non-default skin. The root stays shared. All dependencies must remain active together |
| Attachments | Regions, points, bounding boxes, clipping polygons, meshes and direct links to meshes in the same slot, including links across skins | Linked meshes can share their parent's deforms or use their own with `deform: false`. Nested links, path attachments, sequences and non-white attachment tints are unsupported. Editor hulls and edge annotations are omitted |
| Geometry | Weighted and rigid meshes and polygons, sparse deform tracks | Every influence must agree on a single setup world point and a single world displacement per vertex within 0.00001 art pixels. Independent offsets fail conversion |
| Constraints | Explicit solver order, one- or two-bone IK, single-destination transform constraints, skin membership and animated mix | Two-link IK softness can be keyed. Bend, stretch and compression flags stay fixed. Transform channel mixes must stay proportional. World-space translation offsets, relative scale offsets and path constraints are unsupported |
| Motion | Translation, scale, shear, rotation, slot color or `twoColor`, attachment changes, setup-relative `draworder` offsets and event names with times | Linear, stepped, numeric Bézier handles and four-number Bézier arrays are supported. Insert intermediate keys for rotations of 180 degrees or more. Event payloads and audio are unsupported |

**Skin-only keys.** A slot may reference artwork supplied only by named skins. For each such key the adapter creates one non-rendering point at the slot origin and maps it to each skin's real attachment. With no matching skin the key draws nothing but contributes an auxiliary point to the pose. The report counts generated placeholders. Missing keys across all skins still fail.

**Deform indexing.** The adapter interprets `offset` as a zero-based index in the flat X,Y coordinate stream. Unspecified coordinates are zero. Weighted vertices consume one pair per influence in the original file order. Translations do not affect offset vectors. The import budget is 1,048,576 expanded coordinate pairs across all keys. Verify the first moving vertex against the source, especially for sparse weighted tracks. [Geometry conversion](../crates/io/src/interchange/geometry.rs) performs these checks before creating channels.

**Constraint behavior.** [Constraint conversion](../crates/io/src/interchange/constraints.rs) uses native Luma solvers. Inspect reflected, nonuniformly scaled and near-limit poses. Orders must be distinct and start at zero without gaps. Two-bone IK requires a direct child. Setup bend defaults to positive. An omitted keyframe bend defaults to negative in the legacy reader and positive in the 4.x reader. Specify `bendPositive` on each two-bone key. Stretch and softness cannot be combined, multi-joint stretch requires uniform scaling and compression supports one bone. A transform key can raise or lower the common mix while keeping the same ratio of translation, rotation, scale and shear. An all-zero setup uses equal ratios.

Synthetic tests compare sampled poses before and after loading native JSON and binary packages for two-color slots, skin-only artwork, conditional IK and linked meshes. These comparisons establish preservation within Luma. They do not establish equivalent behavior in a third-party renderer.

### Text atlas support

- The [text atlas reader](../crates/io/src/unpack.rs) implements a subset of the unversioned [atlas format](https://en.esotericsoftware.com/spine-atlas-format). It accepts sibling PNG pages and either `bounds` with `offsets` or `xy`, `size`, `orig` and `offset`. It undoes quarter turns and restores trimmed pixels as transparent black. Premultiplied inputs require rounding when recovering straight color. Color at zero alpha cannot be recovered.
- Unpacking writes neutral filenames such as `region-0000.png` and preserves names, indices, page names, bounds, offsets and rotations in `regions.json`. Wrap and filter hints are omitted. Indexed sequences may be unpacked separately. Direct JSON matching requires unindexed regions. Limits are 2 MiB text, 1,024 pages, 4,096 regions and 64 Mi restored pixels.

See [interchange tests](../crates/io/tests/interchange.rs) for supported inputs, loss reports and rejected cases. The media implementations follow the [Photoshop file structure](https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/) and use the system [FFmpeg formats](https://ffmpeg.org/ffmpeg-formats.html) for video only.
