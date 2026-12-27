# Meshes, weights and skins

## Editing geometry

In Setup, choose **Mesh** and select a region in **Surface**. **Show in base slot** makes an alternate attachment visible in the setup pose. A skin can still override that choice.

* Use a grid for regular rows and columns, or **Trace image boundary** to follow the image alpha. The threshold is inclusive from 1 to 255. Padding expands the mask by up to 32 pixels in each direction, clipped to the image bounds. A tolerance of zero follows pixel edges exactly, removing redundant straight runs. Higher values simplify the outline in image pixels. The vertex budget of 3 to 1,024 applies across all islands. The original image and its transparent texels remain intact. Enclosed transparent holes are covered by triangles and remain transparent through texture sampling.
* If the boundary is too complex or becomes invalid, the region remains intact. Increase simplification or split the source artwork and try again.
* Click a vertex or enter its number, starting at one. **Bind x, y** edits the rest position without changing UVs. **UV** changes texture coordinates independently. Drag a point over the texture preview for visual editing. Escape cancels the local drag, and releasing it commits a single undoable change. **Dim texture** improves wireframe contrast. Bind edits that reverse triangle winding are rejected. Use **Reverse winding** to explicitly reverse all triangles without moving the artwork. **Move pivot to vertex** compensates the attachment transform and every linked transform. Dragging in Animate writes offsets in a deformation track.
* Pick an adjacent vertex in the edge list. **Split edge** interpolates the endpoint data. **Insert in face** adds the triangle centroid. Both operations interpolate UVs, weights and offsets in every affected deformation key, including independent keys on linked meshes. New weighted vertices approximate the animated surface because interpolating both offsets and weights can change the posed result. **Flip diagonal** changes the common edge of a convex pair. **Remove vertex** retriangulates the neighborhood of an interior vertex or removes a straight boundary subdivision. Removing weights or keyed offsets requires explicit confirmation.
* For a single simple polygon with all vertices on its perimeter, **Retriangulate hull** accepts optional space-separated diagonal pairs, such as `1,3 1,4`. Crossing, external and degenerate edges are rejected. The result stores the new triangle indices. For a later rebuild, enter the desired constraints again.
* **Create and show link** shares the source topology, UVs and weights with another image in the same slot. Choose whether to share deformation keys. **Make independent copy** detaches the instance, assigns new vertex IDs and copies shared deformation tracks. Editing the source affects every remaining link.

### Background geometry edits

Tracing, building a grid, retriangulating a hull, automatic binding of meshes or control points, and the **Weight tools** buttons run on a snapshot. The status line reports setup checks, geometry computation and preparation of the changes. For longer operations it shows elapsed seconds. One background job runs per window.

Press **Escape** outside a text field to discard the pending result. Cancellation is checked between stages and before publication. A running calculation can take time to finish. Switching tools, selecting a different surface or bone, changing mesh settings, editing the document or starting a drag can invalidate the result. Run the action again with the new selection.

A successful edit commits as one undo step, including both surfaces for **Weld pair**. Snapshot creation and final validation still use the UI thread. Brush strokes, direct vertex edits and operations that remap deformation keys remain synchronous.

### Weld duplicate vertices

In **Mesh** mode select the mesh owner. Set **Weld radius** to zero for exact duplicates and click **Weld duplicates**. The operation checks the entire mesh. Each group keeps its first vertex, including its ID, local position, UV and bone weights. It remaps triangle indices and every deformation key on the owner and its linked instances in one undo step. If the current vertex merges into another, selection follows the surviving vertex.

A positive radius allows snapping nearby vertices in local units. This can change the appearance of animated poses. Each candidate must be within the radius of its retained vertex. Ambiguous matches, differing UVs, weight maps or keyed offsets cancel the operation. A weld also fails on collapsed or inverted faces, duplicate triangles, branching edges and disconnected fans at the join. Winding checks cover the bind pose and local deformation keys before skinning. Inspect in-between frames and weighted poses after snapping. For transferring bone weights between two separate surfaces, see **Weld pair** below.

## Weights

Select bones in the hierarchy and use **Auto bind** in Setup under **Weights**. This replaces the entire surface binding using distances to bone segments. A vertex without explicit weights follows its slot bone.

* Add, Subtract, Replace and Smooth brush strokes apply a radial falloff. Each stroke uses the strongest coverage at each vertex and commits as one undo step. Smooth reads neighboring vertices from the original surface.
* Choose a vertex and enter a weight from 0 to 1 for the active bone, or copy weights from the previously selected vertex. Locked influences retain their share of the total. Other contributions are normalized to the remainder. Locks belong to the editor session.
* Choose **Entire surface** or **Selected vertex** for bulk operations. Prune removes small influences and limits the remaining count. Swap exchanges two influences. Mirror X swaps a pair while sampling the nearest reflected position about the attachment’s local X = 0 axis.
* Transfer samples a second mesh in the rig’s setup coordinates. Weld averages matched pairs on both meshes. On an entire surface, it leaves vertices outside the seam unchanged. Distance sets the maximum search radius. These operations use nearest vertices and have a bounded comparison budget. They can reject ambiguous welds, incompatible locks or a selection with no match.

## Hit areas, clipping masks and paths

