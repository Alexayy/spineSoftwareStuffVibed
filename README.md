# Luma Studio

Luma Studio is a native Rust editor for skeletal 2D animation with a Linux GTK workspace and a compact portable Windows x64 edition. Build a rig from layered artwork, animate it, inspect the result and publish media or a runtime bundle. The desktop, CLI and local MCP server share a document command engine.

![Beacon's Wave animation rendered by Luma](docs/beacon-wave.gif)

## Portable downloads

Download an archive and its matching `.sha256` from [GitHub Releases](https://github.com/Alexayy/spineSoftwareStuffVibed/releases/latest). Extract the whole archive to a writable folder. Both editions include the CLI, MCP server, sample projects, playback tools and engine adapters.

| System | Archive | Launch |
|---|---|---|
| Windows 10 or 11 x64 | `Luma-<version>-Windows-x64.zip` | Double-click `luma-studio.exe` |
| Linux x86_64, glibc 2.39 or newer | `luma-<version>-x86_64-unknown-linux-gnu-portable.tar.gz` | Run `./luma-studio` inside the extracted folder |

On Windows, compare `Get-FileHash .\Luma-*-Windows-x64.zip` with the matching checksum file. On Linux, run `sha256sum -c luma-*-portable.tar.gz.sha256` before extracting. The Linux build bundles GTK and its linked libraries. It uses the system loader, glibc, GCC and C++ runtime libraries, fonts, graphics drivers and an X11 or Wayland session. Optional audio and video tools are listed below.

## Windows without an installer

The built-in rig opens without any external files. Use Ctrl+I to import PSD layers or multiple PNG and JPEG files, W to paint a mesh and G to open the transform graph. The archive also contains the CLI, MCP server, a sample project, the Godot and Unity adapters and a Codex connection script. See [Windows controls and limits](docs/windows.md) and [Codex setup](docs/codex.md).

To rebuild the compact edition with MSVC, run `python scripts/package-windows.py` from the repository on x64 Windows with Rust and Python 3.11+. Use the [portable Windows workflow](.github/workflows/windows-portable.yml) to run the extracted binaries on Windows. On Linux with Rust 1.100, rust-src, Clang and llvm-dlltool, use `bash scripts/windows/cross.sh`, build the host CLI with `cargo build --release --locked -p luma-automation --bins` and run `python3 scripts/package-windows.py --cross`. The cross build uses a small x64 entry point and system import definitions. Run `python3 scripts/check-windows.py target/Luma-*-Windows-x64.zip --host-cli target/release/luma-cli` to verify the archive and sample on Linux. See the [separate GTK workflow](docs/windows-gtk.md) for packaging the full desktop on a Windows runner.

## Build and launch on Linux

Use stable Rust 1.100 or later, Cargo, a C toolchain, pkg-config and GTK 4.10 or later with development headers. On Ubuntu or Linux Mint with a suitable GTK version, install the build dependencies with `sudo apt install build-essential pkg-config libgtk-4-dev`. Run these commands from the repository root in a graphical session.

```sh
pkg-config --modversion gtk4
cargo build --release --locked --workspace
target/release/luma-studio
```

The editor opens **Beacon** with ten clips, a weighted scarf and an alternate skin. Pass `--new` for an empty rig or a `.rigproj` path to open a project. For a headless build without GTK, run `cargo build --release --locked -p luma-automation -p luma-runtime`. Add `--offline` to Cargo commands when the toolchain and dependencies are cached.

### Optional host components

| Component | Use |
|---|---|
| Vulkan driver | The viewport starts on the CPU and tries hardware Vulkan in the background. Set `LUMA_RENDERER=cpu` to stay on CPU or `LUMA_RENDERER=vulkan` to allow software Vulkan as well. Failures fall back to the CPU. Offline exports use the CPU renderer. |
| `/usr/bin/ffmpeg` | Imports WAV, MP3 and OGG cues and encodes MOV and AVI. Available codecs depend on the host build. |
| `/usr/bin/paplay` | Monitors event sound through PulseAudio or PipeWire Pulse. On Ubuntu and Mint the package is `pulseaudio-utils`. |
| Godot 4 | Runs the sampled player and live GDExtension with the shared evaluator. |
| Python 3 | Builds the Linux archive and runs the Godot integration script. |

### Rebuild and verify a release

On Ubuntu 24.04 x86_64 with the build dependencies, `libgtk-4-common` and `libglib2.0-bin`, run the following. The package step records the exact distribution libraries, source package versions and licenses. Set `LUMA_CHECK_DESKTOP=1` for a graphical smoke test.

```sh
python3 scripts/package-linux.py --portable
bash scripts/check-package.sh target/luma-*-portable.tar.gz
```

Omit `--portable` for a smaller archive that uses system GTK. Use `python3 scripts/publish-release.py target --check` to validate a local pair of Windows and portable Linux archives without publishing.

The [build workflow](.github/workflows/ci.yml) tests both platforms on pull requests and pushes to the default branch. A successful default branch build publishes the stable workspace version from `Cargo.toml` as `v<version>` once. Later builds keep that release intact and upload fresh workflow artifacts. To publish the next version, bump the workspace version and update `Cargo.lock` together. A matching version tag or manual run from the default branch can also trigger publication. The [full Windows GTK edition](docs/windows-gtk.md) has a separate manual build.

## Make your first edit

1. Choose **Wave**, press **Space** to play and pause, then click the timeline ruler. Scroll to zoom, middle drag to pan and press **F** to fit.
2. Select a joint or right-click overlapping artwork to choose a target. Drag with **Move** or **Rotate**. **Auto key** commits on release. With it off, press **K** to commit staged transforms. Escape or seeking discards the staged pose.
3. Drag a key along the timeline. In **Graph**, edit scalar, color or deformation components and their Bézier handles. Press Enter to apply numeric fields. Use **Ctrl+Z** to undo and **Ctrl+Y** to redo.
4. Enable **View → Trails** to inspect motion or open **Preview** with **Ctrl+P** to test queues, reverse playback and transitions on an independent snapshot.
5. Save with **Ctrl+S**. In **Publish**, choose a profile and a new output directory.

![Luma Studio editing Beacon in the native Linux window](docs/workspace.png)

| Guide | What to try next |
|---|---|
| [Authoring and workspace](docs/authoring.md) | Stage multiple rigs, reposition pivots in Setup, import PNG, JPEG or layered PSD, link event sounds, arrange docked and floating tabs and customize shortcuts. |
| [Project browser](docs/browser.md) | Search across entity types, inspect setup diagnostics, follow dependencies and organize clips into folders. |
| [Meshes and skins](docs/mesh.md) | Trace geometry, edit UVs, paint weights, animate deformation and set up masks, hit shapes and skin variants. |
| [Timeline and curves](docs/timeline.md) | Filter tracks, retime ranges and edit curves on a rational frame grid. |
| [Motion inspection](docs/trails.md) | Compare a keyed pose with an edit, switch between image, outline and silhouette ghosts and inspect joint and vertex velocities. |
| [Editable animation](docs/motions.md) | Generate motion from recipes, transfer clips by semantic roles and reuse poses. |
| [Evaluation and playback](docs/evaluation.md) | Understand transforms, solvers, event timing and player performance. |

### Projects and recovery

The editor writes `.rigproj` **v2** archives with embedded PNG artwork, 48 kHz stereo PCM cues, a revision and an explicit timebase of 120,000 ticks per second. The initial authoring grid is 30 fps. Existing v1 projects open directly. To migrate a separate copy, run `target/release/luma-cli migrate old.rigproj new.rigproj --dry-run`, then repeat with `--create`. Choose an unused destination.

Saves check the existing revision and retain a `.rigproj.bak` backup. **Projects → Browse recovery** opens a snapshot as a copy. Recovery captures committed edits every 120 seconds by default. Adjust the interval in **View**. Copies live under `$XDG_DATA_HOME/luma-studio/recovery` or `~/.local/share/luma-studio/recovery`.

Share poses, clips and recipes with `.rigpose`, `.rigclip` and `.rigpreset.json`. Reuse `.rigexport.json` profiles for runtime packages, image sequences, sheets, packed atlases, GIF, APNG, layered PSD, MOV and AVI. **Include sounds** enables a video mix or runtime PCM sidecars. The [format guide](docs/formats.md) describes limits and a restricted import path for publicly exported Spine 3.8.x, 4.1.x and 4.2.x JSON subsets and text atlases. Private editor projects are unsupported.

## Try Beacon headlessly

After building the workspace, run these commands in one shell. Each export needs a fresh destination.

```sh
work=$(mktemp -d)
cli="$PWD/target/release/luma-cli"
"$cli" demo "$work/beacon.rigproj"
"$cli" inspect "$work/beacon.rigproj" --summary
"$cli" render "$work/beacon.rigproj" "$work/frame.png" --size 512 --ticks 30000
"$cli" sheet "$work/beacon.rigproj" "$work/sheet.png" --frames 8 --size 192
"$cli" export "$work/beacon.rigproj" "$work/runtime"
"$cli" verify "$work/runtime"
cargo run --release --locked -p luma-runtime --example player -- "$work/runtime" Walk
```

### Live game integration

The [Godot GDExtension](docs/godot.md#live-player) and [Unity component](docs/unity.md) load runtime bundles, evaluate motion on demand, mix tracks and accept IK target positions. Both use the [Rust bridge](crates/bridge/src/lib.rs). The archives include the native library in `adapters/godot` and Unity scripts and shader in `adapters/unity`. A source build uses `cargo build --locked --release -p luma-bridge`.

### Sampled Godot 4 player

The [Godot adapter](docs/godot.md) compiles one rig at 1 to 120 fps. It includes authored skins by default. Use `--skin`, `--clip` or `--base-only` to limit the selection. The player supports independent skins, queues, event delivery, phase-preserving clip changes, reverse playback, sample stepping, sockets and hit testing. The viewer has a scrubber and playback controls. Live IK, arbitrary skin stacks and layer mixing require the native evaluator.

With `godot` on PATH, continue in the same shell. The compiler creates `playback.rigpose.json` once per fresh bundle. Packaged builds can substitute `./luma-player` and `./luma-godot` for the Cargo example commands through the final `--`.

```sh
cargo run --release --locked -p luma-runtime --example godot -- "$work/runtime" 30
godot --headless --path adapters/godot --script res://smoke.gd -- "$work/runtime"
godot --path adapters/godot -- "$work/runtime"
```

## Connect a local agent

The [agent skills](skills/README.md) cover texture cleanup, rigging, animation review using all twelve principles and verified exports. Read them through MCP resources, through `get_capabilities` with a `skill` argument, or from the bundled Markdown files. Project examples in `skills/optional` stay separate from the built-in guides.

For Codex, see [connection instructions and two example prompts](docs/codex.md). From the Linux archive, run `bash scripts/connect-codex.sh` for file-based editing or `bash scripts/connect-codex.sh --live-stdio` to let Codex open and animate a visible editor. On Windows, the archive includes `Connect Codex.cmd`. The [artist guide](docs/artist-tools.md) covers how to draft by name, inspect a preview and commit one undoable change. In a live window, `show_animation` selects a clip and scrubs or starts playback.

Starting from a single PNG? Use [luma-texture-cleanup](skills/luma-texture-cleanup/SKILL.md) to check for pinholes, fringing and broken outlines before cutting. A vision-capable agent can plan the cuts and hidden overlaps using [luma-rigging](skills/luma-rigging/SKILL.md). The headless [import_cutout tool](docs/automation.md#cut-one-png-into-registered-parts) applies the supplied masks, extends specified surfaces and keeps the pieces aligned for rigging. Inspect the repaired joints in motion.

The MCP catalog offers 62 headless tools and 29 live tools. A headless session keeps up to eight projects open with separate histories and one active document. Save before starting a recoverable image or profile export. See [interrupted export recovery](docs/automation.md#recover-an-interrupted-export). For stdio, point the server at an existing private directory containing only the projects and artwork the client may access. Replace both absolute paths.

```json
{
  "command": "/absolute/path/to/target/release/luma-mcp",
  "args": ["--stdio", "--workspace", "/absolute/path/to/artwork"]
}
```

The [automation guide](docs/automation.md) covers the protocol subset, tool discovery, typed command batches, guarded saves, visual review, job cancellation and opt-in live sessions. Run `cargo test --locked -p luma-automation --test automation headless_authoring_preview_and_runtime_parity` for a complete client workflow.

To let a client start its own visible Linux editor, use `luma-studio` as the command with `["--new", "--live-stdio"]` as the arguments. Only that window shares its document and history. The client cannot open or save files. Disconnecting leaves the window open. To test in a graphical session, run `python3 scripts/check-live.py target/release/luma-studio`.

The [Lift example](examples/README.md) was made with the Codex app server and the Luma tools. Open [Lift.rigproj](examples/Lift.rigproj), choose Lift and press Space. See [the two-second export](examples/Lift.gif). The check script can reproduce the workflow from a fresh project.

## Architecture

| Component | Responsibility |
|---|---|
| [luma-core](crates/core/src/lib.rs) | Typed IDs, validation, transforms, animation, solvers, player and draw batches |
| [luma-document](crates/document/src/lib.rs) | Atomic edits, revisions, dry runs, history, motion reuse and fixtures |
| [luma-io](crates/io/src/lib.rs) | Project migration, import, CPU rendering, publishing and media |
| [luma-gpu](crates/gpu/src/lib.rs) | Tiled Vulkan viewport renderer |
| [luma-runtime](crates/runtime/src/lib.rs) | Independent JSON and binary loaders, atlas validation and adapter examples |
| [luma-automation](crates/automation/src/lib.rs) | CLI, stdio JSON-RPC and local editor access |
| [luma-bridge](crates/bridge/src/lib.rs) | Godot GDExtension and C ABI for Unity and other hosts |
| [luma-portable](crates/portable/src/main.rs) | Compact Win64 editing, native file dialogs, playback and live MCP |
| [luma-studio](src/main.rs) | GTK4 workspace, tools, preview and background file operations |

## Verification

The [import reliability guide](docs/quality.md) covers deterministic PSD, skeleton JSON, atlas, PNG and JPEG checks and replay of a single case. The default sweep runs with the workspace tests.

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --all-targets
cargo test --release --locked -p luma-core benchmark_player -- --ignored --nocapture
cargo test --release --locked -p luma-studio benchmark_timeline -- --ignored --nocapture
cargo test --release --locked -p luma-gpu --test performance -- --ignored --nocapture
```

The optional command `python3 scripts/check-live.py target/release/luma-studio --check-recovery` starts a disposable project, waits for the default autosave and terminates that test process. It verifies the manual file and reopens the snapshot with the adjacent CLI.

Run the native smoke tests separately in a graphical session so each process initializes GTK on its own test thread.

```sh
(
  set -e
  for test in native_workspace_actions native_project_browser native_recipe_preview native_runtime_preview native_art_review native_physics_form_round_trips_every_axis
  do
    cargo test --locked -p luma-studio "$test" -- --ignored --test-threads=1
  done
)
```

Run the optional integration checks when the corresponding host components are available.

```sh
# Vulkan 1.1 or later, including Mesa lavapipe
cargo test --locked -p luma-gpu --test vulkan -- --ignored

# FFmpeg with WAV, MP3, Vorbis and PNG codecs
cargo test --locked -p luma-io --test audio -- --ignored

# Permission to bind a private Unix socket
cargo test --locked -p luma-automation --test automation live_bridge_checks_the_current_editor_revision_and_history -- --ignored

# Public skeleton JSON import, rendered output and native bundles
python3 scripts/check-interchange.py --self-test --cli target/release/luma-cli

# Godot 4 with cached Rust dependencies
python3 adapters/godot/check.py
```

[Implementation status](docs/IMPLEMENTATION_STATUS.md) tracks 46 main requirements and ten workspace details, including outstanding hardware, platform and interoperability checks. See the [native foundation](docs/adr/0001-native-foundation.md), [renderer and format decisions](docs/adr/0002-rendering-and-projects.md), [plan](docs/PLAN.md), [dependency notices](THIRD_PARTY_NOTICES.md) and [original specification](Native_2D_Skeletal_Animation_Studio_Spec.md).
