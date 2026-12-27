# 0002   Rendering, portable projects and editor access

Decision recorded on 26 December 2026.

## Viewport

The native GTK4 shell supports movable tabs, two dock regions and a floating group. The desktop starts with the reference CPU rasterizer and probes a Vulkan device asynchronously through wgpu 27. The [GPU backend](../../crates/gpu/src/lib.rs) bins the same evaluated draw packets into tiles and composites them in order in a WGSL compute shader. It reuses uploaded image buffers and output storage. Cairo draws editor overlays. Readback for GTK presentation is synchronous. Hardware timing, memory pressure and driver recovery still require tests.

The default ignores software Vulkan devices. Set `LUMA_RENDERER=vulkan` to permit them for testing or `LUMA_RENDERER=cpu` to disable the probe. The viewport falls back to the CPU on initialization and render errors. Headless exports use the CPU for deterministic comparisons. The [pixel test](../../crates/gpu/tests/vulkan.rs) compares CPU and Vulkan channels with tolerance one on the supplied synthetic inputs.

## Versioning

Portable project schema 2 declares the clock and indexes decoded event sound by digest. A bounded decoder runs on explicit import. Reopening loads the embedded pixels and samples without consulting external paths. The legacy reader has a rendered reference fixture. The runtime package, pose snapshots, clip bundles and profiles keep separate versions. See the [format contract](../formats.md).

## Local control

The CLI, headless MCP and editor share the command boundary. On Linux an explicitly launched editor can serve its initial document over inherited standard streams or through a private named session. Both modes queue requests onto GTK's main loop. The editor retains ownership of document validation and undo. Live clients cannot invoke filesystem tools. Headless clients operate below an approved root. The [control guide](../automation.md) describes the protocol limits and tests.

The source registry was unreachable and the local crate cache lacked rmcp. The bounded stdio implementation remains a subset. SDK migration and broader host testing remain open. There is no network listener.
