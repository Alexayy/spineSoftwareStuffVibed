# Windows GTK desktop build

This optional build packages the full GTK4 editor from [src/main.rs](../src/main.rs) for x64 Windows, together with its CLI, local MCP server, runtime examples and supporting files. It has its own ZIP and build directory. The separate portable Windows application uses its own build process.

**Verification status.** The Windows job requires an online Windows runner. Linux checks cover script syntax, PE import parsing and dependency traversal. The complete Windows build, desktop launch, relocation and live-edit tests still require a successful Windows run.

## Run the optional workflow

Once the [Windows GTK desktop workflow](../.github/workflows/windows-gtk.yml) is on the default branch, choose **Actions → Windows GTK desktop → Run workflow** in GitHub. It runs only on manual dispatch. The job installs a UCRT64 toolchain on a Windows runner, builds the locked Rust workspace packages, executes authoring tests and checks a fresh extraction of the bundle. A successful run uploads the unsigned ZIP and its SHA-256 sidecar as the **luma-windows-gtk-x64** artifact. The job has read access to repository contents and does not publish a release.

Extract the artifact, then extract the contained distribution ZIP to a user-writable directory. Keep its directory structure intact. Double-click **Luma Studio.cmd** to open Beacon. From a Command Prompt in that directory you can also run the following.

```bat
"Luma Studio.cmd" --new
bin\luma-cli.exe --help
bin\luma-mcp.exe --codex-config --live-stdio
```

The launcher sets process-local resource paths and rebuilds the GdkPixbuf loader index if plugins are present. Run it once after moving the directory. Codex configuration output refers to the adjacent editor executable. Live sessions on Windows use **stdio**. The private named socket transport is Linux-specific.

## Build locally

Use an up-to-date [MSYS2 UCRT64 environment](https://www.msys2.org/docs/environments/) on x64 Windows. Open the UCRT64 shell and run the following from the repository root. Use LF line endings for shell scripts. Rust must meet the workspace minimum of 1.100, with host triple `x86_64-pc-windows-gnu`. The build uses [UCRT64 Rust](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-rust) and [GTK4](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-gtk4) from the same installation.

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-{binutils,gcc,rust,python,pkgconf,gtk4,librsvg,adwaita-icon-theme,shared-mime-info}
bash scripts/windows/gtk.sh
```

The [build script](../scripts/windows/gtk.sh) uses `target/windows-gtk-build` for Cargo output. On success, look under `target/windows-gtk` for `luma-<version>-windows-gtk-x64.zip` and `.zip.sha256`. Compare the sidecar to the result of PowerShell's `Get-FileHash -Algorithm SHA256` on the ZIP before extraction.

## What the package checks

- The [packager](../scripts/windows/gtk-package.py) inspects PE imports with GNU objdump. It starts from all five application executables, any loader helpers and GTK, GIO and pixbuf module DLLs. Each newly included UCRT64 DLL is scanned recursively. Unresolved non-system imports stop packaging. System32 libraries and Windows API sets stay on the host. See `dlls.json` for the resulting graph.
- The bundle includes compiled GSettings schemas, icon themes, MIME data, available localization and font configuration files, and installed runtime modules. It records installed package versions in `msys2-packages.txt`, the Rust dependency inventory in `licenses/cargo.json`, available crate license files in `licenses/rust` and the installed UCRT64 notices in `share/licenses`. Review third-party redistribution obligations before distributing a build.
- A staging ZIP is unpacked to a different directory with a space in its path. The smoke test limits PATH to the extracted binaries and Windows system folders. It invokes the launcher, creates and validates a project, renders a PNG, exports and verifies a runtime bundle, runs the Rust player and Godot stream compiler, and checks live configuration output. The [live editor test](../scripts/check-live.py) launches GTK, applies and reverses edits over stdio, and starts playback. Only a successful smoke test promotes the ZIP to the output directory.
- The runner requests CPU rendering. Hardware acceleration, native file dialogs, monitor scaling, sound hardware and clean-machine behavior need separate checks. The Linux-specific FFmpeg and paplay paths are unavailable on standard Windows installations. The bundle excludes external media tools and the Godot engine.

Run `python scripts/windows/gtk-package.py --self-test` on any platform to check case-insensitive import resolution, transitive dependencies, cycles, system libraries, missing imports and rejection of path-bearing names. This test runs without GTK or a Windows toolchain.
