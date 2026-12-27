# Luma automation

For Codex, start with the [animation guide](artist-tools.md). It walks through named bone keys, frame timing, a preview, one undoable commit and a saved sprite sheet. Read the same guide through MCP at `luma://guide/animation`. All five animation tools work in live and headless sessions.

Run from the workspace root. The two headless executables do not link GTK. Cargo needs the crates in the lockfile available locally for an offline build.

```sh
cargo build --locked --offline -p luma-automation
cli="$PWD/target/debug/luma-cli"
work=$(mktemp -d)
"$cli" demo "$work/beacon.rigproj"
"$cli" inspect "$work/beacon.rigproj" --summary
"$cli" sample "$work/beacon.rigproj" --ticks 30000
"$cli" render "$work/beacon.rigproj" "$work/pose.png" --size 512 --ticks 30000
"$cli" sheet "$work/beacon.rigproj" "$work/grid.png" --size 192 --frames 8
"$cli" frames "$work/beacon.rigproj" "$work/gif" --format gif --frames 12
"$cli" export "$work/beacon.rigproj" "$work/runtime"
"$cli" verify "$work/runtime"
```

## Upgrade a project copy

`migrate` accepts schema 1 and current projects. Both modes encode the current schema and verify that reading the result preserves the complete project and revision. Inspect the proposed schema versions, byte count and SHA-256 before creating the copy. The destination must be a new `.rigproj` filename.

```sh
"$cli" migrate "$work/beacon.rigproj" "$work/upgraded.rigproj" --dry-run
"$cli" migrate "$work/beacon.rigproj" "$work/upgraded.rigproj" --create
```

## Reusable export settings

Profiles created in the desktop Publish dialog, CLI or headless MCP server work across all three interfaces. Use the example project above to create a preset, publish an animation and produce a batch with one directory per input.

```sh
"$cli" profile "$work/preview.rigexport.json" --format apng --name Preview \
  --size 192 --frames 24 --supersample 2 --loops 0 --background 172D38FF
"$cli" export "$work/beacon.rigproj" "$work/preview" --profile "$work/preview.rigexport.json"
"$cli" demo "$work/second.rigproj"
"$cli" batch "$work/preview.rigexport.json" "$work/review" "$work/beacon.rigproj" "$work/second.rigproj"
"$cli" profile "$work/game.rigexport.json" --format runtime --page-size 1024 \
  --padding 4 --extrusion 2 --no-rotate
"$cli" export "$work/beacon.rigproj" "$work/game" --profile "$work/game.rigexport.json"
"$cli" verify "$work/game"
```