Create a polygon or cubic path under **Auxiliary art**. In Setup, choose **Mesh** and select that attachment in **Surface**. Drag an active corner, knot or control handle, or enter its local coordinates numerically. A cubic uses one knot followed by two handles per segment. Open paths include a final knot. The inspector reports the active curve’s world length after deformation and skinning. Choose an interior knot and use **Smooth knot** to align its handles, or **Corner** to aim each handle toward the adjacent knot. **Reverse path and keys** reverses the positions, weights and every keyed offset together. A closed path retains its first knot as the start.

Use **Weights** to bind selected bones, paint, smooth, lock influences, inspect percentages, enter an exact weight or reset the shape to its slot bone. The brush follows the shape’s point order. Smoothing wraps around closed paths and polygons. Each handle can follow different bones. Rigidity and weighting can coexist within one attachment.

Choose **Deform** in Animate with automatic keying enabled. Drag a corner or curve control to write a local deformation key at the playhead. The editor maps the desired world displacement back through the blended transform. A singular transform rejects the edit. Follow and Path chain sample the weighted curve before placing bones. Dependency validation checks the path’s possible skin variants and rejects a driven bone feeding back into the same solver.

For JSON and command batches, the optional `weights` array in a `hit`, `clip` or `path` shape is either empty or has one bone-ID-to-weight map per point, in point order. An empty map follows the slot bone. Every nonempty map must sum to one within 0.000001. Documents without the field keep their rigid behavior. The `bind` command accepts these attachments alongside meshes. Explicit maps can be written through `put_attachment`. See [solver and hit tests](../crates/core/src/eval/tests/weighted_points.rs) and the [editor round trip](../src/mesh_tools/points.rs).

## Appearance

In Setup, name a skin using a path such as `Outfits/Winter/Blue`. **Move folder** moves all skins under the current folder in one transaction. **Copy** duplicates the mapping table and memberships while retaining references to the artwork. Removing a skin leaves its attachments in the slot.

Choose a logical attachment and a replacement under **Skin override**, then click **Apply mapping**. This works for any attachment in the slot, including alternatives that only appear in keyed animation. Choose **Inherit previous skin or base** to remove a mapping. Select the logical attachment as its own replacement to explicitly restore base art over an earlier pin.

Pin skins to combine them in Setup or Animate. The last matching mapping wins. The selected skin is applied last unless already pinned. The panel reports conflicting overrides and variants that use independent deformation instead of following the original keyed geometry. Switching skins keeps the playhead. **Save combined** creates a single reusable skin for export, then clears the preview pins.

The draw order controls move slots on selected bones together, preserving their relative order. Setup changes the base order. Animate inserts a step key at the playhead.

## Skin-specific controls and constraints

In Setup, select a skin, choose a child bone in the hierarchy, and expand **Members**. **Include selected bone and descendants** assigns its branch to this skin. The root stays shared. Choose each solver that needs the branch in the dropdown and check **Include this constraint**. Click **Apply dependencies** to commit the branch and solver changes in one undo step. A solver can belong to a skin even when all its bones are shared.

* Objects listed by no skins are always enabled. Listing a member in any skin makes it conditional. At least one active skin must list it. Removing its last membership, including by deleting its last skin, returns it to shared use.
* Enabling several skins activates the union of their members. **Save combined** preserves that union along with the resolved attachment mappings. Hiding a member skips its solvers and attached artwork. Pose data keeps rest-local transforms for inactive bones so existing ID lookups remain valid. The `inactive_bones` and `inactive_constraints` sets identify skipped members.
* Keep a child’s ancestors and a solver’s required bones available in every skin enabling that child or solver. A visible weighted surface must have its influences available, including attachments exposed by animation keys. To bind optional controls to an outfit, use a variant in that skin and keep the shared base independent of those controls.
* In native JSON, the optional `bones` and `constraints` arrays on each skin contain stable IDs. Empty arrays are omitted on save. Older data with no memberships loads as shared. Runtime export to a single skin rejects a filter that would turn omitted members into shared controls. Export all skins in that case. Raster output can still render the selected skin.

See the [membership validator](../crates/core/src/skin.rs), [playback tests](../crates/core/src/eval/tests/skins.rs) and [editor and export tests](../src/appearance.rs).

## Automation

The same document commands are available to revision-checked command batches. Use real project IDs in place of the example labels. This command traces a region.

```json
{
  "type": "edit_mesh",
  "rig": "<rig-id>",
  "attachment": "<region-id>",
  "edit": { "kind": "trace", "threshold": 16, "padding": 1, "tolerance": 0.5, "limit": 512 }
}
```

For a mesh owner, use the following `edit` payload to join exact duplicates. Set `distance` to a nonnegative local radius for snapping. Preview a batch with `dry_run` and `include_project` before committing.

```json
{ "kind": "weld", "distance": 0 }
```

For a mesh, this edit payload prunes all vertices. A nonempty `vertices` array narrows the selection to stable vertex IDs. The `locked` array accepts bone IDs.

```json
{
  "kind": "weights",
  "vertices": [],
  "locked": [],
  "operation": { "kind": "prune", "epsilon": 0.01, "max": 4 }
}
```

See the [mesh command definitions](../crates/document/src/mesh.rs), [weight operations](../crates/document/src/mesh/weights.rs), [automation schema](../crates/automation/src/schema.rs) and [regression tests](../crates/document/tests/mesh.rs). Further work includes persistent hull constraints, geometric holes, and bulk transfer between auxiliary shapes.
