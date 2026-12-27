---
name: luma-animator
description: "Create, revise, compare or review editable animation clips in Luma Studio through MCP. Use for character acting, props, creatures, interface motion, loops and one-shots on a rig or supplied artwork. Use luma-rigging for setup and luma-publish for delivery."
---

# Animate in Luma

## Establish the shot

1. Call `get_capabilities` and `get_status`. In a live session work only on the visible document. In headless mode use `list_workspace` and `open_project` with a direct filename. Keep unrelated unsaved work open. For artwork or missing joints read the companion `luma-rigging` skill or `luma://skills/luma-rigging`. If the client has no MCP resources, use its skill files or the tool schemas.
2. Read `get_animation_context` for the intended rig. Page through `totals` using `offset` and `limit`. Match exact bone names, IDs or unique `role:...` selectors. Use `find_entity` to disambiguate. Check the setup preview and existing motion before choosing key poses.
3. Translate the brief into a small shot list with action, duration, loop or final hold, fixed contacts, travel, beats and style. Use project conventions and the user's references. Preserve the character's proportions, silhouettes and distinctive gestures. Keep the same setup across the set. For a simple brief, choose reasonable timing and proceed.

## Minimum review for all 12 principles of animation

Apply all twelve principles by Frank Thomas and Ollie Johnston to every clip, from planning through revision. Choose their strength for the material, style and purpose. Record a deliberate restraint when a visible effect would contradict the brief. A passing validator alone cannot establish artistic quality.

1. **Squash and Stretch**. Compare rest, pressure and release. Preserve apparent volume on flexible forms. Convey load through pose and spacing on rigid parts. Keep a steel blade rigid.
2. **Anticipation**. Show the intention before a major change. Test whether the last pose before release tells the viewer what will move and where. Preserve surprise for a sudden external hit.
3. **Staging**. Check the key silhouette at the intended display size. Separate the focal gesture from the torso and background. Fix tangencies, clipping and confusing draw order.
4. **Straight Ahead Action and Pose to Pose**. Block the key poses and contacts first. Then step forward through fast transitions and loose details, refining breakdowns while retaining the key beats.
5. **Follow Through and Overlapping Action**. Lead with the driving mass. Offset connected parts according to inertia. Sample after the main stop to see the tip, hair or cloth finish and settle.
6. **Slow In and Slow Out**. Check equal-time samples for deliberate spacing. Ease a controlled start or settle. Keep speed through an impact when a soft ease would remove force.
7. **Arcs**. Track a wrist, tip or other landmark in world space across several samples using `probe`. Correct elbows that flip and interpolated shortcuts. Preserve intentional straight travel.
8. **Secondary Action**. Use a supporting gesture such as a glance or grip change to clarify intent. Compare with and without the detail. Keep the main action dominant.
9. **Timing**. Compare windup, travel, contact and recovery at playback speed when available. Measure the event frame and duration. Adjust beat lengths for weight and rhythm.
10. **Exaggeration**. Push the most important contrast in pose, spacing or hold. Compare a stronger and subtler version when the action reads weakly. Respect the approved style.
11. **Solid Drawing**. Check balance over supports, volume, perspective, overlaps and joint integrity in extremes and in-betweens. Inspect for gaps and implausible twists with overlays off.
12. **Appeal**. Check whether the performance expresses this subject's personality or design at actual size. Preserve recognizable shapes and remove distracting synchronized motion.

## Build editable motion

- Work one clip at a time. Pass the current `guard` fields to `draft_animation`. Use `list_recipes` or `ready_recipes` for a suitable start. Author custom `keys` when the recipe misses the intent. A prop may need only one channel. Check `get_schema` for slot changes, constraint mixes and parameter keys.
- Use one time unit per request. Supply `fps` only for frame numbers. Omit it for seconds (default) or `unit: "ticks"`. Offsets are relative to setup in parent space, Y up, rotation in degrees, scale multiplicative. Easing belongs to the outgoing segment.
- Block the readable poses, then tune spacing and overlap. Check the silhouette at presentation size. For a heavy action, lead with the weight shift, shorten the strike and let flexible parts settle later. Pin intended contacts. Give loops matching endpoints and continuous velocity. Give one-shots a useful final pose.
- For a directed collapse, choose what drives the movement. Lead with the point of contact, shift the mass and let limbs follow with controlled delays. For a pull into an effect, keep the destination clear, cover the disappearing parts in depth order, then let debris fall under gravity and settle on the ground. Hold the requested end state. Use a loose tumble only when the brief calls for one.
- For alternate drawings, preserve the same origin and ground contact. Compare the last frame before a swap and the first frame after it. Check the carrying hand, grip, weapon direction, pocket props and effect origins. Distinguish an intentional pose change from a jump introduced by misregistration.
- For example, adapt this one-second proposal to a rig with a root role. The final key at 24 closes the cycle. Its 24 exported samples normally stop at frame 23.

