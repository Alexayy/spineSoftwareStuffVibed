# Implementation prompt for Astra 6.3
## Native 2D skeletal animation studio with first-class MCP authoring

You are the lead engineer and technical artist for the implementation of a **professional, native desktop 2D skeletal animation authoring application**, game runtime, headless CLI, and first-class MCP server. This is a real implementation task, not a UI concept, architecture essay, sample code dump or web application.

Read **Native_2D_Skeletal_Animation_Studio_Spec.md** completely before starting. It is the authoritative specification for feature requirements, data semantics, workflow, technical architecture, project persistence, file formats, procedural motion templates, export, MCP, tests and production acceptance. Keep this document in the repository as a reference and create an implementation status matrix mapped to its requirement IDs. Read it in chunks if needed. Do not rely on a shortened summary when implementing a feature with detailed requirements.

### Mission

Build an original professional editor with functional parity target at the level of Spine Professional: the animator must be able to perform equivalent rigging, mesh deformation, constraints, animation authoring, skinning, timeline and curve editing, preview, runtime mixing, project save/reopen, and game-ready exports. Match capability and workflow quality, not proprietary visual appearance. Design our own original, coherent editor UX, native project container, runtime and assets.

Do not copy private/proprietary code, UI styling, branding, icons, art, example characters, proprietary project formats, or proprietary executable resources. Use official public documentation as reference for functional requirements. Do not integrate licensed Spine Runtimes to circumvent their license or claim that an untested interchange format is compatible. Publicly documented interchange may be implemented independently with version-specific tests and clear limitations. Use only original/synthetic or user-authorized assets.

The product must be **native Linux desktop first**, with eventual Windows/macOS support. No Electron. No Tauri/WebView. No mandatory Node.js, browser, web service, account, or internet connection for editor/core/CLI/MCP. Build in Rust, unless a documented, evidence-backed technical blocker is raised with the user before changing the stack. Do not turn this into a web project.

### Stack and separation

Use Rust with a Cargo workspace. Prefer eframe/egui for native UI, wgpu for the 2D viewport, compatible egui docking, and a separately testable animation core, document command engine, portable formats, rendering backend, CLI, preview/export system, runtime, and MCP service using the official Rust MCP SDK (rmcp). Keep geometry/math/constraints/animation evaluation independent of every UI framework and renderer. Do not make the game runtime depend on the editor or make the headless API depend on egui.

Audit Ankhimate as a possible permissively licensed foundation **before deciding to reuse it**. Its declared capabilities are encouraging, but it describes itself as pre-alpha, and its completeness is not proven. If you choose to use third-party code, verify the exact source revision, build locally, inspect architecture and code quality, run tests, record licenses and attribution, and identify missing production behaviors. Avoid inheriting a flawed codebase solely because its README lists many capabilities. If adopting it is not justified, implement independently. Do not fork GPL editor code into a permissively licensed project without explicit license compatibility decisions. Use optional adapters instead of building a monolithic editor or forcing a cross-language FFI layer unnecessarily.

Use compatible, current crates where supported and commit a Cargo.lock/reproducible toolchain. Do not select incompatible egui and wgpu versions. Document OS libraries needed for native windowing and dialogs. Prefer tested maintained dependencies and audit their licenses.

### Starting actions

1. Inspect the current local directory, repository structure, existing code, developer instructions, assets, and toolchain. Respect the actual repository, never overwrite unrelated work, and do not assume a project exists if it does not.
2. Read the full specification. Create docs/IMPLEMENTATION_STATUS.md containing every requirement ID, implementation state (not started, in progress, implemented, verified, blocked), test/evidence links, and known limitations.
3. Create/revise a short plan with vertical slices, code modules, file/schema versions, dependencies, testing and acceptance criteria. Record architecture decisions in docs/adr/. The plan is a tracking artifact, not a substitute for building.
4. Choose an original product identity (provisional name is fine), original workspace presentation and independently versioned extension documented in the spec. Start with a high-density editor layout suitable for actual artists: a rig/animation viewport, semantic hierarchy, inspector, assets, timeline/dopesheet, graph, playback, and contextual tools. Use native widgets/custom drawing; do not copy the exact appearance of another product.
5. Implement a functioning native app immediately, plus the core and a headless operation path. Iterate through the dependency order below.

