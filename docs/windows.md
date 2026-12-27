# Luma Studio for Windows x64

Launch **luma-studio.exe** directly on Windows 10 or 11 x64. The editor needs no installer, administrator privileges or local Rust setup. It starts with the Beacon robot. Press Space to preview a clip. Try **Generate motion → Wave**, then **File → Save** to keep an editable project. The executable is unsigned.

The ZIP includes the same editor, the CLI, the MCP server, `luma-player.exe`, `luma-godot.exe`, **Connect Codex.cmd**, engine adapters, a project workspace and examples. Extract the whole folder to use these extras. Open **Examples → Lift.rigproj** and choose Lift to compare the motion with **Lift.gif**.

## Start from your artwork

1. Choose **File → New blank**. Select the root and press B for a child bone. Set its name, length and motion role under **Rig**. The role is how generators find joints such as `pelvis`, `torso` and `head`.
2. Press Ctrl+I or drop PSD, PNG or JPEG files onto the canvas. The dialog accepts multiple files. Inspect the names, sizes and import notes. Apply attaches the whole batch to the selected bone in one undo step. PSD support covers [8-bit RGB raster layers](formats.md). Keep your original for group masks, adjustment layers and effects.
3. Press Home to edit the setup pose. Drag a joint to move it or its tip to rotate. Use the wheel to zoom, the middle button to pan and F to fit. H toggles the skeleton. Up and Down select a bone. Tab changes the selected component. F3 or a click on a numeric inspector value opens precise entry. F2 shows selection details.
4. Use the bracket keys or the layer area in the inspector to select a slot independently of the bone. **Layers** changes draw order, opacity, appearance and blend mode. In a clip, order, opacity and attachment switches create keys. The blend mode belongs to setup. Add alternate PNG or JPEG art to a slot, create or select a named skin, then cycle its mapping. S switches skins.
5. Choose a visible region and use **Mesh** to trace its outline or make a grid. Select a bone and paint over the surface. Blue vertices have low influence from the selected bone and warm vertices have high influence. W toggles painting. Cycle Add, Subtract, Replace and Smooth from the menu. Strength sets the target weight in Replace mode. Escape cancels a drag. Each completed stroke is one undo step.

To convert a public skeleton export, choose **File → Import exported skeleton JSON**. Keep PNGs beside the JSON or in its images subfolder. For packed textures use the JSON with atlas option and choose the matching atlas text. Review the report before switching. The importer opens a new unsaved copy. See [supported subsets](formats.md#importing-public-runtime-exports).

## Build and edit motion

- Mark an independent bone as a target in **Rig**. Select the driven bone for one-bone IK, or the end bone of a two-bone chain. The same menu can add physics, change the constraint mix and key numeric parameters in a clip.
- Press N to create a clip. Use Page Up and Page Down to switch clips. **Animation** lets you set duration, reverse or mirror a copy, add events, and exchange poses, motion clips and presets.
- Scrub or press Left and Right to step at 24 fps. K keys the selected bone. Delete removes that bone's keys at this time. Use comma and period to jump between keys on the current component.
- Press G for the graph of the selected transform component. Click empty space to add a key. Drag a key to retime it and change its value. Click a key to inspect the outgoing segment. E cycles easing for new keys. **Animation → Apply current easing to segment** updates an existing segment. Drag the Bézier handles for finer control. **Smooth channel** sets automatic tangents.
- Ctrl+Z and Ctrl+Y undo and redo. Ctrl+S saves, checking the previous snapshot before replacement. Ctrl+Shift+S saves under a new name. **File → New window** opens an independent process. **Add another rig** keeps both rigs in one project. R switches rigs.

## Recovery and publishing

Every minute the editor checks for committed changes and writes a recovery copy in `%TEMP%\LumaStudio\Recovery` on a background thread. After a crash, choose **File → Open a recovery copy**. Save the recovered project under a new name. A clean save or intentional discard removes the current window's checkpoint. Windows can clean temporary files. Keep regular project backups.

**Export** writes a transparent PNG frame, runtime bundle, image sequence, sheet, packed atlas, GIF, APNG, layered PSD, MOV or AVI. For sequences, set frame count, pixel size and physics preroll, or choose a saved `.rigexport.json` profile. Use a fresh output directory. Sequence and runtime jobs render a snapshot of the chosen revision while editing continues. Cancel the active export in the same menu. PSD export writes frames as raster layers. Save a `.rigproj` to retain rigging and keys.

Audio import and movie encoding need FFmpeg. Put a trusted ffmpeg.exe with the editor or set LUMA_FFMPEG to its absolute path. Enable movie audio in **Export** to mix event sounds into MOV and AVI. The compact interface does not play back event audio.

## Connect Codex and games

Open `skills/README.md` in the extracted Windows folder for a first session and optional project skills. The server exposes texture cleanup, rigging, animation and publishing guidance to MCP clients without a global install.

Run **Connect Codex.cmd** for a headless server. Use [codex.md](codex.md) for a visible live editor or manual registration and [artist-tools.md](artist-tools.md) for example workflows. The single EXE also accepts `--stdio --workspace DIRECTORY` and `--live-stdio`. The game adapters share the library in **adapters/godot**. Follow [godot.md](godot.md) or [unity.md](unity.md).

## Verification and remaining differences

The portable edition uses the shared Rust evaluator, reference renderer and command history. Detailed graph component editing, dock layouts, the full mesh topology panels, staged multi-actor preview, audio monitoring and some solver controls remain richer in the GTK workspace. Opening, importing, saving and rendering a single frame are synchronous. Windows uses a custom-drawn viewport with native menus, dialogs, keyboard alternatives and per-monitor scaling. Check assistive technology and mixed DPI on real displays.

The packaged `--check-window` command exercises drawing, a mesh stroke, capture, history and graph input on a hidden Windows test window. Windows CI also exercises the extracted CLI and both MCP modes. The local Linux cross-build checks the PE binaries, DLL imports and package integrity. It cannot certify Windows launch or interactive behavior.
