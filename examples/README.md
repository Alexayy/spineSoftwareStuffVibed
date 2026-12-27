# Lift

This example was authored through the installed Codex app server using the Luma MCP tools. It applies the wave recipe to the original Beacon rig and adds separate smooth keys for the root, head, torso, scarf and left leg. The clip lasts two seconds at 24 frames per second.

Open Lift.rigproj, select the **Lift** clip and press Space. The project contains the ten starter clips plus Lift. Press Page Up from the first clip twice in the compact Windows editor to reach the last clip via Setup. Lift.gif is the 48-frame export.

The example is reproducible with `python3 scripts/check-codex.py target/release/luma-mcp --example target/another-lift` from the repository. The destination directory must be new. Adding `--codex /absolute/path/to/codex` routes the same calls through Codex. Each run allocates new project and object IDs.
