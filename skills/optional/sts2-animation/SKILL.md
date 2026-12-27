---
name: sts2-animation
description: "Use Luma MCP to animate an original Slay the Spire 2 mod character, iterate on combat takes, and deliver approved sheets for a separate integration agent. Use for STS2 animation work only. Keep Godot project editing separate."
---

# Animate a custom STS2 character

Use the supplied character and the project's combat brief. Read the generic `luma-animator` skill from installed files or `luma://skills/luma-animator`. Follow `luma-rigging` if setup is incomplete. Preserve the existing art, gear and rig wherever possible. Match the mod's actual animation bindings and contact times. Keep gameplay mechanics in the mod.

## Plan the set

When asked for a full set with no other conventions, use the [BaseLib creature visuals](https://alchyr.github.io/BaseLib-Wiki/docs/scenes/creature-visuals.html) aliases below. Durations are starting points at 24 fps. Match the project's pace and event timing instead if supplied.

| Action | Frames | Direction | After |
|---|---|---|---|
| `idle` | 72 | Quiet breathing and a characteristic asymmetric stance | Loop |
| `attack` | 18 | Gather, strike, readable contact, recover | Return to idle |
| `cast` | 24 | Focus, gesture, release, settle | Return to idle |
| `hurt` | 10 | Fast reaction with a short recovery | Return to idle |
| `die` | 36 | Stage a character-specific exit and settle before the last sample | Hold final pose |

For a revision, change only the requested takes. Keep the same setup origin, ground line and facing direction throughout. Give each clip an editable name. Use existing recipes only when the rig supports them. Keep action aliases separate from take names. A loop diagnostic in Luma does not configure engine playback.

## Check the combat drawings

- Treat alternate forms as a single character when the brief says so. Keep a separate action map and ground anchor for each form. Preserve the project's action names and document which callbacks, if any, request form changes. Leave unmapped specials available for review. Use the multi-form checks in `luma-publish` when assembling the package.
- Inspect each form separately. Check the silhouette, blade hand, claws, tail, belt, coat lining and any equipment partly hidden by the stance. Use `luma://skills/luma-texture-cleanup` for holes or rough edges in the supplied PNG. Use `luma-rigging` if a neighboring mask owns the missing detail. Compare every frame of the repaired idle loop and transitions back to that drawing.
- During windup, contact, recovery, cast and recoil, check the grip against the palm and the blade tip against its expected arc. Keep a free weapon rigid. Show a change of support before planting the tip or dropping the weapon. Inspect the frame on either side of every attachment switch.
- Match the ending to the character's abilities. For an absorption effect, reveal its focal point, lead with the nearest limb, draw in the body, then resolve the effect into a grounded remnant. Allow time for settling and a visible final hold. Preserve authored cue names and timing. Keep optional powers and form changes distinct from the base aliases unless the mod explicitly maps them.

## Minimum review for all 12 principles of animation

Apply all twelve to each take at combat scale, including custom actions. Record the important frame numbers, issues and deliberate restraints.

1. **Squash and Stretch**. Compress the stance under load while preserving rigid gear.
2. **Anticipation**. Read the windup before a strike. Keep an unexpected hit immediate.
3. **Staging**. Keep the hand, weapon and target direction clear of the torso and UI.
4. **Straight Ahead Action and Pose to Pose**. Block ready, contact and recovery. Refine individual in-betweens on the swing.
5. **Follow Through and Overlapping Action**. Let hair, sleeves or a strap lag behind their driver and finish independently.
6. **Slow In and Slow Out**. Ease into a hold and maintain speed through the strike.
7. **Arcs**. Track weapon tip and wrist paths in world space.
8. **Secondary Action**. Support intent with gaze or grip changes that leave the hit readable.
9. **Timing**. Check the actual impact or cast cue against the gameplay beat.
10. **Exaggeration**. Push a signature pose while keeping the figure within the intended space.
11. **Solid Drawing**. Inspect joint volume, overlap, ground contact and weight transfer.
12. **Appeal**. Make the character recognizable by posture and rhythm alone.

## Review and deliver

1. In headless mode save a new versioned project and a playback preview. For a repair, show a matched before/after crop alongside the full combat view. Check fine edges on transparent PNGs. In live mode play the clips and leave saving to the operator. Show the review set, saved revision, contact frames and any unresolved art defects. If review is pending, stop before final export. On feedback retain approved takes and reopen the exact checkpoint.
2. When approved, use `luma-publish` to export one transparent `sheet` directory per approved clip with explicit IDs. Use a single fixed rig-space anchor for the set, normally the setup ground point. Verify the final sample of `die` and check `idle` for a duplicate seam. Wait for every requested job before declaring the set ready.
3. Return a JSON handoff for `sts2-godot-integration` using the shape below. Replace all examples with actual values. List every approved action, even for partial deliveries. Keep each directory relative to the shared export root. Include the project's authored cue names and integer ticks in `events`. Write the JSON beside the directories if the agent has filesystem access, otherwise provide it in the reply. This is agent-authored metadata. Luma writes the files inside each directory.

```json
{
  "version": 1,
  "project": "Actor-v03.rigproj",
  "document_id": "<project UUID>",
  "revision": 8,
  "rig": "<rig UUID>",
  "skin": null,
  "anchor": [0, 0],
  "actions": [
    {
      "name": "attack",
      "clip": "<clip UUID>",
      "directory": "Actor-v03-attack",
      "after": "idle",
      "events": [{"name": "impact", "tick": 50000}]
    }
  ]
}
```

Use `after` values `loop`, `idle` or `hold`. If the user exports manually, supply the same mapping and identify any files still awaiting verification. Never invent IDs or mark pending work as approved.