```json
{
  "name": "Float", "duration": 24, "fps": 24, "looping": true,
  "keys": [
    {"bone": "role:root", "at": 0, "y": 0, "ease": "smooth"},
    {"bone": "role:root", "at": 12, "y": 12, "ease": "smooth"},
    {"bone": "role:root", "at": 24, "y": 0}
  ],
  "times": [0, 6, 12, 18, 24]
}
```

## Animate particles and effects

- Check the body and the effect independently before adding motion. Use `luma://skills/luma-texture-cleanup` for baked backgrounds and dark fringes. Keep accepted body keys, event ticks and clip IDs when revising effects.
- For electricity painted on a prop, start with a clean copy of the metal. Draw several short, forked arcs and occasional longer discharges. Change the path with stepped attachment keys. Move the contact points along the bevel, alternate sides, stagger a fainter return arc and leave brief quiet intervals. Animate the glow separately. A static zigzag with a moving highlight still reads as a decal.
- Test the arc on the moving prop. Follow the silhouette around hooks and tips. Hide the spark slots and check that the bare prop stays intact. Then freeze the prop in a preview copy and check that the current changes shape. Watch at normal speed and use a synchronized enlarged view to catch stray pixels and floating endpoints.
- Attach the source to the moving landmark. A blade glint follows the blade and a charging spell follows the hand. Give released sparks their own trajectories in the intended space. Test that the moving source cannot drag them back after release.
- Key the buildup, impact and decay against the action. Stagger branch shapes, brightness peaks and lifetimes. Use short streaks for fast impacts, thinning arcs for discharge and slower drifting dust after contact. Leave clear frames where the effect has finished. Check that the focal pose stays readable.
- Use separate named controls, slot visibility and tint for editable particles. Hide unused attachments by default. Close every looping transform even when fully transparent. Compare the first and end poses, then step across the last exported frame into the first. Verify the final hold and recheck camera bounds after adding long trails.

## Test attachments in motion

- Sweep a complete idle cycle, including its quietest frames and the wrap. Watch adjacent parts moving in opposite directions. A thumb, claw, hair tip or patch of clothing following the tail can escape a contact sheet. Check the neck under the chin, jacket lining, passing props and the spaces between fingers on contrasting backgrounds. Use `luma-rigging` for wrong ownership or weights and `luma://skills/luma-texture-cleanup` for damage already visible in the source.
- For a held prop, track the actual drawn grip and tip with `sample_pose` across each continuous drawing. Map source landmarks through the posed region corners or mesh triangles. A short control bone's endpoint can differ from the illustrated tip. The grip should stay with the hand, the tip should trace the intended arc and the grip-to-tip distance should remain stable. Compare both diagonals of a rigid region to catch shear. A planted point, a deliberate release and a swap to different artwork each need a separate test interval.
- For a reported defect, reproduce it on the saved take first. Step through every frame of the affected interval, including neighboring transitions. Compare with the correction at identical camera, skin and time. Check every action that reuses the drawing. Record actual frame coverage and any unresolved differences.

## Confirm playback in the full editor

Select the intended clip. Check the configured shortcuts and focus before diagnosing an unresponsive timeline. With the default bindings, focus **New**, press and hold Space, release, then press Space once more. Verify one window, a moving playhead followed by a stable pause and no document edit. Check Left and Right for frame stepping and G for the graph. Repeat with the viewport and a detached panel focused. Text fields must retain typing, cursor movement and clipboard keys. If using only headless MCP, report frame sampling separately from interactive keyboard tests.

## Inspect and iterate

1. Inspect the draft PNG and diagnostics. Compare start, anticipation, contact, follow-through, recovery and seam where relevant. Add samples immediately around fast beats. Use the same `center_x`, `center_y` and `zoom` for comparisons. Check clipping, pops, attachment order and unintended root motion. Use `probe` for a named contact. A passing seam metric can still hide a texture or deformation jump.
2. For preview-only work, return the draft and leave the document unchanged. For requested edits, apply the selected draft's exact `commit` payload with `commit_draft` once. Refresh the context after every edit. On a stale or expired draft, inspect the new state and regenerate. Recheck using `review_animation`, `get_motion_metrics` for contact intervals and `validate_project`. Describe what you actually saw. Report when only numeric checks were possible.
3. In live mode use `show_animation` with the latest guard and `play: true`. The user controls saving. In headless mode save requested work as a fresh versioned `.rigproj` with `save_project` before pausing for later review. Drafts and preview references expire within ten minutes and disappear on disconnect. Use a saved copy and a GIF for asynchronous review.
4. For feedback, reopen that version and preserve approved clips. For timing or pose corrections within the same duration, use `edit: true` to patch keys. For a mask repair, retain the existing keys and fix the affected layers. Give alternate takes distinct names or separate files. Keep the preferred version editable. For final output use `luma-publish` or `luma://skills/luma-publish`. Honor any review checkpoint before delivery.
5. Give the reviewer the take, revision, preview and a short account of the important decisions with frame numbers. State which of the twelve checks required a correction, a deliberate exception or further inspection. Never claim to have watched playback if you only sampled poses.