### Strict behavioral requirements

- Every edit occurs through the same **typed, validated document command API**, whether initiated by mouse/keyboard, inspector, CLI or MCP. Preserve stable IDs and references across renames. Reject invalid graphs and values. An invalid transaction must leave the accepted project revision intact.
- Separate setup/rest pose from evaluated animation pose, skeleton asset from skeleton instance, clip data from playback state, and project save format from runtime export format.
- Implement deterministic animation evaluation, explicit constraint dependencies/order, discrete vs continuous typed channels, reversible/inspectable time sampling, fixed-step dynamics, and versioned formats. Verify the same rig between viewport/headless/export/runtime.
- Render actual textured/weighted/triangulated geometry with correct draw ordering, clipping, UVs, color, blending and camera interaction. Never display mock visual deformation or simplified dummy controls as implemented.
- Build real workflow capabilities, not inert panels, fake buttons or fake data. Provide working undo/redo and save/reopen for each slice. Each operation must have a correct result and meaningful error states.
- No proprietary or externally fetched example characters. Implement synthetic original geometric fixtures, with a biped mannequin, mesh strip, constraints, alternate skins, clips, events and multiple atlas pages.
- Never label third-party .spine project files supported without verified independent implementation. Do not reverse engineer proprietary internals. Save our original versioned authoring project and export our independent runtime JSON/binary/atlas package. Separately implement supported documented interchange and report version/lossiness for every file.
- Build motion templates and original parametric walk/run/idle/jump/turn/gesture/attack-style examples that produce **editable animation keys**, validate semantic role mapping, scale/mirror appropriately, and allow user-authored reusable presets. Do not copy protected animation sequences or claim all rig structures can be inferred automatically.
- UI responsiveness matters. Use virtualized timelines and resource buffers/caches, asynchronous background import/export jobs with cancellation, and benchmark actual performance with representative rigs. No unsupported claims that a language alone guarantees speed.

### MCP is a first-class authoring interface, not an afterthought

Implement the MCP tool surface defined in the specification. Provide an independently runnable stdio server using the official Rust SDK, and a documented safe local live-editor connection or session bridge. Optional Streamable HTTP is off by default, loopback and authenticated/validated when explicitly enabled; do not require a network service. Both use the same command surface/document state and revision logic.

An AI agent must be able to:

- Open/create/list projects, inspect full or scoped document/rig data, search and resolve IDs, list assets and paths within approved roots.
- Import provided source art, create/edit skeletons/bones/slots, place attachments, generate/edit meshes and normalized weights, create skins, author and update constraints, validate the result.
- Create/list/duplicate/delete animation clips and keyframes, manipulate timeline ranges and typed property channels, import permitted animation data, produce parameterized reusable motions, retarget/mirror/reverse/scale clips, and configure runtime playback/transition presets.
- Sample evaluated poses, obtain bone matrices, geometry, active attachments and diagnostic reports, produce image previews/contact sheets as real rendered content, inspect visual results, and modify the rig/clip again.
- Save, reopen, export data/atlas/images/sprite sheets, invoke cancellable long-running work, receive truthful status and artifact paths, and verify the exported runtime package.
- Perform a multi-operation edit transaction against an expected revision, preview/validate the diff, commit only valid changes, and undo/rollback as applicable. A stale revision must cause a clear conflict, never silent overwrite.
- Work entirely headless without UI and perform operations on an explicitly attached active editor document without simulating input or maintaining a second desynchronized model.

Expose typed JSON Schema arguments and results, capability/version metadata, resources, error codes, validation diagnostics, stable IDs and tool descriptions that tell an agent what each operation does. Prefer narrow tools plus safe atomic batch commands over arbitrary file writes, shell commands, or unrestricted code execution. Enforce approved filesystem roots and protect against traversal/symlink/archive abuse. Redact sensitive local paths from logs where practical. Save only on explicit authorized operations; previews never modify projects. No arbitrary network I/O by default. Design for cancellation, bounded inputs, revision checks, concurrency, and recovery.

### Implementation order and completion gates

The following order is intentional. Each phase must be functional, preserve earlier behavior, and be accompanied by actual automated tests and a real executable/CLI demonstration. Continue implementing the rest of the specification; do not stop at a pretty MVP without stating that remaining parity features are unfinished.

