# Animating with Luma MCP

Use this guide from Codex or another MCP client. The server exposes it at `luma://guide/animation` even before opening a project. Each JSON example contains arguments for one named tool.

## First animation

1. Call `get_status` with `{}`. Keep an active project open. In headless mode, use `list_workspace` with `{"kind":"project"}` and pass a returned `path` to `open_project`. For a practice character call `create_project` with `{"demo":true}`.
2. Call `get_animation_context` with `{}`. Inspect the bone names, roles, setup positions, slots and clip inventory. If several rigs are listed by `get_status`, pass `rig` by exact name or ID. All lists share `offset` and `limit`. Compare their lengths with `totals`.
3. Call `draft_animation` with these arguments on the demo. This creates a one-second rise and settle in a temporary copy.

```json
{
  "name": "Lift",
  "duration": 24,
  "fps": 24,
  "looping": true,
  "keys": [
    {"at": 0,  "bone": "role:root", "y": 0,  "ease": "smooth"},
    {"at": 12, "bone": "role:root", "y": 30, "ease": "smooth"},
    {"at": 24, "bone": "role:root", "y": 0}
  ],
  "events": [{"at": 12, "name": "peak"}],
  "times": [0, 6, 12, 18, 24]
}
```

4. Inspect the PNG from left to right. Check `validation`, `metrics.diagnostics`, `metrics.root_delta` and `metrics.seam`. Adjust the keys and request another draft if needed. To see a skeleton over the artwork add `"overlays":["bones"]`. For measurements alone use `"preview":false`.
5. When authorized, pass the chosen result’s **entire `commit` object** as arguments to `commit_draft`. It contains the document ID, original revision and draft ID. The server applies the exact reviewed commands in one undo step. Never substitute a later revision. Identical immediate retries return the same receipt.
6. Call `review_animation` with `{"clip":"Lift","times":[0,0.25,0.5,0.75,1],"looping":true}`. The times here are seconds. To revert immediately, pass the committed result’s `undo` object to `undo`. After any intervening edit, check `get_history` and `get_status` before undoing.

## Plan or refine an action

- Use an exact name, an ID, or a bone role such as `role:foot_left`. If a name or role is ambiguous, look up IDs with `find_entity`. The draft resolves every reference to stable IDs. Both draft tools accept the optional fields from `get_animation_context.guard` to pin the source revision.
- Use seconds by default. Supply `fps` from 1 to 240 for zero-based frames or set `unit` to `ticks` for whole native ticks. Each second has 120,000 ticks. Fractional frames and seconds round to the nearest tick. Times include the end of the clip. A property can have one key per tick.
- Bone keys accept `x` and `y` in parent-local pixels with Y up, `rotation`, `shear_x` and `shear_y` in degrees relative to setup, and `scale_x` and `scale_y` as multipliers. Omission leaves other channels alone. Curves interpolate to the next key. Use `linear`, `step`, `smooth`, `ease_in`, `ease_out` or a separate `bezier` array of four control coordinates. Use `probe` to inspect another bone’s local transform and world endpoints at up to 16 `times`.
- Start from a ready recipe with `{"name":"Stride","motion":"walk","duration":1,"probe":"role:foot_left","looping":true}`. Add `keys` to refine the result. See `list_recipes` for role requirements. A role match alone cannot guarantee successful foot planting.
- Copy a clip with `{"name":"Return","source":"Lift","reverse":true}`. Optional `mirror` swaps supported semantic sides. Reverse requires compatible continuous tracks with both endpoints keyed.
- Patch an existing clip with `{"name":"Lift","edit":true,"keys":[{"bone":"role:root","at":0.5,"y":18}]}`. Existing curves are kept when omitted. Patches retain the duration. Events are appended. Use `apply_commands` for explicit key deletion, retiming and advanced properties.
- Add `slot_keys` for a slot’s `color` or `dark` RGBA values from 0 to 1, a named `attachment`, or `visible` to show the setup attachment or hide it. Use `mix_keys` with `constraint`, `at` and `mix` from 0 to 1. Inspect nested fields with `get_schema` and `{"tool":"draft_animation"}`.
- Inspect `get_animation_context` for each constraint’s `parameters`, setup values and accepted ranges. Copy a listed `parameter` into `parameter_keys`. For a dynamics constraint named Bounce, one draft could be `{"name":"Settle","duration":1,"parameter_keys":[{"constraint":"Bounce","parameter":"stiffness","at":0,"value":22},{"constraint":"Bounce","parameter":"stiffness","at":1,"value":18}]}`. Axis-specific entries use objects such as `{"weight":"x"}`.
- To move an existing cue, get its ID from `get_project` with section `events`. Pass `update_event` the guard, rig, clip and event IDs, a new `tick` and `dry_run` true. Inspect the old and new cue before committing with `dry_run` false.
- `looping` requests endpoint diagnostics. Review also samples 17 evenly spaced poses for metrics. Inspect fast movements at explicit times. These samples can miss changes between frames.

