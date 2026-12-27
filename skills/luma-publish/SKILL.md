---
name: luma-publish
description: "Export and verify saved Luma Studio animations, runtime bundles, sheets, previews and reusable motion. Use for a single clip, a set of takes, or a file handoff to another artist, engine or agent."
---

# Publish from Luma

## Identify the source

Use `get_capabilities` and `get_status` on headless MCP. Live sessions leave file operations to the user. In headless mode use `list_workspace` and `open_project` with direct filenames. Recheck the saved document ID, revision, rig, skin and clip IDs using `get_animation_context`. Resolve names across all pages. A later edit invalidates approval for the previous revision's replacement. Keep approved originals and export directories intact.

Run `validate_project` and `review_animation` for the requested clips. Inspect the loop boundary, fast poses, contacts and the final hold. Use `get_project` with section `events` to collect authored event ticks when required. Keep review renders separate from final deliverables. Respect an outstanding request for review. When export is already authorized, proceed without another prompt.

## Minimum review for all 12 principles of animation

Check all twelve on the approved source and compare representative output frames when available. Flag losses by clip and time. Preserve intentional choices for the subject. Keep export-only requests free of artistic edits.

1. **Squash and Stretch**. Check compression and recovery for distorted proportions.
2. **Anticipation**. Ensure the first preparation pose survives the export range.
3. **Staging**. Verify the framing, silhouette, alpha and intended draw order.
4. **Straight Ahead Action and Pose to Pose**. Compare the key poses and inspect consecutive breakdown frames.
5. **Follow Through and Overlapping Action**. Include settling motion and inspect the wrap or end hold.
6. **Slow In and Slow Out**. Check spacing around starts and stops for resampling stutter.
7. **Arcs**. Compare a moving tip across adjacent frames for jumps.
8. **Secondary Action**. Check small supporting gestures at output resolution.
9. **Timing**. Verify frame period, duration, cues and playback behavior.
10. **Exaggeration**. Check the widest extreme for cropping or a missed accent.
11. **Solid Drawing**. Inspect joints, support points and volume at contact.
12. **Appeal**. Confirm the final size and palette preserve the subject's identity.

## Select the deliverable

| Need | Output |
|---|---|
| Editable project with art, rig and keys | `save_project` to a fresh `.rigproj` |
| Reusable bone motion and events | `export_clip` to `.rigclip`. Keep the full project for slot, order, deformation or constraint channels |
| Quick review | `export_images` with `gif` or `apng`. Use PNG previews for fine alpha details |
| Transparent frames or regular grid | `export_images` with `png` or `sheet`. Keep the metadata beside the images |
| Luma skeletal playback | `export_runtime` for the default bundle. Check `verified`. Use a profile to filter or include sound |

1. For guarded calls pass the latest `document_id` and `expected_revision`. Save requested edits to a new filename first. Use direct workspace names and a fresh output directory per media clip. Pass explicit `rig` and `clip` UUIDs and the intended skin. Omitting the clip can select the first one.
2. Match outline quality between `render_preview` and the final `export_images` or saved profile. Check `supersample` support and compare 1 and 2 at final size. Keep 1 for intentional pixel art. Choose samples from duration and desired rate. Two seconds at 24 fps normally gives 48 samples. A loop should exclude the duplicate endpoint. For a final hold, key it before the end or account for the extra exposure from `include_last`. Check image jobs against 256 frames, 1024 pixels per side and the total pixel budget.
3. For repeatable settings or a range, use `save_export_profile`, inspect with `read_export_profile`, run `validate_export` with the intended destination, then `export_with_profile`. For direct media jobs set `format`, `frames`, `size` and `path`. Choose `recoverable: true` on a saved revision if resumption matters.
4. Run jobs sequentially. Poll `job_get` with the returned `job_id` until terminal. Check `state` equals `completed`, document, revision and output path match, and the final media frame count is correct. Identify failures by clip. After a disconnect inspect `list_jobs` before retrying. Use `recover_job` only on the matching saved source.

## Verify the actual export

1. Reopen the saved revision and compare clean renders with the exported PNGs or individual sheet cells at the same ticks. Check all populated cells for valid bounds, unexpected blanks and clipped effects. Compare at display size and at enlarged detail on light and dark backgrounds. A sheet cell and the review camera may have different scale and center.
2. For a repaired joint, inspect every affected frame, including the entire loop and any reuse in other actions. With pixel access, project each fingertip and claw landmark from `sample_pose` into the relevant image. For continuous opaque shapes, test that each tip connects to its finger through visible alpha. State the threshold and inspect failures on the isolated layer. Other overlapping parts can falsely bridge a gap. Preserve intentional detached effects and translucent edges.
3. Compare matching frames outside the repair area with the previous delivery. Check that unaffected poses, events, timing, anchors and clip IDs remain intact for a local artwork fix. Regenerate affected exports and receipts together on the new revision. If camera settings differ, align by the rig anchor before a visual comparison.
4. Trace rough black outlines back through the exported frame, clean render, isolated cutout and original. Use `luma://skills/luma-texture-cleanup` for source defects. Report a sampling issue if the roughness appears only after scaling or playback. For export-only work, return evidence and the affected frames without repainting the source.

## Package one character with multiple forms

1. Inventory each form's latest intended revision separately. A later fix may replace just one form. Use the saved document and matching export receipts for each form. Preserve the original approval state.
2. Provide one character index with a stable character ID, a default form and relative paths to the individual handoffs. Resolve clips by form and rig ID before looking up the action. Keep each form's camera, anchor, events and return behavior. Do not infer gameplay transitions from effect or clip names.
3. When combining editable rigs, check for conflicting IDs and asset references. Reopen the result and call `get_status` first. With multiple rigs, an unqualified `get_animation_context` can return `NAME_AMBIGUOUS`. Pass the chosen `rig` name or UUID to that call and the rig UUID to previews and exports. Compare poses with the source at matching ticks. Identify the consolidated document separately from the revisions that produced the sheets. Keep standalone projects available if the editor cannot switch rigs.
4. Stage the requested forms in a fresh private directory. Include complete sheet and metadata pairs and only the intended previews. Inspect archive paths, unpack into an empty directory, verify checksums and resolve every relative reference. Check the first and last frames and the number of actions per form.

## Hand off files

Return the exact saved filename, document ID, revision, rig, skin, clip names and IDs, output directories, playback intent, anchor, event timing and any limitations. Write a requested handoff file only with authorized filesystem access. Otherwise return the same data in the reply. An MCP preview URI expires and cannot serve as a durable delivery.

For media, keep `frames.json` and `profile.rigexport.json` with each output. When file access is available inspect the manifests and representative rendered frames. Distinguish a successful server job from independent inspection. For sheets read the listed rectangles in order, including only populated cells. Use the rational `seconds_per_frame` period. Luma fits the camera separately for each clip. Carry the same rig-space anchor and compensate for each camera's center and zoom across the set. Flag any mismatch before integration.

Keep private artwork, alternate takes, repair masks, previews and archives in the designated private workspace. For tool releases, copy public examples from an explicit list. Inspect the proposed Git tree and the final release archive, including embedded images inside project files. Check for personal paths and references in manifests, thumbnails and documentation. An ignore rule cannot protect files that are already tracked.
