# Examples

## [Ember Mage](EmberMage/README.md)

Compare a single PNG and its cutout masks with the finished character rig. Try texture cleanup, inspect a dry run of the 16-part import and compare supersampled previews across five editable clips.

## Lift

This example was authored through the installed Codex app server using the Luma MCP tools. It applies the wave recipe to the original Beacon rig and adds separate smooth keys for the root, head, torso, scarf and left leg. The clip lasts two seconds at 24 frames per second.

Open Lift.rigproj, select the **Lift** clip and press Space. The project contains the ten starter clips plus Lift. Press Page Up from the first clip twice in the compact Windows editor to reach the last clip via Setup. Lift.gif is the 48-frame export.

The example is reproducible with `python3 scripts/check-codex.py target/release/luma-mcp --example target/another-lift` from the repository. The destination directory must be new. Adding `--codex /absolute/path/to/codex` routes the same calls through Codex. Each run allocates new project and object IDs.
