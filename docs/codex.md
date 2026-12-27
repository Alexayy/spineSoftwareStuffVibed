# Animate with Codex

Luma exposes an MCP server over standard input and output. It runs locally. Codex can receive the project metadata and previews returned by the tools. Give the server a folder containing only the files you want to share. An empty folder also works.

## Choose a connection

In either mode ask the agent to call `get_capabilities` with `{"skill":"luma-animator"}` and follow the returned `skill.text`. The other built-in names are `luma-texture-cleanup`, `luma-rigging` and `luma-publish`. Use the cleanup guide to check source alpha and compare the edges of a proposed repair before import. See `skills/README.md` at the distribution root for project-local shortcuts, a review workflow and optional integrations.

| Connection | What Codex can do | Who saves |
|---|---|---|
| luma | Open or create a project, import artwork, rig, animate, render previews, save new files and export | Codex can save to a new name in the workspace |
| luma_live | Launch one visible editor, inspect its document, edit, scrub and play clips, undo and redo | You save in that window |

Headless connections expose 62 tools. For a single PNG, ask the agent to follow `luma-rigging` and use [import_cutout](automation.md#cut-one-png-into-registered-parts) to separate the parts and test the reconstructed overlaps. Use `list_documents` and `switch_document` for up to eight open projects. Read the new document ID and revision after each switch. To resume a saved export after a disconnect, follow [job recovery](automation.md#recover-an-interrupted-export). Live connections expose 29 tools and control one visible window.

The two connections are independent. A file opened in both places can diverge. For an interactive session, use the live connection on its own. Neither connection opens a network listener.

## Windows

Extract the entire portable ZIP to a writable folder. Double-click **Connect Codex.cmd** to register the headless server with the Codex CLI. If the CLI is missing or the name is already taken, the script prints configuration instructions. You can instead use PowerShell in the extracted directory to print the settings for your choice of connection.

```powershell
.\luma-mcp.exe --codex-config --workspace .\Workspace
.\luma-mcp.exe --codex-config --live-stdio .\Workspace\Beacon.rigproj
```

Paste the chosen block into your Codex `config.toml`, normally under `%USERPROFILE%\.codex`. If that server name exists, update the existing block once. Restart the client or start a fresh session. If you move the folder, regenerate the paths.

## Linux

From the extracted archive, register one of the following. From a source checkout, build with `cargo build --locked --release --workspace` first. Source builds can omit the sample path to launch the built-in Beacon demo.

```sh
bash scripts/connect-codex.sh
bash scripts/connect-codex.sh --live-stdio
```

The first command uses the Workspace directory alongside the executables. Pass a different existing folder as the first argument to use your own artwork. The second command takes an optional project path. The script checks for an existing registration and uses the CLI to add a new one. To print a block for manual setup, run `./luma-mcp --codex-config --workspace ./Workspace` or `./luma-mcp --codex-config --live-stdio` from the binary directory.

## First animation

Try this prompt in a fresh Codex session with **luma** enabled.

> Use Luma. Open Beacon.rigproj from the workspace. Find the root control. Draft a one-second looping clip called Lift at 24 fps with a smooth rise of 30 pixels by frame 12 and a return to rest at frame 24. Check the contact sheet and loop seam. Commit the reviewed draft once, then save a new Lift.rigproj. Leave the original untouched. Show me the preview and report the saved revision.

For **luma_live**, try this in the visible editor.

> Use Luma Live on the current document. Inspect its rig and available motion recipes. Draft a short wave if the rig supports it. Otherwise animate one named bone with a gentle rotation and return to rest. Review the draft, then commit it and play the new clip in the editor. Leave saving to me.

### How the tools fit together

1. Use `get_status` to see whether a document is open. In headless mode call `list_workspace` to discover supported artwork, audio and project files. Each entry names the tool that opens or imports it. Use `open_project` or `create_project` if necessary.
2. Call `get_animation_context` for exact names, semantic roles, available clips and a revision guard. Use `draft_rig` for a hierarchy or binding changes.
3. Call `draft_animation` with a recipe or named keys. Time defaults to seconds. Supplying `fps` changes the default to frames. Read the returned diagnostics and inspect the PNG. A draft leaves the document unchanged.
4. Pass the returned `commit` object unchanged to `commit_draft`. If another edit has intervened, refresh the context and draft again. One commit becomes one undo operation.
5. Use `review_animation` to check the result. In a live window, call `show_animation` with the latest `document_id`, `expected_revision`, clip name and `play` set to true. To pause on a frame, give `at` and `fps` and omit `play`.
6. For a saved file in headless mode, call `save_project` with the latest guard and a new filename ending in `.rigproj`. An in-memory commit by itself does not survive server exit.

See [artist-tools.md](artist-tools.md) for JSON examples and [automation.md](automation.md) for tool schemas, audit configuration, export budgets and live access. The server also provides the resource `luma://guide/animation`.

## Troubleshooting and verification

- Use `codex mcp list` to inspect registrations. To remove a connection use `codex mcp remove luma` or `codex mcp remove luma_live`.
- For `EDITOR_BUSY`, finish or cancel the drag or unkeyed pose in the editor first. If a clip name is ambiguous, pass its ID from the current context.
- When files cannot be found, use a filename directly inside the configured workspace. Absolute paths, subdirectories, hidden files and symlinks are denied.
- Run `python3 scripts/check-codex.py target/release/luma-mcp` from the checkout for a direct protocol check. Add `--codex /absolute/path/to/codex` to exercise an installed Codex app server with an isolated configuration. The test sends explicit tool calls and needs no model turn. It animates Beacon with a two-second wave and lift, checks both PNG previews, commits the draft, saves, lists, reopens, renders a GIF, exports a runtime bundle and checks its readable and binary forms with the CLI. Add `--example NEW_FOLDER` to keep Lift.rigproj, Lift.gif and Lift-review.png. It requires Python 3.11 or later and a Codex version exposing the app server tool-call method.
