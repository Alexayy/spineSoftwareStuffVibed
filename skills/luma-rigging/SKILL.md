---
name: luma-rigging
description: "Prepare editable Luma Studio rigs through MCP. Inspect a single flat PNG, trace overlapping parts, reconstruct hidden joint surfaces and test the cuts in motion. Also use for layered PSD files, separate sprites, pivots, mesh weights, skins and rig repair. Preserve working rigs when only a new clip is requested."
---

# Prepare a Luma rig

## Inspect first

1. Call `get_capabilities` and `get_status`. Use headless MCP for file operations. In live mode inspect the open document and leave imports and saves to the operator. Use `get_schema` to confirm tool arguments on the installed build.
2. In headless mode use `list_workspace`. Pass returned direct filenames to tools. Open the requested `.rigproj` with `open_project` or create an empty project with `create_project` for new art. Preserve unrelated unsaved documents. Use `get_animation_context` to choose the rig and read its guard, slots, roles and setup transforms. Inspect all pages and existing clips.
3. Plan the largest relative motions first. Use the supplied design as the reference for shape, palette, line weight, costume and handedness. Leave pieces together when they always move together. Preserve the source and work in a new project or an isolated copy.
4. Compare each original drawing, its alpha channel and the assembled pose over light and dark backgrounds. Look for missing ink, pinholes through clothes, clipped fingers and jagged edges in dark contours. If the source already has the defect, use `luma://skills/luma-texture-cleanup` before cutting. Preserve the canvas and the original alongside any repaired copy. Inspect alternate drawings separately.

## Separate a single PNG

The agent identifies seams and supplies masks. Headless `import_cutout` applies the masks, fills specified regions and registers cropped layers in one edit. Confirm availability in the tool catalog. For existing layers skip to binding.

1. **Inspect the original.** Read the actual PNG at source resolution. If only MCP tools are available, import the complete image with `import_image` in a separate inspection document. Use `get_asset_thumbnail` to recover `source_width` and `source_height`. Inspect details with `render_preview` in setup at a fixed center and zoom. Map a scaled thumbnail back to source pixels on each axis. Exclude unrelated backgrounds. Never put the whole original under the moving parts to conceal gaps.
2. **Trace overlap and decide depth.** Follow the outer contour and internal outlines. Where a line ends against another line in a T, the continuous edge usually belongs to the nearer surface. Check shadows, folds and the intended motion. Cut along cuffs, collars, armor or material changes. Assign the ink edge to its visible owner once. Split a crossing grip into palm, shaft and front fingers when the prop moves independently. Keep disconnected visible islands on one part if they share a pivot.
3. **Plan coverage.** Mark each surface that will be revealed when its cover moves. Sweep the intended extremes around the real hinge. Continue a rounded shoulder under the sleeve, a neck into the hood, fabric behind a lifted arm and a shaft through a closed hand. Fill only the needed overlap on the receiving part. Preserve intentional negative spaces such as gaps between fingers. Check the original silhouette for any exposed repair in the neutral pose.
4. **Prepare the mask plan.** Use unique names in back-to-front order. Each `polygons` entry contains at least three source-pixel pairs, X right and Y down from the top left. The frontmost covering part owns a visible source pixel. Subtract optional `holes` to leave pixels available to lower layers. The default `alpha_min` of 1 preserves faint edges. Raise it for isolated dust only after inspecting the result.
5. **Reconstruct hidden surfaces.** In `fills`, omit `color` for a region touching that part's visible texture or use six hex digits for a flat color. Fill only missing pixels, including deliberately covered transparent areas. Mark repairs as inferred. Texture extension cannot recover a hidden motif or unseen anatomy.
6. **Dry-run and inspect.** Pass the current guard and direct PNG filename to `import_cutout` with `dry_run: true`. Check dimensions, names, `rect` bounds and `repaired_pixels` per layer. Inspect `coverage.unclaimed` for missed solid art, `coverage.unclaimed_faint` for lost antialiasing and `coverage.outside_repairs` for fills crossing the original silhouette. Zoom into each category's source-space `samples` and bounding `rect`. Keep intentional exclusions and overlaps. Correct stray pixels or missed details and repeat the dry run.
7. **Apply and compare.** Apply the same plan with `dry_run: false` on the unchanged revision and include the returned `source_sha256`. Refresh the guard and use only IDs returned by the applied import. Inspect individual thumbnails and compare the assembled setup with the whole source before binding.