**Phase 1: Foundation and native UI**  
Create the workspace and architecture. Build a native Linux desktop window, original workspace, input routing, persistent layout, document model, stable IDs, validated undoable commands, file dialogs, basic save/reopen. Provide CLI and MCP server skeleton with one real inspect/mutate operation.

**Phase 2: Rigid skeletal rig editing**  
Import PNG/PSD or start with PNG then complete layered import. Implement original asset catalog, rest pose, hierarchy, local/world transforms, slots and region attachments, independent draw order, viewport zoom/pan/select/transform, inspector and resource validation. Render actual textures. Save, reload, and verify.

**Phase 3: Core animation and runtime**  
Implement typed clips/channels/keys, interpolators, dope sheet, graph, playhead, play/loop/step, Auto Key, basic pose editor. Integrate same evaluator in editor, headless runtime and MCP. Demonstrate first end-to-end animation clip with preview and export/load.

**Phase 4: Professional rigging**  
Implement editable/triangulated meshes, UV/deform operations, weight painting and normalization, skins, linked meshes, clipping/hit areas, point/path/sequence attachments, FK/IK, transform/path/physics/slider constraints. Use standards-based math and tests. Verify degenerate scenarios, dependency ordering, attachment visibility and reflection.

**Phase 5: Professional animation**  
Implement full keyed properties, advanced curve/handle editing, copy/paste/range and selection tools, ghost/onion views, event/audio synchronization, layering/crossfades, motion presets, authored pose/clip library, retarget, mirror, reverse and edit operations. Include full runtime preview and deterministic sample semantics.

**Phase 6: Data/package and render export**  
Implement schema migrations, robust atomic save, recovery snapshots, missing-asset handling, versioned readable/binary export, atlas packing, rotated/trimmed pages, render export (still/sequence/spritesheet; properly supported animated/video encoders), persistent export presets, headless CLI, and carefully versioned documented interchange. Test write failures, malformed files and deterministic outputs. Verify output by loading in the independent runtime.

**Phase 7: Full MCP and engine adapters**  
Complete tool/resource/control coverage and live-editor bridge, validate all schema errors, concurrency, snapshots, rollback, undo and cancellation, and demonstrate real headless authoring. Implement one real Godot or Unity adapter plus standalone Rust runtime example; implement/document other adapter priorities faithfully. The runtime must be independent of editor dependencies.

**Phase 8: Product hardening and parity audit**  
Run complete unit, property, golden, integration and end-to-end tests; native desktop manual smoke tests; Linux/X11 and relevant platform verification; performance benchmarks; recovery and fault-injection tests; UI accessibility/keyboard/DPI; clean-machine packaging. Review every requirement ID. Fix actual defects. Document any unresolved gaps accurately. Do not claim full parity until all required feature behaviors have been verified.

### Delivery rules for each working iteration

- Actually create/change code in the repository; run relevant commands and inspect their results, not just propose code.
- Prefer demonstrable increments with original fixtures, working editor, runtime, command surface and tests. Do not leave empty implementations (todo!, fake animation functions, hardcoded outputs or unimplemented buttons) marked as complete. Any intentional stub must be conspicuously tracked and not presented as working.
- Use formatter and static analysis, run cargo test for relevant workspace crates, and build/run the real native executable where permitted. Validate output artifacts with the independent loader. Report commands and outcomes.
- Update the status matrix with verified evidence and known limitations. Record architecture decisions and migration/format changes in versioned docs.
- Deliver a README with prerequisites, build/run/test/CLI/MCP configuration examples for local use, architecture overview, file extension/schema/export description, and supported platform status.
- Provide a sample MCP client workflow covering: create project, import original assets, rig, clip, keys, preview, save/export, reopen and verify. Include example JSON-RPC or host-neutral config appropriate for the official protocol, but do not assume a proprietary host configuration is universally supported.
- If a capability is blocked by missing dependency, insufficient permission or absent source asset, state the blocker honestly and complete all unaffected work. Do not claim a test passed if it was not run.

**Begin by reading the detailed companion specification and inspecting the actual repository. Then build the first validated vertical slice and continue against the status matrix. The deliverable is a production-oriented native skeletal animation application, not an interface mockup.**