## Bind imported art

In a headless workspace call `list_workspace` with `{"kind":"image"}`. Use the returned `path` with `import_image` for individual sprites or `import_layered_art` for a PSD.

For jagged ink, pinholes or colored fringes, read `luma://skills/luma-texture-cleanup`. Compare the original PNG at native resolution with a rendered frame on light and dark backgrounds. A downscaled thumbnail uses nearest sampling and can exaggerate stair steps. If a clean edge breaks only in motion, inspect which layer owns the pixels before touching the source.

To check whether a jagged edge comes from sampling, compare the same `render_preview` request at the default `supersample` of 1 and at 2 or 4. For example, use `{"size":512,"tick":0,"supersample":2}`. Luma samples the art at twice the resolution on each axis, then averages colors by alpha before drawing the background and overlays. The PNG and camera stay at 512 × 512. A factor of 4 takes 16 samples per pixel. This setting applies only to a single preview. Set the export profile separately.

For a whole PNG that needs independent moving parts, read `luma://skills/luma-rigging`. Inspect the original, trace mask polygons at actual source coordinates and call `import_cutout` with parts ordered back to front. Use `fills` for hidden joint surfaces. For instance, a raised arm can reveal a hole in the coat beneath it. Mark the missing patch on the coat and inspect the result with the arm at its maximum lift. Check the dry run and repeat with the returned source digest and `dry_run: false`. Keep the original file as the reference.

After import, read the exact slot names from `get_animation_context`. Call `draft_rig` with parents before children. The example assumes a 32-pixel region centered on the root and a slot named Arm.

```json
{
  "bones": [
    {"name":"Upper arm","parent":"role:root","x":-16,"length":32,"role":"arm"},
    {"name":"Hand","parent":"Upper arm","x":32,"length":8,"role":"hand"}
  ],
  "bindings": [
    {"slot":"Arm","bone":"Upper arm","grid":[4,2],"influences":["role:arm","Hand"]}
  ]
}
```

Bone coordinates are parent-local setup values. Binding preserves the world placement of every region in a slot by default. A grid converts the active region to a mesh. Optional influences bind it by distance. Use `roles` entries with `bone` and `role` to label existing bones. Review the setup preview, then use `commit_draft`. Inspect weighting with `render_preview` and the weights overlay. For an existing mesh, call `get_project` with section `vertices` and the attachment ID to find local coordinates. Use `paint_weights` with the guard, rig, attachment and bone IDs, a brush center `x`, `y`, `radius`, a mode such as `add`, and `dry_run` true. Review the changed weights, commit with `dry_run` false and render again. See `get_dependencies` before changing a shared attachment.

## Work on a second character

Headless sessions allow eight open documents. Use `list_documents` to get the current guard. Merge it with `{"keep_open":true,"path":"second.rigproj"}` for `open_project`, or pass that guard and a new name to `duplicate_project` for a variation. Each has independent edits and undo history. Use `switch_document` with the current guard and the other document’s `target_document_id` to switch back. To copy a compatible motion, activate the destination and inspect `get_schema` for `retarget_clip`. Preview with `dry_run` true first.

Use `get_revision_diff` to see changes since the last save or the starting state. Closing a dirty document requires a save or an explicit discard. Check the active guard again after a close.

## Finish safely

A session keeps the last eight drafts for up to ten minutes, each limited to 256 commands and 2 MiB of command data. Closing a project drops only that project’s drafts. On `REVISION_CONFLICT` or `DRAFT_UNAVAILABLE`, read the current state and create a fresh draft. Errors include a recovery suggestion in `next_step`.

A commit edits memory. When asked to save in headless mode, get the current guard and call `save_project` with its fields plus a fresh `path` ending in `.rigproj`. For a sprite sheet call `export_images` with the same guard, the committed `clip` ID, a fresh output directory name in `path`, `format` set to `sheet`, `size` and `frames`. Poll `job_get` with its `job_id` until completion. Live sessions share editor history and leave file operations to the editor.

For a long export from a saved revision, set `recoverable` true. If the client disconnects, call `list_jobs` after reconnecting. Review the stored output and settings, then reopen the exact saved source. Call `recover_job` with its guard, `job_id` and `recovery_token` to restart from frame zero. An existing output stays untouched.
