---
name: luma-texture-cleanup
description: Inspect and recover texture edges for Luma Studio. Use for stair-stepped ink, black or white fringes, matte contamination, particle trails, glow artifacts, transparent pinholes, damaged cutouts and mask seams in flat or rigged PNG artwork. Verify the repair in motion.
---

# Recover texture edges

## Identify the failure

Read `get_capabilities` and `get_status`. Confirm tools using `tools/list` and `get_schema`. Use a headless workspace containing copies of the intended files. The live editor cannot write workspace textures. Use a new filename for each pass. Preserve the original, its color reference and its registration.

1. Inspect the original RGBA image at one image pixel per screen pixel, the target display size and an enlarged crop. Compare the alpha channel and straight RGB separately. Composite against white, black and a saturated contrasting color. Inspect both the full silhouette and internal gaps.
2. Compare the source with setup, an extreme pose and the export at identical scale and position. Find the earliest stage with damage. Record crop coordinates, expected owner, frame, skin and camera.
3. Choose the narrowest repair in the table. Keep a clean, registered source as the baseline. Never repeatedly soften the previous output.

| Observation | Action |
| --- | --- |
| Entire source is opaque, including the background | Recover the subject mask from a clean reference or a traced silhouette first. Dark ink can be foreground. |
| Original has smooth edges but a cutout has a stair step | Restore the original boundary alpha, including low coverage texels. Check polygon clipping and alpha_min. Recut from the original. |
| Colored fringe is already present in partly transparent edge pixels | Confirm the old matte color from the source workflow. Use matte recovery only in that area. Unknown matte, shadows and colored glows require separate inspection. |
| Only the exported or scaled view has a halo | Verify premultiplied versus straight alpha once, atlas padding and extrusion, sampling, mip levels and transparent border colors. Test a supersampled export. |
| The outline has a jagged diagonal in the source | Try local coverage recovery on the ink edge. Protect one-pixel features, intentional pixel art, thin tips, internal strokes and soft effects. |
| The silhouette tears, or a patch moves with an unrelated limb | Fix layer ownership or weights. Trace the gap, adjust both the owner mask and the adjoining hole, then reconstruct the hidden backing where needed. |
| Isolated transparent pixels occur inside a solid region | Preserve intended openings. Fill confirmed pinholes and missing backing on a separate layer using `import_cutout` fills. Review all new opaque pixels before accepting. |

## Clean a registered PNG

When `clean_texture` is available it works before a project is open. Give it the direct PNG filename from `list_workspace`, a new PNG destination, and explicit `dry_run`. Polygons and holes are in source pixels from the top left. A missing inclusion mask selects the whole canvas. Holes protect areas inside the selection. Trace the actual art. The coordinates below illustrate a small patch.

```json
{
  "path": "original.png",
  "destination": "ink-v02.png",
  "dry_run": true,
  "strength": 55,
  "polygons": [[[24, 10], [90, 10], [90, 79], [24, 79]]],
  "holes": [[[43, 34], [55, 34], [55, 54], [43, 54]]]
}
```

- Use strength from 0 through 100 for local silhouette coverage. Start gently. The filter works on hard steps near transparent texels. It cannot reconstruct an unseen stroke, recover high-frequency detail or correct a misplaced mask. Maintain native dimensions. Skip this step on already antialiased artwork.
- Supply `matte` as six RGB hex digits only when the partially transparent source RGB was previously composited against that known color. For matte recovery alone use strength 0. Black line art by itself is insufficient evidence for a black matte. Keep translucent magic, hair wisps and reflected light outside the mask unless they have the same verified contamination.
- Inspect `isolated.samples` on the original at full resolution. For confirmed residual dots, list only their exact source coordinates in `remove_isolated`, for example `[[31,42]]`. The tool accepts only selected opaque singletons surrounded by zero alpha in every adjacent pixel, including diagonals. It clears alpha only for named points. Keep intentional sparks, particles, highlights and control marks. A connected fragment belongs in the mask review. Set strength 0 for a speck-only pass and check `removed` against the list.
- Check `changed`, `alpha_changed`, `rgb_changed` and the preview digest. Repeat the same request with `dry_run` false and the returned `source_sha256`. Check that the output digest matches the preview. Compare both files on the three backgrounds. A dry run writes nothing. If a repair fails, refine the selection or reduce the strength against the original.
- If the tool is unavailable, retain the original and use an available alpha-aware texture editor on a copy. For resampling, filter RGB multiplied by alpha together with alpha, then return to straight RGBA for Luma. Avoid smoothing the whole RGB image, thresholding every dark texel, or deleting soft edge pixels globally.

