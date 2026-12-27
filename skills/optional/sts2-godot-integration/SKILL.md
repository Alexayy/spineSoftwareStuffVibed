---
name: sts2-godot-integration
description: "Import an approved Luma sheet handoff into an existing Slay the Spire 2 Godot mod using Godot MCP. Use for character visuals, action mapping, timing and playback verification. Leave animation authoring and game design with their respective owners."
---

# Integrate approved Luma sheets

## Confirm the project and delivery

- Inspect the target mod and its installed animation framework. With the toolset-based Godot MCP, call `godot_get_server_info`, then `godot_list_toolsets`, then `godot_enable_toolset` for required disabled categories before using gated tools. On other servers use their advertised discovery procedure. Confirm the active project path matches the intended mod before changes. Keep unrelated scenes and work intact.
- Read the approved version 1 JSON from the animation agent, or map an equivalent user-supplied delivery. Identify project file, document ID, revision, rig, skin, fixed rig-space `anchor` and `actions`. Each action supplies a unique name, clip UUID, directory, `after` behavior and events. Use only approved directories within the agreed export root. If review is pending, report findings without importing.
- For every action inspect `sheet.png`, `frames.json` and `profile.rigexport.json`. Require sheet format, matching rig, clip and skin, positive camera zoom and frame period, and ordered rectangles within the image. Confirm the handoff revision with the export receipt. The frame manifest alone cannot prove approval. Stop on mismatches. Do not guess missing anchors, timings or clip associations.
- A mask repair can preserve clip IDs while changing pixels on several sheets. For example, a corrected hand in idle may also appear at the start of a cast and the end of an attack. Update all affected actions from the same approved revision, refresh the imported textures and verify the active frame resources. Keep the previous set available for rollback.

## Reconstruct the animation

For a character with several forms, load each handoff relative to its own folder. Scope animation resources by character, form and action so repeated names such as `idle` stay distinct. Use the selected form's anchor and the current clip's camera. A longer particle trail can change both zoom and center even when the clip ID and timing are identical. Refresh the sheet and its frame metadata together. Exercise the existing form switch in both directions and confirm the next attack returns to that form's idle. Respect the mod's ownership of form changes.

1. Preserve the mod's existing visual scene structure and conventions. For [BaseLib creature visuals](https://alchyr.github.io/BaseLib-Wiki/docs/scenes/creature-visuals.html), use the existing `NCreatureVisuals` or conversion route. Respect `Visuals`, `Bounds`, `IntentPos`, `CenterPos` and the project's unique-node settings. Use the supported animation player or state machine. Bind only the delivered actions. Leave unrelated animations and gameplay code intact.
2. Use each `frames[].rect` as top-left `[x,y,width,height]` in texture pixels. Switch regions discretely in index order. Ignore unused grid cells. When `seconds_per_frame` is `[n,d]`, frame i starts at `i*n/d` seconds and the playback length is `frame_count*n/d`. The source `duration` is in ticks for the full clip. Account for range start when mapping event ticks using `ticks_per_second`. Preserve existing gameplay event ownership.
3. For camera center `[cx,cy]`, zoom `z`, cell size `[W,H]` and common anchor `[ax,ay]`, use the cell-local pivot below. Keep fractions. With a top-left sprite, draw the cell at local offset `-pivot` in texture pixels and scale the sprite uniformly by `game_scale/z`. With a centered sprite instead, use center position `game_scale * (cx-ax, ay-cy)` in parent units and that same scale. Apply one convention. Keep the actor root fixed. Never recenter by per-frame alpha bounds.

```text
pivot_x = W/2 + (ax-cx)*z
pivot_y = H/2 + (cy-ay)*z
```

4. Honor `after` from the handoff. Loop `idle`, return ordinary actions to idle on completion and hold `die` unless the project specifies otherwise. Check any destination state exists, including when importing a subset.

## Minimum review for all 12 principles of animation

Compare the imported animation with the approved source. Preserve stylistic decisions and report any deviations by action and frame.

1. **Squash and Stretch**. Compare proportions and scale across actions.
2. **Anticipation**. Check that transitions preserve preparation frames.
3. **Staging**. Inspect the sprite against the gameplay UI, hitbox and effect markers.
4. **Straight Ahead Action and Pose to Pose**. Verify key poses and consecutive intermediate regions are in order.
5. **Follow Through and Overlapping Action**. Keep the trailing frames and settle before a transition.
6. **Slow In and Slow Out**. Check the cadence around starts and stops.
7. **Arcs**. Follow a tip and the ground line across region switches.
8. **Secondary Action**. Confirm supporting details survive texture sampling.
9. **Timing**. Verify playback duration, hit and cast cues against the manifest.
10. **Exaggeration**. Look for cropped extremes or early interruptions.
11. **Solid Drawing**. Check for cumulative scale errors, sliding feet and detached pieces.
12. **Appeal**. Compare the silhouette and character expression at actual game size.

## Verify

Compare the decoded sheet cell, imported texture and game view at matching times against contrasting backgrounds. Check both native and gameplay scale. If the sheet is clean but the sprite shows dark steps or neighboring colors, inspect region bounds, filtering, alpha handling, mipmaps, compression and scaling in that order. Test one change at a time on a copy. Avoid global import changes for one character. If the defect is already in the sheet, report the cell, tick and a close-up to the animation agent for mask inspection or `luma://skills/luma-texture-cleanup`.

Inspect the full repaired loop as well as returns to idle. Follow every claw through the widest separation of hand and tail. Verify grip alignment, fixed ground contacts and the final hold after any effect dissipates. Check every delivered form with its own sheet and anchor.

Test every imported action, the idle seam, returns, interruptions where supported, the terminal pose and repeated playback. Check errors and capture comparable frames. Report imported paths, tested actions and remaining limits. Distinguish static inspection, a Godot preview and an actual mod session. If the target or bridge is unavailable, complete source checks and identify the missing connection. Leave revisions to the source animation with the animation agent.