For a simple 128 × 128 puppet, a raised sleeve covers a rectangular section of a red coat. Replace the example guard and trace the actual contours for each new image.

```json
{
  "document_id": "00000000-0000-4000-8000-000000000001",
  "expected_revision": 0,
  "path": "puppet.png",
  "dry_run": true,
  "parts": [
    {
      "name": "Coat",
      "polygons": [[[32,24],[92,24],[92,100],[32,100]]],
      "fills": [{"polygon": [[76,38],[92,38],[92,66],[76,66]], "color": "872B27"}]
    },
    {
      "name": "Sleeve",
      "polygons": [[[76,38],[108,38],[108,66],[76,66]]]
    }
  ]
}
```

Use the entire source canvas to locate pivots. Source point `(x,y)` on a `W × H` canvas maps to `(x − W/2, H/2 − y)` relative to the import bone. Convert that point to the chosen parent's setup space. Keep fractional centers and preserve world placement when rebinding. The crop rectangle describes texture storage.

## Check which part owns each edge

Read `coverage.fragmented_layers` before accepting any fills. Inspect `largest_secondary` in source space on each isolated layer. The eight-connected test runs before underpainting. Preserve intentional islands such as paired eyes or sparks. Zero unclaimed pixels only proves coverage. A perfectly assembled rest pose can still put a fingertip on a moving tail.

- **Check both sides of every cut.** Inspect isolated layers at source resolution, including faint fringe pixels, corners, narrow slivers and disconnected islands. Follow the contour around every claw, hair spike, blade tip and vial. Keep a deliberate island with its driver. Do not discard small islands by area alone.
- **Route cuts through empty space.** Where a tail passes below a hand, trace between the lowest claw and the highest tuft. Update the tail polygon and the matching exclusion in the body together. Move the hand and tail in opposite directions. Each claw, including the thumb, must follow its own finger. Use the same test for a coat, boot or potion next to a blade.
- **Separate front and back surfaces.** Check the supplied draw order against the intended pose. A head may need to sit above the torso, with just the near collar rim in front of the neck. Keep neck shading below any passing hand or prop. Check the jaw, natural neck length, collar and moving prop together at full turn and recoil.
- **Restore only exposed material.** Match adjacent ink, folds and shading under moving parts. Check the full sweep, including the space between legs, under a raised arm and around a grip. Keep true openings transparent. Compare the result with the source to catch a patch protruding outside the silhouette or painting over a foreground object.

## Isolate a change to one clip

Trace the slot's setup attachment and all attachment keys across clips and skins. A clip may show the setup drawing before its first switch or after recovery without mentioning it by name. List those uses before changing a shared texture.

For a local repair, create a separate asset and attachment on the existing slot. Copy the original region size, transform, registration and parent. Key the alternate attachment only in the intended clip. Preserve the setup attachment, reuse the existing prop pivot and keep new effect slots hidden by default. Check for a second visible region left by an image import. Validate the switch at tick zero, at the loop boundary and on return from other actions. A shared mesh also needs its topology, weights and deformation bindings checked.

## Bind the artwork

- For an 8-bit RGB layered PSD, preview `import_layered_art` with `dry_run: true` and review layer warnings. Check masks, effects and group opacity visually. Use `import_image` for separate PNG or JPEG parts. Verify registration, overlap and draw order. A cropped PNG may have lost its canvas origin.
- Pass `document_id` and `expected_revision` from the latest guard for guarded operations. Apply accepted imports with `dry_run: false`. Refresh the guard after each change. Check `get_asset_thumbnail` or a setup `render_preview` before rigging.
- Use `draft_rig` with parent bones before children. Place pivots on actual hinges and convert world landmarks to parent-local setup coordinates. Keep a stable master control. Assign semantic roles once per rig when the parts match. Discover generator requirements through `list_recipes`. A rigid sign, a cloth pennant and a quadruped need different hierarchies.
- Bind exact slots to bones while preserving the assembled pose. Start rigid for hard pieces. For bends choose a small grid with explicit influences. Inspect the draft with bones and mesh. Pass the chosen `commit` unchanged to `commit_draft` for authorized edits. Re-read the context after committing. Regenerate a stale draft against the actual revision.
- For a held rigid weapon, place the pivot at the grip on **each drawing**. Use one rigid region for hilt through tip, independent of leg and cloth weights. Check parent scale and shear. Have the gripping fingers and nearest wrist vertices follow the grip, then blend into the forearm. Keep attached streaks registered to the blade. Animate a deliberate drop separately, with an explicit release frame.
- Examine `get_dependencies` before editing shared attachments. For weight corrections inspect `get_project` with section `vertices`, use `paint_weights` with a dry run, then apply the reviewed stroke under the same guard. Use `render_preview` with the weights overlay and `weight_bone` to verify influences.