Use `--rig`, `--clip` and `--skin` with UUIDs to pin a selection. Omit them to use one profile on unrelated projects. Media profiles accept `--start` and `--end` in ticks, `--include-last`, `--quality`, `--loops`, `--supersample` and a hexadecimal `--background` in RRGGBBAA order. For runtime or packed pages, adjust `--page-size`, `--padding`, `--extrusion`, `--no-trim`, `--no-rotate` and `--no-aliases`. See [format details](formats.md) for defaults, budgets and encoder constraints. The optional MOV and AVI encoders require system FFmpeg. Use `--audio` on a MOV or AVI profile to include event audio already embedded in a project. A runtime profile with `--audio` publishes PCM sidecar files for the referenced cues. By default runtime bundles retain event metadata and audio SHA-256 identifiers only. Embed cues in the editor, [from the CLI](#import-a-sound-from-the-terminal) or through [headless MCP](#embed-event-audio-through-mcp).

## Converting existing runtime exports

Inspect the [supported 3.8.x, 4.1.x and 4.2.x subsets and limitations](formats.md#importing-public-runtime-exports) first. Use a public exported skeleton JSON file with adjacent PNGs, optionally supply `--images DIR`, or select a text atlas with `--atlas FILE.atlas`. Use exactly one of those texture sources. Replace the example paths with files you have permission to use.

```sh
"$cli" convert actor.json "$work/actor.rigproj" --atlas actor.atlas --dry-run
"$cli" convert actor.json "$work/actor.rigproj" --atlas actor.atlas --create
"$cli" unpack actor.atlas "$work/regions" --dry-run
"$cli" unpack actor.atlas "$work/regions" --create
```

For repeatable validation across exports, follow the [local interchange QA procedure](interchange-qa.md). Dry runs decode textures and report conversion counts or region metadata and warnings. `--create` publishes to a fresh path. The source files stay untouched.

## Editing from a terminal

`new PROJECT --name NAME` starts with one skeleton and root. `inspect PROJECT` returns the authored JSON and revision, including asset metadata and all IDs. UUIDs identify objects even after renaming. Select a rig, clip and skin by ID using `--rig`, `--clip`, `--skin`. Without selection, sampling uses the first rig, its first clip if present, and the base skin. Use `--setup` for a sample or frame without clip animation. One second is 120,000 ticks. A frame is 4,000 ticks at the default 30 fps.

`import PROJECT ART` attaches a PNG, JPEG or supported PSD to the first root by default. Optional `--rig ID --bone ID` chooses the parent. PSD layers become independent slots in painter order. Their centers are converted from canvas coordinates to Y-up coordinates relative to the chosen bone. Hidden layers import with an empty active slot. Review the returned warnings about skipped content or unsupported effects.

`apply PROJECT COMMANDS.json` takes an array of typed commands, the same schema as the MCP batch below. Both edit operations require exactly one of `--dry-run` and `--overwrite`. Use `--expected-revision N` to detect stale scripts. Even without this option the revision loaded by the CLI must still match when saving. New projects and exports require unused destination names. Commands print JSON on success. Rejections write a diagnostic to stderr and exit nonzero.

## Reuse a clip or motion preset

Use the same shell variables as the first example. The `hover` preset requires a bone with the explicit role `root`, which a blank project already provides.

```sh
"$cli" new "$work/source.rigproj"
"$cli" export-preset "$work/float.rigpreset.json" --motion hover --duration 120000 --amplitude 2
"$cli" import "$work/source.rigproj" "$work/float.rigpreset.json" --name Float --overwrite
"$cli" export-clip "$work/source.rigproj" "$work/float.rigclip"
"$cli" new "$work/target.rigproj"
"$cli" import "$work/target.rigproj" "$work/float.rigclip" --name Transfer --dry-run
"$cli" import "$work/target.rigproj" "$work/float.rigclip" --name Transfer --expected-revision 0 --overwrite
"$cli" sample "$work/target.rigproj" --ticks 60000
```

At the midpoint the new rig's root has a Y translation of 42 pixels. The two rigs have independent IDs. A `.rigpreset.json` file holds the motion type, duration in ticks, amplitude and optional recipe settings. Applying it generates ordinary editable keys. A `.rigclip` holds bone transform tracks, events and source rig information for retargeting. [Clip v2](motions.md#clips-with-event-audio) also transfers embedded sound automatically when present. Export rejects unsupported channels. For the same rig, transfer preserves bone references by ID. Between rigs, transfer requires unique explicit semantic roles, and rejects unsupported basis conversions or missing roles. Choose the source with `--clip ID` and select a rig with `--rig ID`. All imports require a new clip name. Both file types are limited to 2 MiB and exporting requires an unused destination.

## Pose snapshots

Use the source and target projects above to save a single pose, test its application and insert keys at a different time.

```sh
"$cli" export-pose "$work/source.rigproj" "$work/apex.rigpose" --ticks 60000
"$cli" export-pose "$work/source.rigproj" "$work/setup.rigpose" --setup
"$cli" import "$work/target.rigproj" "$work/apex.rigpose" --ticks 0 --dry-run
"$cli" import "$work/target.rigproj" "$work/apex.rigpose" --ticks 0 --expected-revision 1 --overwrite
```

A `.rigpose` stores local transforms for every bone before constraints. Select a rig with `--rig UUID` and a clip with `--clip UUID` to override the first rig and clip. For a rest pose, use `--setup` at tick zero. Capturing and importing animation require a tick within the clip's duration. Import requires an explicit destination time. It inserts or updates all seven transform channels for each bone in one undoable batch in memory. Existing curve settings and events are retained. It never changes the rig's rest transforms. As with clip transfer, cross-rig matching uses explicit roles. Pose files also have a 2 MiB limit.

## MCP launch and protocol

Use the host's local stdio server configuration. For example, adjust both absolute paths in this host-neutral fragment.

```json
{
  "command": "/absolute/path/to/target/debug/luma-mcp",
  "args": ["--stdio", "--workspace", "/absolute/path/to/approved-art-directory"]
}
```

Headless sessions start empty and keep up to eight documents in memory, with one active at a time. Select a dedicated, private, existing directory for the workspace. Tools use ordinary, non-hidden filenames immediately inside it. Imports reject symlinks, parent traversal, absolute paths, directories and unsupported image types. Linux holds an open directory descriptor and reads relative to it with `O_NOFOLLOW`. Do not grant an untrusted user simultaneous write access to the workspace. The server never runs project scripts or accepts shell commands, network URLs or arbitrary file contents.

#### Find files before opening a project

In headless mode call `list_workspace` with `{}` to discover import candidates or choose a single `kind`. For example, to inspect up to ten local art files use these tool arguments.

```json
{"kind":"image","limit":10,"offset":0}
```

The `files` array is sorted by filename. Each entry gives `path` (the direct filename), `bytes`, `kind` and the suggested `tool`. Pass the returned `path` to that tool. Opening or importing still performs full validation and may require additional arguments. Use `get_schema` to check them and preview with `dry_run` where available.

| Kind | Files | Suggested tool |
| --- | --- | --- |
| `project` | .rigproj | `open_project` |
| `image` | PNG, JPEG, PSD | `import_image` or `import_layered_art` |
| `audio` | WAV, MP3, OGG | `import_audio` |
| `export_profile` | .rigexport.json | `read_export_profile` |
| `skeleton` | JSON with a supported 3.8.x, 4.1.x or 4.2.x skeleton header and nonempty bones array | `import_skeleton_json` |
| `atlas` | .atlas | `unpack_atlas` |
| `motion` | .rigclip, .rigpose, .rigpreset.json | `import_clip`, `import_pose` or `apply_motion_preset` |

The default page holds 64 files. Set `limit` from 1 through 128. Repeat with the same filter and `offset` set to `next_offset` until it is null. Each call scans again, so restart from zero after adding or removing files. The tool excludes hidden files, device aliases, links, folders, files exceeding their import size limit and unrelated extensions. It checks ordinary JSON files locally to distinguish skeletons from unrelated documents. It returns no file contents or absolute paths.

A scan considers at most 4,096 directory entries and checks at most 32 MiB of potential skeleton JSON. When `truncated` is true, `total` counts only matches within that scan. Use a smaller dedicated workspace to see all candidates. An image, motion or other nonskeleton filter skips generic JSON inspection. The existing `list_projects` tool remains available for clients expecting only project names.

#### Recover texture edges

Headless `clean_texture` operates on a workspace PNG, even before opening a project. Start with a copy and a new destination. Inspect the original alpha on several backgrounds. The [texture cleanup guide](../skills/luma-texture-cleanup/SKILL.md) covers mask ownership, damaged outlines, pinholes, matte recovery and sample settings.

```json
{"path":"original.png","destination":"ink-v2.png","strength":65,"dry_run":true}
```

- Use optional `polygons` and `holes` in the source coordinates described below. Omitting the polygons selects the whole image. Protect thin strokes, intentional pixel art and translucent effects. Select only the external silhouette if you have already split the artwork.
- Strength is an integer from 0 to 100, default 65. The filter adds partial coverage at eligible hard corners without changing which pixels reach alpha 128. It samples color from adjacent opaque ink. Soft edges and fully enclosed holes need separate inspection.
- For known matte contamination, optionally supply `matte` as six RGB hex digits. This reverses compositing in byte RGB for selected partially transparent pixels. Use strength 0 for color correction alone. A black outline by itself gives no evidence of a black matte.
- `isolated` reports fully opaque pixels with no visible neighbor, diagonals included. It checks neighbors outside the mask as well. Inspect the samples before setting `remove_isolated` to an array of up to 1,024 distinct source coordinates such as `[[38,71]]`. Only those selected points lose alpha. Check `removed` and keep intentional marks. The default preserves all isolated pixels.
- Review `changed`, `alpha_changed`, `rgb_changed`, dimensions and `output_sha256`. Set `dry_run` to false and pass the same arguments with the returned `source_sha256`. Changing the source or using an existing destination fails. The original and any open document stay untouched. Verify the new PNG on contrasting backgrounds before importing.

For comparison, `render_preview` and `export_images` accept `supersample` values 1 (default), 2 and 4. Keep framing and output size fixed. Higher sampling improves resampled edges and costs more memory and time. Contact sheets use their normal preview sampling. Validate the actual published images.

#### Cut one PNG into registered parts

For a flat PNG, a headless client can choose `import_cutout` instead of the suggested single-image import. The client or artist identifies seams and occlusions. Luma rasterizes the supplied masks, repairs specified overlaps, crops each part and preserves registration. Read the worked example in `luma://skills/luma-rigging` or call `get_capabilities` with `{"skill":"luma-rigging"}`.

1. Use a fresh document or an isolated copy. Supply `document_id`, `expected_revision`, `path` as one workspace PNG filename, `parts` and explicit `dry_run: true`. Optionally supply `rig` and `bone` IDs.
2. List parts back to front. Use a distinct `name` per part that is free among the rig's slots. Each `polygons` array defines a union of contours. Optional `holes` subtract contours from that part. The nearest covering part receives the visible pixel. A part's optional `alpha_min` sets the minimum source alpha, default 1.
3. Use source pixels with the origin at the top left, X right and Y down. A contour holds at least three `[x,y]` pairs and closes implicitly. Fractional coordinates are allowed. For a canvas of width W and height H, convert a pivot to `[x-W/2, H/2-y]` in the import bone's space.
4. Each optional `fills` entry contains a `polygon` and optionally a six-digit `color` such as `"6D3328"`. Omit the color to extend neighboring texture into a touching region. Fills preserve a part's visible pixels and can cover transparent areas. Keep them behind the intended cover. Repaired pixels are estimates.
5. Check `width`, `height`, `layer_count` and the returned `layers`. Each layer has a source `rect` in `[left,top,width,height]` order and a `repaired_pixels` count. Inspect `coverage` before applying the plan.
6. Repeat with `dry_run: false` and the returned `source_sha256` to guard against source changes. Only applied IDs are persistent. The import is one undo step. Inspect the setup and test the intended extreme poses before accepting the cuts.

Both preview and apply report `coverage` at a fixed `alpha_threshold` of 128. Each of the following three categories counts distinct source positions across all layers. The result gives the `count`, the bounding `rect` or `null` when empty, and up to eight integer `[x,y]` examples in `samples` spread through the affected pixels in row order.

| Category | What to inspect |
|---|---|
| `coverage.unclaimed` | Source pixels with alpha at least 128 that no part retained after masking and alpha filtering. A fill covering one of these pixels leaves the original unclaimed. Check for missed fragments, especially small detached details. |
| `coverage.unclaimed_faint` | Untaken source pixels with alpha from 1 to 127. Inspect lost ink antialiasing separately from background haze or deliberate exclusions. |
| `coverage.outside_repairs` | Opaque repairs over source alpha below 128. Check unwanted silhouette changes, fringes or filled negative spaces. Overlapping repairs at the same location count once here. |

`coverage.fragmented_layers` lists layers with multiple eight-connected source regions after ownership and alpha filtering, before any fills. Each entry includes `name`, `alpha_min`, `components`, the total `secondary_pixels` outside the largest region, and up to four `largest_secondary` regions by count with source-space rectangles. Inspect these regions on isolated layers. Multiple islands can be intentional, for example two eyes or sparks. A wrongly assigned fingertip can still be connected to its neighbor, so always check the moving silhouette as well.

Keep the PNG within 4096 pixels per side, with 1 to 128 parts and up to 16,384 contour vertices total. Coordinates must be within ±32,768. Existing textures and new crops share the 64 Mi pixel project budget. Store the reusable mask plan with the source dimensions outside the editable document when needed.

#### Work with several open projects

Call `list_documents` to see the active document first, then others in order of most recent use. Each row has its own `guard`, a `path` or null for unsaved work, `saved_revision`, current `revision` and `dirty` flag. A clean new project can still be unsaved. Only the active document receives edits. Each retains its own undo history, pending drafts and save preconditions.

- With no project open, call `open_project` with a `path` or `create_project` with a `name`. To open another, merge the active guard into these arguments and add `"keep_open":true`. The same applies to committing `import_skeleton_json`. Failed opens leave the selection untouched. Opening the same project ID twice is refused, even under another filename.
- To start a variation, pass the active guard and an unused descriptive `name` to `duplicate_project`. The new project starts at revision zero with its own ID and no backing file. Its bones, clips and other entity IDs match the original, so qualify every edit with the new guard.
- To switch, pass the **current** guard to `switch_document` and set `target_document_id` to another row's ID. Read the returned ID and revision before continuing. To close, use `close_project` with the active guard. Dirty documents need explicit `discard` or a prior save. The response includes `active_guard` when another document takes focus.
- To transfer motion, activate the destination. Pass its guard, destination `rig`, new clip `name`, `source_document_id`, `source_revision`, `source_rig`, `source_clip` and `dry_run` to `retarget_clip`. Review the preview before repeating with `dry_run` false. This uses the same bone and event mapping as `.rigclip`, including audio and the same unsupported-track checks. The source stays open and unchanged.

Idempotency keys are scoped to each document. Closing a document releases only its receipts, drafts and previews. The session bounds on all three caches still apply across projects. In live mode, one connection controls only the granted editor window.

#### Optional session audit

The launcher can record a local audit by passing `--audit-dir` followed by an existing private directory. Keep it separate from the artwork workspace. The same option is available as the `LUMA_MCP_AUDIT_DIR` environment variable. For live sessions set it on the editor process. The launcher flag takes precedence for a headless process. Check `get_capabilities.audit_enabled`. Tool arguments cannot enable recording or choose its destination.

```sh
logs=$(mktemp -d)
target/debug/luma-mcp --stdio --workspace "$work" --audit-dir "$logs"
```

Each session creates a fresh `luma-<session-id>.jsonl` file with owner-only permissions on Unix. The server writes a start record and one record for each reply. Records contain Unix milliseconds, sequence, actor, session, hashed request ID, method, tool, processing time in microseconds, success and error code. Where available they include document ID, expected and resulting revisions, command types, up to 64 entity IDs, a filename hash and export job ID and state. Poll `job_get` to record the terminal state of asynchronous exports.

The log excludes raw requests, user-facing names, error messages, filenames, artwork, samples and credentials. SHA-256 hashes allow correlation and predictable filenames can be guessed. Protect and rotate these files according to your retention policy. An invalid directory prevents startup. A write failure during a session ends it after the current reply, so check the result before retrying an edit.

#### Saving

Saving is explicit. By default only a new filename is allowed. To replace a currently open or previously saved project, **both** the launcher option `--allow-overwrite` and tool argument `overwrite: true` are required. This operation checks the saved bytes and disk revision. The application stores one previous valid version as a sibling backup. Exports only use new directory names. Do not open the same project in separate processes expecting live synchronization.

The offline build uses a small Rust JSON-RPC adapter. The requested official `rmcp` library was unavailable in the local crate cache. The adapter implements a subset of [MCP stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports), [initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) and [tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). Supported negotiation values are 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05. Older clients receive a text representation of results. Modern clients also receive `structuredContent`. PNGs appear in the image content block. The server does not claim full protocol conformance, HTTP transport or MCP Tasks support.

Each line in this example is a separate message. Wait for the initialization result and check its protocol version before sending the notification and subsequent requests.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local-art-tools","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_capabilities","arguments":{}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"create_project","arguments":{"demo":true}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"render_contact_sheet","arguments":{"frames":8,"size":160}}}
```

## Author a character part with a client

Run the [complete Rust client test](../crates/automation/tests/automation.rs) against the real executable. It creates synthetic art, authors and edits a rig, checks a dry run and PNG, tests a bad batch, verifies undo and redo, saves and reopens the project, and compares the exported runtime pose with the MCP sample.

```sh
cargo test --offline -p luma-automation --test automation headless_authoring_preview_and_runtime_parity
```

To perform the workflow with any MCP host, place an authorized image called `tile.png` in the approved directory. The following identifiers stand for UUID strings returned by tools.

1. Start with `create_project` and arguments `{"name":"Study"}`. Read `document_id`, `revision`, `rigs[0].id` and `rigs[0].root`. Get two UUIDs for a hand and a clip from `new_ids` with `{"count":2}`.
2. Call `apply_commands` using the first batch below. The hand is now part of the hierarchy. Submit every mutation using the latest returned revision.
3. Call `import_image` with the document ID, expected revision, `path` set to `tile.png`, and `bone` set to the hand ID. Record `import.attachment`. For PSD, call `import_layered_art` instead and inspect `layers` and `warnings`.
4. Submit the second batch as a dry run. Review the PNG and generated geometry. Reissue it with the same guard and commands, omitting the draft-only fields `preview`, `include_project`, `clip` and `tick`, and setting `dry_run` to false. Generated internal IDs in a dry run are provisional.
5. Inspect `sample_pose` at tick 60000. The hand rotation is 45 degrees. Request `render_contact_sheet` and `validate_project`. All preview calls leave the document unchanged.
6. Use `save_project` with the current guard and `path` set to `arm.rigproj`. Use `export_runtime` with the same guard and a fresh directory name. It loads both readable and binary skeletons. Use `close_project` with the guard, followed by `open_project` with just the saved path. Compare a second pose sample and check `luma-cli verify` on the package directory.

First batch arguments

```json
{
  "document_id": "DOCUMENT_UUID",
  "expected_revision": 0,
  "commands": [
    {"type":"add_bone","rig":"RIG_UUID","bone":{"id":"HAND_UUID","name":"Hand","parent":"ROOT_UUID","length":20}}
  ]
}
```

Second batch arguments

```json
{
  "document_id": "DOCUMENT_UUID",
  "expected_revision": 2,
  "dry_run": true,
  "include_project": true,
  "preview": true,
  "tick": 60000,
  "clip": "CLIP_UUID",
  "commands": [
    {"type":"mesh_grid","rig":"RIG_UUID","attachment":"ART_UUID","columns":2,"rows":1},
    {"type":"bind","rig":"RIG_UUID","attachment":"ART_UUID","bones":["ROOT_UUID","HAND_UUID"]},
    {"type":"add_clip","rig":"RIG_UUID","clip":{"id":"CLIP_UUID","name":"Reach","duration":120000}},
    {"type":"set_key","rig":"RIG_UUID","clip":"CLIP_UUID","bone":"HAND_UUID","channel":"rotation","tick":0,"value":0},
    {"type":"set_key","rig":"RIG_UUID","clip":"CLIP_UUID","bone":"HAND_UUID","channel":"rotation","tick":120000,"value":90}
  ]
}
```

## Import a sound from the terminal

A new cue requires `--name` and `--ticks`. Supply `--rig` and `--clip` to override the first rig and clip. To replace sound on an existing event, supply `--event UUID` instead of the name and tick. Gain and balance are optional. The CLI and MCP use the same event and decoder checks. The following example expects your own `step.wav` in the current directory and a fresh demo at revision 0.

```sh
"$cli" import "$work/beacon.rigproj" step.wav --ticks 60000 --name Footfall --gain 0.8 --balance -0.25 --expected-revision 0 --dry-run
"$cli" import "$work/beacon.rigproj" step.wav --ticks 60000 --name Footfall --gain 0.8 --balance -0.25 --expected-revision 0 --overwrite
```

## Embed event audio through MCP

In headless mode, check `get_capabilities.audio_import` and `system_ffmpeg`. Place a WAV, MP3 or OGG file directly in the approved workspace. The server passes up to 32 MiB of bytes to `/usr/bin/ffmpeg` and accepts up to 60 seconds of decoded sound per cue. A project can store up to 96 MiB of distinct stereo PCM at 48 kHz.

Call `import_audio` with the following arguments, substituting the current document ID and revision. Optional `rig` and `clip` UUIDs override the first rig and clip.

```json
{
  "document_id": "DOCUMENT_UUID",
  "expected_revision": 3,
  "path": "step.wav",
  "name": "Footfall",
  "tick": 60000,
  "gain": 0.8,
  "balance": -0.25,
  "dry_run": true
}
```

Review `event.audio.frames` and `event.audio.sha256`, then repeat with `dry_run` set to false to commit one undoable edit. The draft event ID is provisional. Gain ranges from 0 to 4 and balance from −1 (left) to 1 (right). Defaults are 1 and 0.

To attach or replace a cue on an existing event, supply its UUID as `event` and omit `name` and `tick`. Look up the ID with `get_project` and `section` set to `events`. Relinking preserves timing, identity and omitted mix settings. Use `save_project` to persist the decoded audio. Event queries return metadata only, and command batches cannot embed samples.

## Reuse motion through MCP

The following tools use a workspace-relative `path` and the active project's `document_id` and `expected_revision`. File tools are headless only.

| Tool | Additional arguments | Effect |
|---|---|---|
| `export_pose` | Optional `rig`, `clip`, `tick`, `setup`, `dry_run` | Capture one local pose in a new `.rigpose`. Dry runs report the encoded size without writing |
| `import_pose` | Required `tick` and `dry_run`, optional `rig`, `clip` | Dry runs report the command count and first 14 key edits. Set `dry_run` to false to apply the entire batch |
| `save_motion_preset` | `motion`, optional `duration`, `amplitude` and `options` | Write a new `.rigpreset.json`. Defaults to 120000 ticks and amplitude 1 |
| `apply_motion_preset` | `name`, optional `rig`, `dry_run` | Validate roles and generate a clip from a preset |
| `export_clip` | Optional `rig`, `clip` | Write a new `.rigclip` from the chosen or first animation |
| `import_clip` | `name`, optional `rig`, `dry_run` | Retarget a saved clip with a fresh ID |

For clip or preset import, `dry_run: true` returns the proposed clip and editable keys in `draft` without changing the revision. A commit adds one undo step. The client test `reusable_motion_roundtrips_between_cli_and_mcp_on_a_fresh_rig` covers both file types in both directions.

## Reviewing motion, poses and images

The current catalog includes 29 tools in live mode and 60 in headless mode. Both expose the following review tools. Use `get_status` to check the current project and access mode, then `get_schema` with a single `tool` name to retrieve its schema. `get_history` reports the undo and redo labels in next-operation order. Its `offset` and `limit` apply independently to both stacks.

### Draft by name

Use `get_animation_context` to discover exact selectors and recipe eligibility. Both `draft_rig` and `draft_animation` resolve names and roles on the current snapshot, validate a complete transaction and render a preview. `commit_draft` takes the returned `commit` object directly. The server rechecks the original IDs and revision before applying the proposal once. `review_animation` samples committed clips by name, in seconds or frames. The [guide](artist-tools.md) includes complete argument examples. The lower-level recipe workflow below remains available.

### Draft and inspect motion

1. Call `list_recipes` to discover recipe versions, channels, phases and roles. Pass a `rig` UUID to include missing or ambiguous roles. A successful role check does not guarantee that leg proportions or transforms support planting.
2. Call `draft_motion` with arguments such as the example below. The result contains an editable `command`, the proposed clip ID, the source revision and measurements from the recipe. `preview` requests an eight-cell contact sheet. Use `skin` only with a preview.
3. Review the keys, warnings, maximum slip and seam error where available. For a closer look, pass the returned `command` unchanged in the `commands` array of `apply_commands` with `dry_run`, `preview`, the proposed `clip` ID and a `tick`. Inspect the preview before committing. Commit with the original document ID and revision and no preview fields. A draft never appears in normal project queries until committed.
4. Use `get_motion_metrics` on the accepted clip and `get_history` to inspect the resulting transaction.

```json
{
  "motion": "walk",
  "name": "Walk forward",
  "duration": 120000,
  "preview": true,
  "options": {
    "plant": true,
    "stride": 32,
    "root_motion": true,
    "samples": 32,
    "blink": true
  }
}
```

The sample rig supports this example. Walk and run drafts default to planted steps. For these, `stride`, `bounce` and `lift` use art pixels. `options.samples` must be a multiple of 4 from 8 through 128. Set `plant` to false for simpler cycles. Options also support `mirror` and a blink event. Headless `save_motion_preset` accepts the same `options` object. Omitting it preserves the original simple preset behavior.

`get_motion_metrics` defaults to the root bone, first clip and base skin. Override `rig`, `clip`, `skin` and `bone` by ID. Choose `start_tick`, `end_tick` and 2 through 128 `samples` (default 25). Both endpoints are included. For foot drift, select a foot and its expected contact interval. The reported drift is the greatest world-space distance of the bone origin from its initial position. For in-place cycles this includes intentional backward travel. Speed and path length use adjacent samples. A short interval can repeat integer ticks.

The seam report compares bone origins and tips after subtracting root translation. It also reports the largest local rotation difference modulo 360 degrees and whether the drawn slot, attachment or texture list changed. Set `looping` to true for discontinuity warnings. Collapsed triangle counts are summed across samples. These are sampled diagnostics. Unsampled motion, changes in tint and deformations between unchanged bone endpoints can require visual review.

### Preview controls

`render_preview`, `render_contact_sheet` and `apply_commands` draft previews accept a transparent default, `checker: true` or a hexadecimal `background` in RRGGBBAA order. For repeatable framing, provide `center_x`, `center_y` in world pixels and `zoom` in output pixels per world pixel together. With automatic framing, enabling bones or constraints includes bone endpoints. Camera width and height describe one cell. Its center corresponds to half the width and height. World Y increases upward, raster Y downward.

Contact sheets use a single camera. Select one of `frames` for even half-open sampling, `ticks` for an ordered list or `keyframes: true` for distinct key and event times. The limit is 16 cells. Cells are stored left to right, then top to bottom. Check `columns`, `ticks`, `camera` and `sample_events` in the response. Event groups show at most 64 records per cell and include a total count.

| Item in `overlays` | Display |
|---|---|
| `bones` | Mint bone axes and yellow origins |
| `mesh` | Cyan edges for evaluated draw triangles |
| `weights` | Blue to red vertex marks from zero to full influence. Set `weight_bone` to isolate a bone, otherwise the strongest stored influence is shown |
| `clips` | Pink outlines of active clipping polygons |
| `constraints` | Orange target connections for IK, copy, transform and dynamics with a force bone |
| `events` | Gold top-edge marker when an event falls exactly on the sampled tick. Requires individual clip sampling |

`get_asset_thumbnail` takes an `asset` UUID and optional maximum `size` from 16 through 512 pixels. It returns a PNG, source dimensions and the first 128 attachment references. The thumbnail preserves aspect ratio and uses nearest sampling without upscaling.

### Resources and artifact lifetime

Both modes expose `luma://guide/animation` and four built-in Markdown skills before a project opens. Use `resources/list` and `resources/read` for `luma://skills/luma-texture-cleanup`, `luma://skills/luma-rigging`, `luma://skills/luma-animator` or `luma://skills/luma-publish`. Clients with tool calls only can list names in `get_capabilities({}).skills` and read the same text with `get_capabilities({"skill":"luma-animator"}).skill.text`. These are build-time documents. Project-specific examples ship as optional files only. See `skills/README.md` at the distribution root.

`validate_project` checks project invariants, summarizes mesh binding and reports structured diagnostics for empty clips, missing animation, partial binding, ambiguous roles or unused textures. The response includes up to 128 diagnostics and a total count. Discovery exposes three resource templates.

| URI | Data |
|---|---|
| `luma://project/{document_id}/summary` | Current document summary |
| `luma://project/{document_id}/revision/{revision}/diagnostics` | Diagnostics for the currently active revision |
| `luma://project/{document_id}/artifact/{artifact_id}` | PNG preview scoped to this session and project |

For PNG tools the result includes `artifact` metadata, SHA-256, byte count and source revision. Retrieve bytes with `resources/read` using the returned URI, or call `get_frame_artifact` with `artifact_id`. Set `metadata_only` to true to skip the PNG. Draft outputs have `provisional` set to true. On retrieval, compare the original revision with `active_revision` before using an old render. The in-memory cache holds at most eight previews and 16 MiB per session. Entries expire after ten minutes or earlier on eviction. Closing a project drops its entries. Ending the session clears the cache. `prompts/list` offers `rig_layered_character`, `author_motion`, `inspect_motion`, `review_skinning`, `repair_rig` and `prepare_runtime_export`. These templates grant no additional permissions.

## Publishing and conversion through MCP

These headless tools use filenames at the workspace root. The guard below means both `document_id` and `expected_revision`.

| Tool | Arguments | Result |
|---|---|---|
| `save_export_profile` | Guard, `path`, `format` and optional settings | Saves a fresh `.rigexport.json` file. Use `runtime` or a media format |
| `read_export_profile` | `path` | Returns validated profile fields within MCP bounds |
| `validate_export` | Guard, `profile`, proposed output `path` and optional `recoverable` | Checks the project, selection, time range or filtered runtime dependencies and destination without writing or encoding |
| `export_with_profile` | Guard, `profile` filename and new output directory `path` | Returns a job ID for polling or cancellation |
| `import_skeleton_json` | `path`, optional `atlas` and required `dry_run` | Reports conversion details. A commit opens a new unsaved project. With another project active, add its guard and `keep_open` |
| `unpack_atlas` | `path`, `destination` and required `dry_run` | Reports warnings and regions. A commit writes restored PNGs and a manifest to a fresh directory |

Optional profile arguments are `name`, `rig`, `clip`, `skin`, `size`, `frames`, `start_tick`, `end_tick`, `include_last`, `preroll_cycles` (0 to 16 for media), `supersample`, `loops`, `background` (RRGGBBAA string), `jpeg_quality`, `audio` (runtime, MOV and AVI only), `page_size`, `padding`, `extrusion`, `trim`, `rotate` and `aliases`. The server reads saved profiles within the same frame count and size limits as direct jobs. `profile_jobs_match_cli_and_use_the_original_workspace_only` compares APNG files, manifests and profile bytes from both interfaces.

### Recover an interrupted export

Set `recoverable` to true on `export_images` or `export_with_profile` after saving the exact revision. This opt-in writes a small, locked `.luma-export-<job-id>.json` file in the approved workspace. It contains the source filename, SHA-256 digest, ID, revision, destination and resolved profile. Artwork and frame data stay out of the record. An active worker owns its lock. Normal completion, failure or explicit cancellation retires the record. Disconnecting or stopping the process before completion can leave it available for restart.

1. Reconnect to the same workspace and call `list_jobs`. It shows this session's latest job and available interrupted jobs. Check `truncated` for the scan limits of 4,096 directory entries and 64 results. A known ID can also be queried directly with `job_get`.
2. Review the interrupted job's saved `source`, `profile` and output `path`. If `output_exists` is true, inspect that output first. Publication can precede a process failure. The server refuses to replace any existing output.
3. Open that exact `.rigproj` file and use its current guard. For a restart, pass the guard, `job_id` and reviewed `recovery_token` to `recover_job`. This checks the current source digest and record, then renders from frame zero with the saved profile. No work starts on discovery. Poll `job_get` until completion.
4. To abandon an interrupted export, pass its `job_id` and `recovery_token` to `job_cancel`. This removes only the recovery record. Existing outputs and any unpublished staging files left by a hard process kill are untouched.

### Inspect and edit individual entities

- `get_dependencies` accepts an `entity` UUID and optional `direction` of `incoming`, `outgoing` or `both`. Each row describes a direct relationship, including containment, setup bindings, constraint targets, mesh influences, skin mappings and animation properties. Use `offset` and `limit` to page through large meshes.
- `get_revision_diff` compares the active project with its last saved or initial state. The paginated `changes.items` include stable IDs, kind, parent and change type. A changed child also marks its container changed. To inspect a specific edit use `include_changes` on `apply_commands`, optionally with `dry_run`. This returns up to 128 rows against the pre-edit state. Generated IDs in dry runs may change on commit.
- `paint_weights` takes the guard, `rig`, `attachment`, `bone`, attachment-local brush `x`, `y`, `radius`, `mode` and `dry_run`. Modes are `add`, `subtract`, `replace` and `smooth`. Supply a target `value` only for replace. Strength defaults to 1 and hardness to 0, both in [0,1]. Optional `locked` bone IDs keep their weights. Inspect up to 64 affected samples before committing a single stroke. Mesh owners, paths, hit polygons and clipping polygons are supported.
- `update_event` takes the guard, `rig`, `clip`, `event`, `dry_run` and any changed fields among `name`, `tick`, `gain` and `balance`. Embedded audio is retained unless `detach_audio` is true. Inspect the `before` and `event` records.
- In headless mode, use `reimport_image` with the guard, existing `asset` ID, `path` and `dry_run` true. Supply an exact unambiguous `layer` name for a PSD. Review `old_size`, `new_size` and warnings. Repeat with `dry_run` false and the returned `source_sha256`. If dimensions changed, also set `allow_resize` true. The tool replaces pixels and retains the asset ID, name, geometry and UVs.
- For independent channel curves pass `edit_timeline` to `apply_commands` with a key ID selection and edit kind `adjust_component`, `curve_component` or `smooth_component`. The `index` is 0 through 3 for RGBA. For deform keys, X and Y of vertex number `i` use `2*i` and `2*i+1`. Inspect `components` for sparse curve overrides and `automatic` for components with automatically updated tangents.

## Operations and bounds

- `tools/list` publishes typed input schemas and common result fields. See the `apply_commands` schema for the exact union of supported edits. Higher-level behavior includes `generate` for editable motion templates, `duplicate_clip` with mirror and reverse flags, `key` for typed property values, `move_keys` with optional copy, skin mappings, mesh weights and constraints. Use `get_project` with section `bones` to check motion roles first.
- `find_entity` resolves a `query` by case-insensitive name or exact UUID. Set `exact: true` for whole names. Optional `kind` and `rig` filters narrow the result. Assets are project-wide. Ambiguous names return all candidates in source order, with pagination.
- `sample_pose` and `render_preview` accept `layers` in low-to-high order. Send between one and eight objects, each with `clip`, `tick`, `alpha` in [0, 1] and `additive` set to true or false. Omit top-level `clip`, `tick` and `setup` for layered requests. The same sampling options work for draft previews.
- `get_project` returns a summary or requested section. Section `project` returns the authored model without raw artwork. Use `offset` and `limit` on collection sections to page through large collections. For section `keys`, supply the `track` UUID and optionally its `clip`. For `vertices`, use the mesh owner's `attachment` UUID.
- Commits require both `document_id` and `expected_revision`. Invalid edits leave the accepted revision unchanged. On `REVISION_CONFLICT`, read the active project again. An optional `idempotency_key` on committed batches permits retrying the same payload at the resulting revision. Sessions remember at most 16 receipts and forget them on close. Undo and redo each increment the revision.
- `export_images` accepts the guard, a new directory name, a format of `png`, `jpeg`, `gif`, `sheet`, `apng`, `packed`, `psd`, `mov` or `avi`, and optional rig, clip, skin, frame count and square frame size. Poll `job_get` with the returned `job_id` until completed, cancelled or failed. Compare `rendered_frames` with `frames` to track rasterization. Both are zero for runtime profiles. Wait for completion while encoding and publication finish. `job_cancel` requests cancellation. If publication already occurred, the result remains completed. One job runs at a time per session across all documents. The server retains the latest job until the next one starts. Exiting requests cancellation, preserving a restart record for an interrupted recoverable export. `export_images`, `export_with_profile` and `recover_job` run as jobs. Other operations are synchronous.
- Limit each request to 2 MiB and 256 commands. Responses are capped at 8 MiB. Previews support up to 1024 square pixels per side or 16 contact-sheet cells up to 256 pixels per side. Image jobs support up to 256 frames and 1024 pixels per side within the exporter pixel budget. Missing references, invalid argument types and unsupported operations return errors. The initial adapter uses application job cancellation only. It has no automatic protocol cancellation or notifications for resource changes.

## Live editing

### Launch a visible editor from a client

The parent process can start a GTK window or the portable Windows editor and exchange MCP messages on its inherited standard streams. Use this mode only with a trusted local host that has a display. This config starts an empty rig.

```json
{
  "command": "/absolute/path/to/target/release/luma-studio",
  "args": ["--new", "--live-stdio"]
}
```

Replace `--new` with a project path to work on a specific document or omit it to open Beacon. The initial window accepts 29 live tools. Start with `get_project` for the ID, revision and rigs. No session directory, additional client, socket listener or file tools are involved. The bridge uses the same revision guard and pending-edit check as the named session. New windows are independent. The **LIVE** indicator clears on end of input. The editor stays open with its current unsaved changes. Save manually before closing or terminating a host that manages the child process.

Run `python3 scripts/check-live.py target/release/luma-studio` on a display for an isolated end-to-end check. It launches a temporary blank editor, validates the tool set, previews an added bone, commits it, rejects a stale transaction, undoes and redoes the edit, disconnects and checks that the editor stays alive before terminating the test process.

The live-only `show_animation` tool takes a fresh revision guard, `clip` by exact name or UUID, optional `rig`, and a time in the same units as `draft_animation`. Supply `at: 12` and `fps: 24` to pause half a second into the clip. Supply `play: true` to start playing. The connected editor rejects stale requests and unfinished local gestures. Showing a clip does not change the saved document or add an undo entry.

### Attach to a separately launched editor

The named socket option is Linux-only. On Windows, use the parent-launched live connection.

Launch the editor with an explicit grant for a single window. Choose a **new** session directory under a private parent. Point the MCP host at that path while the window is open.

```sh
target/debug/luma-studio --live "$XDG_RUNTIME_DIR/luma-session"
target/debug/luma-mcp --stdio --attach "$XDG_RUNTIME_DIR/luma-session"
```

The two commands run in separate processes. The session uses an owner-only directory, a Unix socket and a random four-hour capability. Any process running under the same user with access to this directory can use the grant. One client at a time can inspect, preview or edit the window's document through its command queue. The editor checks revisions and owns undo history. During a drag or unkeyed pose preview, reads return the last committed document. Edit requests return `EDITOR_BUSY` until the artist commits or cancels the change. File tools are unavailable in this mode. Save in the editor. Close the window to revoke the session.

The authenticated protocol and document dispatcher are tested together over an anonymous Unix stream pair. The external transport test needs a desktop host that permits binding a named Unix socket. The development sandbox denied that operation, so this test is opt-in.

```sh
cargo test --offline -p luma-automation --test automation live_bridge_checks_the_current_editor_revision_and_history -- --ignored
```
