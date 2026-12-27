# Using Luma with an agent

Use the four general skills together or independently. Each skill, including both optional examples, applies the twelve principles of animation to its part of the work.

| Task | Local instructions | MCP resource |
|---|---|---|
| Diagnose alpha defects, recover outlines and verify masks | [luma-texture-cleanup](luma-texture-cleanup/SKILL.md) | `luma://skills/luma-texture-cleanup` |
| Separate flat art, repair overlaps, bind and test joints | [luma-rigging](luma-rigging/SKILL.md) | `luma://skills/luma-rigging` |
| Animate, inspect, compare and revise takes | [luma-animator](luma-animator/SKILL.md) | `luma://skills/luma-animator` |
| Verify, export and hand off files | [luma-publish](luma-publish/SKILL.md) | `luma://skills/luma-publish` |

## Connect once

Use a local client that can launch an MCP stdio process. In the Windows portable folder, **Connect Codex.cmd** registers the headless server when the Codex CLI is on PATH. On Linux run `bash scripts/connect-codex.sh`. Both can print Codex settings for manual configuration. Keep the extracted folder in place.

For another MCP client, use the absolute path to `luma-mcp.exe` on Windows or `luma-mcp` on Linux. Supply three separate arguments, `--stdio`, `--workspace` and an existing artwork folder's absolute path. Put input files directly in that folder. Include only the projects you intend to share. For a visible editor launch `luma-studio` with `--live-stdio` and an optional project path. The operator saves in that window.

## Choose how the agent reads the skills

- **MCP resources.** Ask the agent to read the URI for its task. All four general skills are built into the server and available before a project opens.
- **Tools only.** Ask the agent to call `get_capabilities` with `{"skill":"luma-animator"}` and follow `skill.text`. Omit the argument to list `skills`. An older server may lack this field.
- **Codex shortcuts.** Copy the desired skill directories into the working project's `.agents/skills/`. For example, the file should be `.agents/skills/luma-animator/SKILL.md`. Open Codex in that project and use `$luma-animator`. This step is optional. Connecting MCP does not install skills globally.
- **File access.** Point the agent at the individual `SKILL.md` files. Performing edits requires access to Luma through MCP or a suitable local CLI. A chat that can only read files cannot operate your editor.

## First session

For a single illustration, put the full PNG directly in the headless workspace. If outlines look damaged, start with the source and keep a copy for comparison.

> Use luma-texture-cleanup on character.png. Check the alpha on light and dark backgrounds. Preserve fine ink and intentional gaps between fingers. Show the same detail before and after at native size and game scale. Keep the original intact.

A vision-capable agent can then inspect the chosen image, choose seams and send polygons to `import_cutout`. Luma crops and registers the layers and fills explicitly selected hidden areas.

> Use luma-rigging on my character.png. Separate only the parts that move independently, reconstruct the hidden surfaces and bind them. Test the joints in extreme poses. Show me where you added pixels, compare the repaired poses with the original and save a new editable project.

Try the demo in the portable headless workspace.

> Use Luma. Read luma-animator. Open Beacon.rigproj and make a one-second, 24 fps floating loop. Give the head a small delayed reaction. Check all twelve principles, show the key poses and save a new Float-v01.rigproj for review. Keep the original intact.

> Keep the timing, reduce the vertical movement by a third, and show both takes at matching times. Save the revision as a new project.

> I approve the second take. Use luma-publish to export just that clip as a transparent sheet and give the next agent its file paths, timing and setup anchor.

For a review-only request, ask for a draft without a commit. A draft expires within ten minutes. Save a new editable copy and a preview for a review that spans sessions. Watch playback as well as inspecting poses to judge rhythm and acting.

For a specific costume, record the skin ID and use it for both preview and export. Omitting the skin selects the base appearance. The `looping` flag requests a seam check. Set repetition in the receiving player.

## Optional project examples

Copy only the skills needed in each agent's project, or tell the agent to read the named file directly.

1. [sts2-animation](optional/sts2-animation/SKILL.md) adds a combat brief, review step and handoff format. Give the animation agent the Luma connection and existing artwork.
2. [sts2-godot-integration](optional/sts2-godot-integration/SKILL.md) consumes approved sheets and the handoff using a separately connected Godot agent. Share the actual export folders and JSON across machines. Luma's temporary preview links work only in the original session.

Unpacking these files starts no agents or game projects. The operator decides which skills to use and when to deliver a reviewed take.
