# Browse the project

Open **Browse** beside **Rig**. Search across every rig in the current project, or select one kind of object from the dropdown. All words must match somewhere in a result's name, kind, rig name, bone role or attachment subtype. Matching ignores case. For example, search for `scarf` in Beacon, then choose **Constraint** to find **Scarf follow**.

Click a name to switch to its rig and navigate to the object. Finish an active drag and insert or discard staged keys before switching.

| Result | What opens |
|---|---|
| Rig | The selected rig with its remembered editing context |
| Bone | The bone in the viewport and inspector |
| Slot | The owning bone and its slot properties |
| Attachment | The owning bone. In Setup the surface editor also targets regions, meshes, links, masks, paths and hit areas |
| Constraint | The solver's owner or source bone. Use the named solver in the inspector to edit settings in Setup or key its mix in Animate |
| Skin | The skin at the current playhead, preserving pinned skins |
| Clip | The chosen animation. Opening a different clip starts it at tick zero |

Choosing a result does not assign an attachment, change the setup pose, unhide a hidden control or write a key.

## Review setup diagnostics

Choose **Diagnostics** in the Browse dropdown. Clear the search field to see all findings or enter words such as `empty clip`, `missing role` or `invisible`. The search includes both the finding and the object's name, kind and rig. Click a row to navigate to that object. **Links** shows its references. **Back to search** returns to the filtered findings. Edits and undo refresh the results.

| Advisory | What to inspect |
|---|---|
| No clips, empty clip | Create a clip or add keys or events. A clip containing only events counts as populated. |
| Missing or duplicate role | In Setup, assign unique bone roles within each rig before transferring motion by role. |
| Collapsed axes | Check local setup scale and shear on the affected bone or attachment. The evaluator cannot invert that transform. |
| Invisible in setup | Check the slot's zero alpha. An animation may reveal it later. |
| Unassigned art | Check whether a region, mesh, linked mesh or sequence needs a slot assignment. Default slots, both sides of skin mappings, attachment keys and linked geometry sources count as references. |
| Empty skin | Check whether it needs mappings, bones or constraints. |

These checks are advisory. Intentional placeholders and invisible slots are valid. The scan reads the committed project only when Diagnostics is requested, caches the report for that revision and groups findings by object. It stops after 100,000 object and reference visits or 1,024 findings. **Partial scan** means some items remain unchecked. It does not simulate animation, inspect image pixels or test whether referenced art is reachable in every skin.

## Follow references

**Links** lists direct dependencies without changing the selection. **Uses** means the selected object refers to the result. **Used by** means the result refers to the selected object. **Both** identifies reciprocal references, such as a slot and its default attachment. For a rig, **Contains** lists its objects.

The browser follows parents, slot ownership, setup art, linked geometry, mask ends, weighted influences, solver inputs and endpoints, skin mappings and members, track targets, keyed attachments and draw order. It shows explicit references. Implicit influences such as every intermediate joint between the two ends of an IK chain are outside this view. Click **Links** again on a result to follow another edge, or **Back to search** to return to the prior query.

## Organize clips

1. Select **Clip**, then click an animation. Set **Path** to a name such as `Locomotion/Ground/Walk` and press Enter.
2. Add another clip with the same prefix. Search for `Locomotion/` to see the group.
3. Under **Move folder and contents**, select a folder or one of its ancestors. Enter the complete new folder path, such as `Traversal/Ground`, and press Enter. An empty destination moves the contents to the root.

Folder paths are part of clip names. They have no filesystem effect. Moving a folder changes only matching descendants in its rig and preserves their relative paths. A conflicting clip name, a stale document revision or a move into the folder itself rejects the operation. The entire move is one undo step. Clip IDs and keyed data stay intact. Update any external scripts that look up a renamed clip by name.

The [browser implementation and tests](../src/browser.rs) use a revision-based search index, build links on demand and display up to 32 results per page. Use the arrows to page through results.

```sh
cargo test --locked -p luma-studio browser::tests
cargo test --locked -p luma-studio native_project_browser -- --ignored --test-threads=1
```

The second test needs a GTK display.