## Minimum review for all 12 principles of animation

Use all twelve as rig acceptance checks. Test relevant poses with provisional motion. Explain deliberate constraints such as a rigid hinge. Leave final pacing and performance judgments for playback.

1. **Squash and Stretch**. Allow compression where material bends while keeping rigid components stable.
2. **Anticipation**. Test the deepest preparation pose for joint range and art coverage.
3. **Staging**. Check layer separation and silhouette at presentation size.
4. **Straight Ahead Action and Pose to Pose**. Test both blocked extremes and sequential breakdown poses.
5. **Follow Through and Overlapping Action**. Give flexible appendages enough independent controls to settle.
6. **Slow In and Slow Out**. Check smooth control travel near limits for snapping.
7. **Arcs**. Place pivots so tips sweep the intended paths without flipping.
8. **Secondary Action**. Keep supporting gestures separable from the primary controls.
9. **Timing**. Test a fast transition and a slow hold for solver lag or jitter.
10. **Exaggeration**. Stress the strongest intended pose without tearing the mesh.
11. **Solid Drawing**. Preserve volume, balance, overlap and joint continuity through bends.
12. **Appeal**. Compare the posed rig with the supplied subject's defining shapes.

## Prove the rig can move

1. Make provisional `draft_animation` tests with explicit `times`. Isolate one joint at a time, then combine the strongest intended poses. For a combat set inspect idle, full windup, contact, recoil, raised casting hand and the deepest collapse in `die`. Sample adjacent frames where a cover clears a seam. Include the final hold and any recovery.
2. Compare clean renders on a checkerboard and contrasting solid backgrounds. Use the same `center_x`, `center_y` and `zoom` before and after a repair. Inspect full silhouettes and enlarged joints. Temporarily hide the covering slot through provisional `slot_keys` to inspect the revealed surface. Check for holes, halos, duplicate strokes, mirrored limbs, torn triangles, rubbery props and accidental color bleed.
3. Diagnose the failing layer before repainting. Pixels moving with a neighboring part suggest wrong mask ownership. Continuous stretching suggests weights, pivot or inherited scale. A gap visible only during separation calls for checking the reveal. Correct the responsible layer and repeat the same movement. For an exposed motif that cannot be inferred, use an authorized matching replacement or report the limit.
4. Give annotated repair notes with part, covering part, source rectangle, inferred fill method, exposing pose and frame, before/after observation and remaining risks. When authorized filesystem access is available, keep the reusable `parts` JSON with the source dimensions and pivot notes beside the source. Exclude stale guards and transient IDs. Otherwise return the plan in the reply. Distinguish inspected frames from untested poses.

### Repair a shared mask without changing motion

Reapply the corrected plan in a separate inspection document. Check that exactly the intended pixels moved between the two owners. Align both repaired textures to their **original** crop rectangles using transparent padding when a crop shrinks. If a new extent falls outside the old rectangle, resolve registration and UVs explicitly before proceeding.

For same-size replacements, dry-run headless `reimport_image` on each existing asset ID with `allow_resize: false`. Check dimensions, apply with the returned `source_sha256` and refresh the guard between replacements. Compare IDs, mesh data, bindings and keys with the baseline. Run `validate_project` and retest every affected skin, clip and transition, including any reuse of the idle drawing. Keep diagnostic poses provisional.

For headless authoring, save a requested checkpoint under a new `.rigproj` filename. Hand the next step the exact project, revision, rig and available roles. Continue requested motion work with `luma-animator` or `luma://skills/luma-animator`.