## Separate particles and painted effects

1. Compare the full drawing, body alone and effect alone at the same origin. Hide the effect and move it away on a test copy. A dark ribbon that stays behind belongs to the body mask. A piece of clothing that follows a spell needs its original color and coverage returned to the body. Inspect both layers after the transfer.
2. Distinguish opaque background trapped around a spark from a soft fringe. Trace the negative space around opaque debris. Preserve ink, fingers, small props and the local light painted on the model. For translucent pixels, check the source alpha convention on known colors before converting. Undo premultiplication only once on confirmed premultiplied data. Protect near-zero alpha against division noise.
3. If the source has no recoverable transparent glow, rebuild the damaged branch or trail separately with a tapered core and a soft falloff. Retain the clean parts of the drawing. Preserve the canvas, origin and grip. Record what was reconstructed.
4. Compare ignition, peak, decay and the first frame after disappearance on bright, dark and colored backgrounds. Check the exported sheet at game size. Catch dark halos, clipped glows, residual sparks and duplicate silhouettes. Repeat for every drawing or form sharing the effect.

## Recover the surface under an effect

Use a clean drawing of the same pose when available. Otherwise sample intact strips on both sides of the damaged area along the material's grain. Reconstruct a bevel along its tangent and trace the outer ink separately, especially where a hook curves back into the blade. Treat the transparent area outside the silhouette independently. Inspect pale cores as well as colored glow. A blue threshold can leave a white stroke on the metal. Preserve intentional reflections and check the result with every effect slot off.

Before reimporting, identify every clip using that texture. For a clip-specific replacement, follow the alternate attachment procedure in `luma-rigging`. Compare the unchanged actions on the same camera.

## Cut, reimport and verify

Clean a whole illustration before splitting it. Smoothing neighboring pieces independently can open a seam. In a rig, preserve the asset's original canvas, transparent margins, pivot and pixel registration. If a recut shrinks its bounds, pad it back to the previous rectangle without scaling. Reimport only changed assets with `reimport_image`, first with `dry_run`, then with the fresh guard and returned source digest. Keep `allow_resize` false. Review the full set of clips and skins that reuse each texture.

For every shared boundary, toggle adjacent layers separately and move their controls in opposite directions. Check the whole hand, individual claws, hair, jewelry, cloth strips, weapon and tail from base through tip. Coverage counts alone miss pixels assigned to the wrong layer. Inspect `coverage.unclaimed_faint` for lost antialiasing and `coverage.fragmented_layers` for secondary regions caught by a neighboring mask. Test a 1× and a 2× `supersample` on the same `render_preview` frame and `export_images` output when supported. Keep the same camera and canvas size. Preserve the intended look at actual game scale. Compare original and recovered silhouettes in registration, verify that no unexpected region changed and inspect the transparent sheet in the intended player.

## Apply all 12 principles to the review

1. **Squash and Stretch**. Preserve ink thickness and volume as the attachment deforms.
2. **Anticipation**. Check the deepest preparation pose for newly exposed seams.
3. **Staging**. Preserve negative spaces and readable silhouettes on light and dark scenes.
4. **Straight Ahead Action and Pose to Pose**. Inspect keys, then step through every affected in-between.
5. **Follow Through and Overlapping Action**. Confirm trailing parts cannot carry pixels from a neighboring part.
6. **Slow In and Slow Out**. Look for edge shimmer during small subpixel movements and holds.
7. **Arcs**. Track the distal tip throughout its path. Check contact with its owner at each frame.
8. **Secondary Action**. Protect flickering sparks, translucent trails and loose fabric from accidental fills.
9. **Timing**. Compare at the same ticks and FPS, including loop closure and transitions.
10. **Exaggeration**. Stress-test the widest separation and strongest rotation before accepting the mask.
11. **Solid Drawing**. Preserve line weight, joints, contact points and rigid prop geometry.
12. **Appeal**. Judge the final edge at game size against the original drawing.

Report the source, new file, corrected area, changes to alpha and color, tested clips and any unresolved limitations. Use `luma://skills/luma-rigging` for ownership and overlap repairs, then `luma://skills/luma-publish` for an approved revision.
