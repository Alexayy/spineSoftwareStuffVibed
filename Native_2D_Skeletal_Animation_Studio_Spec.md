# Native 2D Skeletal Animation Studio
## Product, engine, authoring, interoperability, and AI/MCP engineering specification

**Research snapshot:** 2026-12-26  
**Target implementation agent:** Astra 6.3  
**Status:** implementation specification, not a claim that the product has been built  
**Target platform:** native Linux desktop first (Linux Mint, X11), then Windows and macOS  
**Reference capability level:** Spine Professional, as documented by Esoteric Software's public 4.3-era documentation and current feature comparison.  
**Working product name:** Skeletal Studio. Use a new product name before release; this name and file extensions are provisional engineering choices.

---

## Reading map

- **Part I:** Product goal, how the application works end to end, 46 requirement IDs and baseline decisions.
- **Part II:** Native workspace and editor tools, project hierarchy, bones, slots, attachment geometry, mesh topology, weight painting, skins, IK/transform/path/physics/slider constraints and tests.
- **Part III:** Animation authoring, timelines/curves, layered playback, motion presets and retargeting, native save/recovery, file extensions, interoperability, texture packing, export and CLI.
- **Part IV:** Rust renderer/runtime architecture, first-class MCP server, tool/resource schemas, transactional editing, AI animation workflow, security and observability.
- **Part V:** Test fixtures, implementation milestones, release gates, benchmarks and references.

## Part I: Product scope and authoritative parity checklist

### 1. Mission and interpretation of parity

Build a professional, fully native, offline-capable **2D skeletal animation authoring application**, independent 2D animation engine/runtime, CLI/headless renderer, and first-class Model Context Protocol (MCP) server. The product should cover the same classes of practical tasks as Spine Professional, including its advanced rigging and animation workflows, with its own interface, implementation, assets, project format, runtime API and brand.

The aspiration is **functional parity**, not imitation of proprietary visual identity or a byte-for-byte copy of the Spine editor. An artist who can rig and animate a production character in a professional skeletal animation editor should be able to accomplish equivalent work here. Match the capabilities, precision, editing semantics, authoring productivity, runtime behavior, and output quality through original implementation and documented acceptance tests.

Do not copy protected source code, private formats, original sample characters, icons, fonts, illustrations, exact screen styling, branded assets or executable resources. Do not reverse engineer a proprietary project container or depend on official Spine Runtimes to bypass their license. The official [Spine Runtimes License Agreement](https://en.esotericsoftware.com/spine-runtimes-license) specifically restricts substitute authoring products targeting those runtimes. Preserve the option to implement explicitly documented, independently tested data interchange where legally and technically appropriate, using an independent runtime. Interoperability is not a license to use or distribute proprietary runtime code.

#### Required outcomes

1. An animator can import layered character art, create a rig, mesh and weight it, create skins and constraints, author motion clips, preview blends, save and reopen the full document, and export to a game.
2. A game developer can load exported data independently of the editor, create multiple instances, control their pose, play named animations/layers, receive events, and obtain rendering data.
3. An AI agent can inspect and modify the real document model, generate original animation clips, evaluate poses and obtain visual previews, run validations and export animations through MCP with or without any visible desktop window.
4. Every operation has a real implementation and a tested result. A visible button, toolbar, checkbox, MCP tool declaration, README bullet, or serialization field does not count as complete until its behavior is exercised.
5. The application opens and runs locally without a browser engine, Electron, Tauri/WebView, or mandatory cloud service. No Node.js runtime is required for the native editor or core workflow. Optional developer tooling does not become a production runtime dependency.

### 2. Evidence and terminology

The public [Spine feature comparison](https://us.esotericsoftware.com/spine-purchase), [overview of editing features](https://esotericsoftware.com/spine-in-depth?lang=en), [official editor documentation](https://esotericsoftware.com/spine-user-guide), [runtime terminology](https://esotericsoftware.com/spine-runtime-terminology), [runtime animation application](https://en.esotericsoftware.com/spine-applying-animations), [export documentation](https://esotericsoftware.com/spine-export), and [changelog](https://esotericsoftware.com/spine-changelog) are reference sources for capability requirements. The public changelog documents 4.3-series releases. Pin specific external format versions in compatibility tests; do not assume all formats or versions are mutually compatible. Re-check the documentation on implementation day.

Throughout this document:

- **Reference behavior** summarizes publicly documented concepts, not proprietary source implementation.
- **Required implementation** specifies our independent application.
- **Acceptance** describes a reproducible test or user-visible outcome.
- **Extension** is our additional capability rather than a claim that Spine implements it in the same manner.
- **Setup pose** means the rig's authored rest/reference state, not an animation at time zero.
- **Pose** means mutable evaluated state of a skeleton at a particular instant. The bind/setup pose stays immutable during animation playback.
- **Skeleton asset** means immutable or versioned structural/model data; a **skeleton instance** is the mutable runtime pose and playback state.
- **Attachment** means drawable or auxiliary geometry/data associated with a slot; an image file is an asset, not a bone.
- **Animation clip** is stateless sampled timeline data; a **player** holds current time, transitions, tracks, events and physics state per instance.
- **Document** contains authoring-only information, assets, editable rigs, clips and settings. **Runtime package** carries validated compiled data and atlases required by a consuming engine.

Never equate a project file with an exported skeleton file, or a viewport texture with the animation model.

### 3. The complete end-to-end workflow

1. Create/open a document. Choose units, canvas coordinates, time/grid settings and resource paths. Import separated PNGs or layered PSD/other supported images. Preserve source-layer identities, positions and alpha.
2. In **Rig workspace**, create and organize a hierarchy of bones with a named root. Position joints in the rest pose, attach slots and assign art. Adjust pivot, draw order, tint, rotation and scale; configure constraint order and target bones.
3. Convert chosen attachments to triangulated meshes. Place vertices along articulation regions, set UVs, bind bone influences and normalize weights. Paint and smooth weights, edit geometry, preview poses and correct deformation.
4. Build skins, slot alternatives, linked meshes, clipping, hit areas, markers and reusable control roles. Configure IK, transform, path, physics and slider-like animation-driving constraints. Validate dependency cycles and dangling references.
5. Enter **Animation workspace**. Create or load a clip; set playhead, manipulate controls, create explicit keys or use Auto Key, add events, attachments, draw order, color and deformation channels. Adjust timing in a dope sheet and values/easing in a graph.
6. Scrub, loop, step, view onion skins/ghosts and compare poses. Use animation preview to crossfade and layer clips with independent player instances. Inspect playback at variable frame rates and preview physics behavior.
7. Reuse movement via the project's own motion library and procedural presets. Map semantic bone roles to the actual rig; generate editable keys, not a flat rendered sequence. Use retargeting with validation, then tune artistically.
8. Save the authoring document, with atomic save, undo semantics, recovery snapshots, external/embedded asset policy and schema migration. Reopen to verify no information or assets are lost.
9. Export a versioned runtime package (data and texture atlas), individual image, PNG sequence, sprite sheet or optional video/animated image. Keep saved export presets. CLI and MCP can repeat the same build without UI.
10. Consume the compiled package in a runtime adapter or native runtime. Play, layer and mix animations, receive events, draw deformed attachments, update targets procedurally and apply skins without reopening the editor.

#### Evaluation order (architectural contract)

A robust evaluator is shared by editor, headless preview, exporter and playback runtime:

1. Initialize/reset local properties to setup pose according to the evaluation mode.
2. Sample key tracks using their typed interpolators; evaluate discrete transitions using an explicitly specified boundary rule.
3. Apply animation layers in deterministic order with channel-specific blend semantics. Establish current skin/attachment/draw-order state.
4. Calculate world transforms in hierarchy order, applying coordinate/inheritance rules.
5. Evaluate constraints in a dependency-aware, author-defined order; recalculate dependent bones as needed. Stateful physics runs at a fixed simulation step with an explicit seek/reset policy.
6. Resolve active geometry for slots and skins, transform weighted/deformed vertices, UVs and colors. Build ordered render batches and auxiliary polygons/points; this is independent of rendering API.
7. Submit texture, blend/clipping state and geometry to the selected renderer; draw editor-only overlays separately.
8. Emit playback events only according to time-crossing semantics, not when repeatedly inspecting the same sampled pose. Preview should be able to mute event/audio emission.

The exact blend semantics for each channel, constraint scheduling, numeric specification and fixed-step policy are part of the public runtime contract. Implement tests rather than trusting visual resemblance.

#### System-wide invariant list

- Stable typed entity IDs everywhere; user-visible names are metadata, not reference keys. Renames do not break animation, skins, bindings or constraints.
- No cyclic bone hierarchy; no unresolved asset, attachment, constraint or animation references after a committed mutation.
- Every defined numeric input is finite; reject or constrain invalid values with meaningful diagnostics.
- Data is renderer-independent: editor selection, camera and docking layout never affect exported pose or runtime evaluation.
- Distinguish authoring document revision, runtime package format version, and application version.
- Undo/redo and MCP mutations must pass through one validated document transaction path.
- Structural edits and animation edits use distinct context rules to prevent accidental rest-pose corruption.
- The same evaluated data at the same time, inputs and simulation history produces the same geometry within documented floating-point tolerance, irrespective of desktop/CLI/MCP invocation.
- Output is versioned, reproducible and readable without the editor.

### 4. Target capabilities and parity acceptance map

This matrix is mandatory scope, not a promise all features fit the first milestone. Mark each row in the implementation's feature registry: Not started / Implemented / Verified / Known limitation. A row is Verified only after behavior-level tests and an applicable editor or API workflow pass.

| ID | Capability | Minimum complete verification |
|---|---|---|
| WS-01 | Native windowing and original docking workspace | Editor launches on Linux, resizes, docks panels, restores persisted layout; no web runtime |
| WS-02 | Multi-document / multi-skeleton editing | Two independent skeletons and multiple documents; selection, undo and saves remain isolated |
| WS-03 | Viewport tools | World/screen transforms, zoom under pointer, pan, selection, marquee, gizmos and precise numeric editing |
| WS-04 | Tree, inspector, search, folders | Hierarchical selection, visibility, locking, reparent and safe remove, property binding, filter and favorites |
| WS-05 | Input and usability | Configurable hotkeys, focus routing, context menus, high DPI, file dialogs, drag/drop, keyboard shortcut discoverability |
| RIG-01 | Bone hierarchy | Parent-relative transforms, rest pose, inheritance options, reparent with preserve-world option and cycle rejection |
| RIG-02 | Slots and draw order | Art follows bones while visual order is independently editable and keyable |
| RIG-03 | Region/mesh/linked meshes | Textured attachments, pivot, UV, mesh editing, shared geometry semantics |
| RIG-04 | Mesh generation | Image alpha outline, topology manipulation, triangulation, UV preservation and valid mesh indices |
| RIG-05 | Skin weights | Bind, auto-weight, paint, lock, normalize, smooth, transfer/rebind with valid influences |
| RIG-06 | Skins | Multiple skins with placeholders/variant art; optional skin-specific controls/constraints; same motion clips |
| RIG-07 | Aux attachments | Hit polygons, point markers, clipping, Bézier paths, sequences |
| RIG-08 | IK | One/two/multi-joint chain controls, blend, targets, flip/bend direction, degenerate inputs |
| RIG-09 | Transform constraints | Local/world, relative/absolute, axis mixes and offsets |
| RIG-10 | Path constraints | Path position, spacing, alignment/rotation, closed and open paths |
| RIG-11 | Physics constraints | Secondary motion, parameterized inertia/spring/damping/limits, fixed-step, reset and reproducible seeking |
| RIG-12 | Slider/driver constraints | Drive a clip/pose by an animatable scalar and/or control movement; test mapping and recursion prevention |
| AN-01 | Clip/timeline creation | Named clips, nested clip organization, per-channel keys, duration, playhead, pause and step |
| AN-02 | Dope sheet | Multi-select timing editing, copy/paste, scale/offset, filter, snap, range/overview; large tracks virtualized |
| AN-03 | Graph editor | Time/value curve edits, linear/stepped/cubic curves, tangents, multi-key operations |
| AN-04 | Key editing | Explicit keys, Auto Key, setup-value restore, key deletion and typed interpolation semantics |
| AN-05 | Animation channels | Transform, color/tint, attachment, draw order, mesh deform, selected constraint fields, event and sequence channels |
| AN-06 | Pose tools | Pose manipulation while animating, key set insertion, editable reusable pose snapshots |
| AN-07 | Preview | Ghost/onion frames, loop ranges, audio sync and runtime preview of multiple tracks |
| AN-08 | Mixing | Per-animation transition duration, state queues, track layering, alpha, override/additive policies |
| AN-09 | Motion reuse | Copy/paste/duplicate/mirror/reverse time/retarget clips, semantic role mapping, conflict reporting |
| AN-10 | Original motion presets | Generate an editable idle/walk/run/jump/turn/action clip from parameters and role mappings |
| AN-11 | Runtime events | Event data and time crossing through wrap, seek, crossfade and loop; no double emission |
| IO-01 | Asset import | PNG and other approved raster formats; layered PSD; preserve registration and missing-asset diagnostics |
| IO-02 | Project persistence | Versioned native project container, Save/Save As/Open, roundtrip and migrations |
| IO-03 | Recovery | Dirty-state handling, atomic writes, autosave/recovery, backups, crash recovery and failed-write preservation |
| IO-04 | Runtime data export | Readable JSON and compact binary, validity checks, export settings/version manifest |
| IO-05 | Atlas packing | Multi-page textures, trim/rotate/padding/extrusion/UV metadata and texture settings |
| IO-06 | Rendering export | Single image, PNG/JPEG sequence, sprite sheet; GIF/video where supported by validated encoders |
| IO-07 | Interchange | Import supported documented exported data using original parser; report lossy/unsupported fields; never claim all versions |
| IO-08 | Automation | CLI pack/export/validate/render/import from saved presets, reproducible headless operation |
| RT-01 | Independent runtime | No editor dependency; multiple instances share immutable rig data, maintain independent state |
| RT-02 | Playback API | Load, sample, play, queue, mix, set skin, update target, inspect pose, produce ordered draw batches |
| RT-03 | Runtime adapters | Native Rust example and at least one functional Godot or Unity adapter, then remaining adapters |
| MCP-01 | Discoverability | MCP server exposes accurate typed tools, resources, capability/version metadata and usage hints |
| MCP-02 | Headless authoring | Project, asset, bone/slot/mesh/skin/constraint/clip/keyframe manipulation without UI |
| MCP-03 | Visual self-verification | Pose samples, PNG preview, contact sheets, validation reports and export result |
| MCP-04 | Safety and recovery | Scoped file access, transactions, revision conflict detection, undo, cancellation and error reporting |
| MCP-05 | Live editor control | Same document operations reflected in visible UI without simulating clicks or separate stale models |
| QA-01 | Reliability | Golden/math/render tests, save corruption tests, fuzzing import, deterministic CLI/MCP workflows |
| QA-02 | Performance | Stress rig and timeline benchmark with recorded environment and measurable baseline |

The exact feature details and algorithms in following chapters expand this matrix. Claims of parity require a verification report, not a superficial UI resemblance.

### 5. Initial engineering decisions and format contracts

The following decisions establish an implementable baseline for Astra rather than leaving basic conventions unspecified. They are original product decisions, not statements about private Spine implementation. The detailed chapters may describe alternative approaches; these defaults take precedence until a documented ADR changes them.

| Decision | Initial contract |
|---|---|
| Native platform | Linux Mint/X11 first; native egui/eframe plus wgpu; no mandatory WebView/browser/runtime |
| World / viewport | World units are art pixels by default with configurable import scale, X right, Y up, positive rotation CCW; screen coordinates Y down, conversion through camera only |
| Time | Signed 64-bit integer ticks, 120,000 ticks per second, nonnegative authored key times, rational FPS metadata; authoring default 30 fps, independent render FPS; explicit subframe rounding |
| Core data | Typed IDs as stable UUID-like opaque identifiers persisted in project; compile to dense indices for runtime; names not IDs |
| Math | Authoring/evaluation use explicit affine transform convention and sufficient precision; reference math tested with high precision, GPU buffers use f32 as needed; exact interchange precision documented |
| Native project | Provisional extension .rigproj, ZIP container with original versioned manifest and project model; native authoring data only |
| Editable clip bundle | .rigclip, motion metadata, rig-role mapping, dependencies, tracks and key data; explicit remapping when imported |
| Motion template | .rigpreset.json, versioned procedural parameters or declarative curve recipe; generated motion is editable ordinary keys |
| Export preset | .rigexport.json, input selection, atlas/render target, output schema and encoding parameters |
| Native runtime skeleton | .rig.json (readable) and .rigbin (compact, unique magic/version); runtime data separate from .rigproj |
| Native atlas | .rigatlas.json plus image page files, with original dimensions, trim, rotation, UV metadata, page/sampling/alpha policy |
| Foreign interchange | Documented external JSON/atlas/binary adapter only with explicit version tests and proper license/provenance. Never substitute .spine extension for a new project. External editable .spine internals are out of scope. |
| Save policy | Portable embedded assets by default, optional external linked resources with content hashes and safe relink, atomic save and recovery copies |
| Runtime transport | Render-neutral ordered triangle/auxiliary draw packets plus mutable instance/player and events. Renderer and editor never own canonical pose math. |
| MCP | Native rmcp process, stdio initially, safe live-document bridge; optional Streamable HTTP only if explicitly enabled; same commands and validation throughout. |
| License | Prefer MIT or Apache-2.0 for original project; audit and record all dependency and asset licenses before distributing. |

Illustrative portable project archive layout (initial paths, exact schemas published in repository):

- manifest.json: magic/format ID, schema_version, minimum_reader_version, application version, project ID, timestamps and integrity metadata.
- document.json: authoritative authored rig, skeletons, bone/slot/constraint definitions, programmable property channels, mesh topology, textures/assets IDs, clips, skin mappings and export configuration.
- assets/index.json: metadata and content hashes, media type, original name and bounds, embedded/linked policy and relative locations.
- assets/blobs/<content-hash>.<validated-extension>: actual original art/audio when embedded. Deduplicate identical content; never use unvalidated filenames as archive paths.
- optional motion/ and profiles/ entries for user-authored motion templates and export presets, with schema and IDs.
- optional preview assets and editor metadata: explicitly non-authoritative, discard/rebuild when stale; no cached pose or renderer state may silently become document definitions.

Native runtime package example: output directory containing a versioned package manifest, skeleton data in the selected format, atlas manifest and all referenced pages, optional authorized audio, and export provenance. Write to temporary staging and publish only after validating completeness. For deterministic builds, distinguish reproducible content hash from timestamps/build metadata. Do not put absolute application-specific file paths into runtime packages.

#### Motion recipe contract and original algorithm baseline

Predefined animations are a first-class feature of this project, not assumed to be universal for every possible rig. Each recipe advertises its required/optional semantic roles, input parameter schema, whether it loops, coordinate convention, timing/phase landmarks, emitted property channels, and validation metrics. Recipe generation is separate from the authored clip and can be previewed before a commit. Implement versioned deterministic recipes first; the user/agent can edit generated keys ordinarily.

Suggested initial algorithm family (original):

- Idle/breathing: subtle periodic torso/head offsets with configurable amplitude and cycle, optional secondary motion and blink event/attachment keys. Keep exact periodic end pose for looping.
- Walk and run: normalized gait phase 0..1, alternating left/right stance and swing intervals, configurable cadence/stride/vertical pelvis motion, opposing arm rotation and planted/swing foot target trajectories. Generate target paths, solve IK to preserve contacts as allowed by joint limits, convert samples to sparse editable keys, calculate seam and foot-slip metrics. Root motion optionally remains in-place or moves the root by explicit stride distance. Do not combine both representations by accident.
- Jump: parameterized anticipation, launch, airborne apex, descent and landing/recovery. Use a tunable trajectory and pose landmarks; optional foot contacts and event markers. Define clip versus runtime physics ownership so the authored root movement is not applied twice.
- Turn, wave, simple swing/cast, recoil and reaction: authored semantic phases (prepare, action, recover), easing, role-target rotations and optional secondary offsets. No library of copied motion data.
- Nonhumanoid/extensions: support an explicit quadruped/tail/wing/prop role schema, not forced biped mapping. Generic pose/curve creation remains available for any rig.

MCP exposes the recipe's parameter schema, asks for or proposes explicit role mapping, generates a draft clip without persistence, validates it, renders inexpensive representative frames/contact sheet and returns inspectable keys/metrics. Commit the selected draft as one undoable revision or generate a named new clip. A model can iteratively alter parameter values or key values, sample again and commit. If necessary roles are missing, present partial result or fail with actionable mapping diagnostics rather than guessing.

## Part II: Functional specification of workspace, skeleton authoring, rigging and constraints

**Reference scope:** behavior documented for Spine Professional, reviewed against public Esoteric Software documentation on 2026-12-26. This is a functional benchmark, not a request to duplicate proprietary artwork, source code, branding, theme, icons, precise panel arrangement, or an exact visual interface. Implement the algorithms independently. Where an implementation approach is proposed below, it is a design decision for this project rather than a claim about Spine's private implementation.

### 1. Editor workspace and authoring state

**Observed workflow.** A project can contain multiple independently animatable skeletons. Rig definition and animation authoring are separate modes. Setup creates and changes the rest configuration and structural entities; animation authoring edits time-dependent poses and keys. There is an interactive 2D viewport, hierarchical object browser, properties controls, specialist panels for animation curves, keys, mesh weights, and other tasks. Views can be resized and rearranged. Pan/zoom, numeric transforms, selection, undo and redo are indispensable daily operations. Reference: [Basic Concepts](https://en.esotericsoftware.com/spine-basic-concepts), [First Steps](https://esotericsoftware.com/spine-first-steps), [User Interface](https://en.esotericsoftware.com/spine-ui), [Skeletons](https://us.esotericsoftware.com/spine-skeletons), [Tools](https://esotericsoftware.com/spine-tools/).

**Requirements.** Use an original native desktop layout, a persistent dock graph, and a unified document-command system rather than duplicating an existing product's layout. UI state is not runtime data. The WS-DETAIL IDs in the following table refine the authoritative parity registry in Part I rather than replacing its requirement IDs.

| ID | Capability | Acceptance behavior |
|---|---|---|
| WS-DETAIL-01 | Project and document manager | New/open/recent/save/save-as/import/export, unsaved indicators, per-document selection, multiple skeletons, close confirmation and recovery. |
| WS-DETAIL-02 | Rig mode | Bone hierarchy, asset placement and geometry editing mutate setup data through commands, never animation preview data. |
| WS-DETAIL-03 | Animate mode | Select animation, time, frame and pose; edit animatable properties and key them without silently changing bind/rest data. Structural operations must be unavailable or explicitly routed to rig mode. |
| WS-DETAIL-04 | Viewport | Continuous high-DPI 2D rendering, pan, cursor-anchored zoom, frame selected/all, 100% scale, optional grid, axes, rulers, checkerboard/solid backgrounds, reference artwork, diagnostics, bone and attachment visibility toggles. |
| WS-DETAIL-05 | Selection | Click, additive and subtractive selection, marquee, clear, select parent/children, select similar, hierarchical filtering/search, stable-ID selection surviving rename/reorder, selection synchronization with properties and timeline. |
| WS-DETAIL-06 | Transform controls | Translate, rotate, scale, two-axis shear, bone creation, bone length, pivots, constraints handles, numeric fields supporting relative arithmetic entry, fine adjustment, snapping, multi-object transforms and local/parent/world coordinate inspection. |
| WS-DETAIL-07 | Hierarchy browser | Show skeletons, bones, slots, attachments, individual skins, animations and constraints through intuitive searchable views. Create, duplicate, rename, remove, reorder, reparent, filter, collapse, lock, and hide; reveal selected object's dependencies. Distinguish visual hiding from runtime state/export exclusion. |
| WS-DETAIL-08 | Properties and specialists | Typed value editor, transform channels, attachments, draw sequence, constraints, asset library, skins, geometry, weights, timeline, graph, animation library, event and audio panels, preview, history, diagnostics and export. All commands are discoverable, with keyboard/mouse shortcuts and tooltips. |
| WS-DETAIL-09 | Workspace customization | Split, resize, tab and optionally detach panels; save named layout presets; restore defaults; persist preferences outside the rig file. Use original visual styling and accessible focus/shortcuts. |
| WS-DETAIL-10 | Interactive responsiveness | Use a shared render/document snapshot; update in response to viewport and transport activity; idle without needless simulation. Defer expensive geometry and asset decoding jobs, report progress and preserve undo boundaries. |

**Suggested workflow (functional, not a reproduction of existing interface):** import layered art into asset library; arrange parts in a rig's rest pose; create a root and hierarchical articulated joints; assign renderable attachments to ordered channels; add alternates/skins; convert bendable art to meshes and bind weights; add controls and constraints; validate the rig; author animation clips with timeline and curve editing; preview runtime mixing and skins; save project and export runtime or raster deliverables.

**Implementation rule:** the editor and headless service must execute the same typed commands and validate the same invariants. Mouse drags generate a preview transaction, then a single undoable commit on mouse-up; cancel reverts. Do not issue hundreds of undo records for pointer samples. A persistent document revision prevents stale agents or UI events from committing against changed state. Selection and camera movements should not dirty animation data.

### 2. Project and rig entity model

The skeleton is an independent character/object rig, not a requirement that all use humanoid topology. Each skeleton contains its own root/descendant hierarchy, draw sequence, attachment definitions, skin tables, constraints, events and clips. Multiple skeletons display in a project-level sequence. The reference editor draws an entire skeleton before the next skeleton; interleaving internal layers across distinct skeletons is not a required baseline. [Skeletons](https://us.esotericsoftware.com/spine-skeletons).

Proposed independent data model:

- `Project`: schema revision, project UUID, metadata, assets, ordered skeleton IDs, project preferences/units, optional authored scene/display transforms, export profiles, animation presets and user metadata.
- `SkeletonDef`: UUID, display name, root bone ID, ordered bones, ordered slots, constraints and order, skin definitions, clips, event declarations, rest configuration, reference-scale value, export visibility and editor display settings.
- `BoneDef`: stable ID, unique runtime name within the skeleton, parent ID (absent only for root), local bind/rest transform, display length, transform inheritance settings, optional skin membership, visual/editor flags and metadata. Keep separate `BonePose` evaluation state.
- `SlotDef`: stable ID, parent bone ID, stable order index/ordered-list membership, default active attachment reference or none, color, optional dark tint/two-color tint, blend mode, optional metadata and display/export settings.
- `AttachmentDef`: tagged variant (`Region`, `Mesh`, `LinkedMesh`, `HitPolygon`, `ClipPolygon`, `CurvePath`, `AnchorPoint`); stable ID; slot ID; optional asset reference; setup shape/local transform/colors; selectability and export flag. Keep separate `AttachmentPose` state where channels can animate.
- `SkinDef`: ID; display/path name; ordered mapping of `(slot ID, logical attachment key)` to concrete attachment ID; required bones and constraints.
- `ConstraintDef`: ID, ordered evaluation priority, typed settings, constrained IDs, target IDs or target slot, source animation if applicable, skin requirements, setup mixes and animation-addressable parameters.
- `RigPose`: dynamic local transforms, computed world affine transforms, active skins/bones, active attachment references, draw order, slot tint/alpha, deformation, constraint state, evaluated event stream and output render packets. Pose is evaluated, not the canonical saved authoring data.

Use typed IDs rather than strings for all internal links. Names are for authoring and external representation. Validate unique IDs, no missing references, one root, acyclic hierarchy, sensible draw order, no linked-mesh cycles, geometry index bounds, finite numeric values and skin dependency completeness before save/export/evaluation. Prefer serialized names plus UUIDs for readable authoring data; compile UUIDs to dense indices for performance. Do not use global mutable UI state as the animation runtime.

### 3. Hierarchy and bone transforms

**Observed model.** A skeleton has one hierarchy root. Bones provide rotation, translation, scale and shear, inherited through parents. The reference has switches for inheritance of rotation, scale and reflection; these can be animated. Bone length is mainly a visual/authoring property except for effects such as IK, path distribution and weighting. Zero-length controls are valid. [Bones](https://esotericsoftware.com/spine-bones). Its transform controls expose local, parent and world coordinate contexts; local rotation can express full turns in animation whereas direction-only world display need not preserve turn count. [Tools](https://esotericsoftware.com/spine-tools/).

**Independent implementation:** adopt a documented right-handed 2D world (x right, y up, CCW angles) and explicit camera conversion to UI screen (y down). Represent transforms as 2×3 affine matrices; store authoring channels in their non-lossy form (unwrapped rotation, signed scales, x/y shear and translation). For ordinary inheritance a reasonable convention is to construct the two matrix column axes from `rotation + shear_x` and `rotation + pi/2 + shear_y` multiplied by signed scales, and set the translation column to local parent-space XY. Compute `world = parent_world × local` for ordinary parent inheritance. Document this independent convention and keep it consistent across import, solver, export, UI and runtime. Decomposition with signed scale/shear is not unique: do not round-trip authoring channels through matrix decomposition during ordinary evaluation. Convert world manipulations using inverse affine operations, reporting singular transforms (e.g. scale exactly zero) without NaNs or corruption. Selectively inheriting parts of a transformed parent's basis is more nuanced than zeroing angle/scale fields: devise mathematically explicit, tested policies for rotation, nonuniform scale and reflection. Do not promise bitwise reference compatibility until verified against lawful sample data.

Operations:

- Root creation; add child, zero-length control or chain; position new child at parent's tip or selected world position. Reparent with selectable preserve-world-pose vs preserve-local values; reject cycles; reject reparent when inverse does not exist unless explicitly resolved. Reparent/duplicate/delete must have clear reports of changed slots/weights/constraints and existing animation references.
- Display bone name, length, origin and direction, editable local X/Y, rotation, X/Y scale, X/Y shear; optional editor color, selection lock, view visibility and optional semantic role (`pelvis`, `foot_left` etc. for retargeting, not a universal naming convention).
- Independent transforms across selections vs group pivot; direct bone-tip and handle manipulation; numeric edit with grid/angle/size snapping; flipping via signed-scale or reflect commands.
- Setup pose editing must offer explicit compensation options to keep child world transforms or attached art stationary, and optional weight-binding refresh to preserve desired rest geometry. On existing animated rigs, warn and allow non-destructive preview of the effects. Avoid silently modifying animation.
- Protect root and essential dependencies; permit controlled cascading removal with preview and undo; no implicit reindexing loss. Maintain animation target channels by stable ID.

**Tests:** one root invariant; reparent A under descendant denied; nested matrices match analytically known transforms; signed scales, rotation crossing 360 and unwrapped multi-turn playback, nonuniform parent scale plus shear; singular parent matrix error; local/parent/world drag produces expected world movement; preserve-world reparent; zero-length target bone; disabled rotation/scale/reflection policy under mixed and negative parent transforms; rest/animated pose separation and exact undo/reapply.

### 4. Slots, draw order and visual compositing

**Observed model.** A slot associates exactly one current attachment (or none) with a bone. A slot is not another transform node. Slots enable independent painter order across the bone hierarchy, group interchangeable images, and supply tint; current attachment and draw order can change over time. [Slots](https://en.esotericsoftware.com/spine-slots), [Basic Concepts](https://en.esotericsoftware.com/spine-basic-concepts). Asset tint can be static at attachment level while slot tint is animated; [Attachments](https://en.esotericsoftware.com/spine-attachments).

**Requirements.** Keep bone traversal order separate from ordered runtime render slots. Allow changing order by moving a selected slot, multiple slots, or via numeric reorder tools. In animation store a discrete draw-order channel keyed to slot IDs; represent it as a validated permutation or stable offsets converted to a permutation. Never sort by texture unless resulting draw order is provably identical. Track each slot's current attachment key independently of active skin, allowing keyframes such as hide/restore, expression, garment, hand/weapon alternative, mouth shape or sequence. If a requested key is absent in current skin, resolve via explicit fallback (default skin then none) with diagnostics. Distinguish hiding an object from viewport selection vs animated invisibility, and export flag vs active drawing.

Render batches must respect painter order, clipping boundaries, alphabet-independent slot order, texture atlas page, transparency, light tint and optional dark tint, normal/additive/multiply/screen blending as supported by the output runtime. Keep a documented straight-alpha versus premultiplied-alpha policy: conversion happens once with consistent shader blend equations; include atlas padding and sampling tests to avoid dark fringes. The editor may display nonrendering metadata attachments for inspection, but exported playback must not draw them by default. Integrate hit-testing in inverse transformed viewport coordinates, newest visible/frontmost selectable object first; allow cycling overlapping candidates and bypassing selection locks deliberately. If transparency-aware picking is enabled, sample texture alpha/geometry rather than selecting transparent bounding rectangles.

**Tests:** foreground slot from one bone overlays middle slot of another and another slot of first bone; reorder while animation active takes effect at correct key; null attachment does not render; independent tint and alpha across slots; two atlas pages with order `page A, page B, page A` must retain visual layering; invisible/locked/reference-only entities behave differently and export exclusions do not leave dangling references.

### 5. Assets, source-image organization and attachment variants

**Reference behavior.** Region art can be created from an image library or layered-image import. The source tree can reference a directory relative to the project or an absolute directory. A region uses its local image placement and texture alias; sequence attachments display numbered same-size images. The region transform itself is setup data, with skeletal motion authored by animating bones. [First Steps](https://esotericsoftware.com/spine-first-steps), [Region Attachments](https://us.esotericsoftware.com/spine-regions), [Attachments](https://en.esotericsoftware.com/spine-attachments).

**Asset subsystem:** accept PNG (RGBA), JPEG (no alpha), layered PSD where parser support is verified, and other explicitly supported formats. Import image folders or file sets, preserve stable IDs, hierarchy, original dimensions, source modification time and content hash. Image replacement updates assets rather than creating new references. Handle missing file, duplicates, Unicode/spaces/case differences, moved project and file-watch refresh; never silently substitute unrelated artwork. Make files portable by storing embedded assets or normalized project-relative paths, with explicit external-reference mode. Provide relink, rename, replace, duplicate, preview, browse, usage search and reload. Import layered image files into independent parts with their original layer offsets/order; offer an original configurable option to create generated slots/bones from layer labels. Treat hidden layers, layer groups, masks, effects and unsupported blending with documented warnings and explicit conversion rather than silently losing visual meaning. Never assume every layered file is equivalent to its flattened render. Import image sequences with explicit order and missing-frame diagnostics. Preserve pixel alignment, center origin, trim offsets, source extent and UV coordinates in asset metadata.

| Attachment | Required representation and editor behavior | Runtime output |
|---|---|---|
| Region | Rectangular textured image, setup local translation/rotation/scale, source image ID, dimensions, static tint, image path/alias, optional numbered frame sequence. Convert to mesh without moving visible art. | Four transformed corners, UVs, two indexed triangles, slot tint and draw order. |
| Mesh | Independently editable polygonal surface, UV and geometry topology, triangular indices, optional skin weights and per-clip FFD channels. | Textured triangles, dynamically evaluated world positions. |
| Linked mesh | Shared canonical topology, UVs, vertex bindings with independently selected texture; explicit option to share source deform timelines. Restrict base behavior to compatible slots/geometry and prevent cycles. | Shared surface definition with own asset/tint and selected deformation policy. |
| Hit polygon | Arbitrary polygon, not merely axis-aligned rectangle. Editable points, optional per-vertex weights and deformation timelines. | World polygon for application hit queries, bounding-volume calculations and game integrations; not visible in ordinary rendering. |
| Clipping polygon | Authored mask outline; optionally weighted/deformed; target first/end slot rule; visual mask-overlay toggles in setup. | Restrict render triangles/fragments over an inclusive interval of draw-order slots. |
| Path curve | Open/closed chained cubic Bézier curve, knots and control handles, optional weights/deform, accurate arc-length mode and reverse direction. | World path sampling, tangents, length and solver access, not visible by default. |
| Point anchor | Location and orientation relative to bone; editable in setup, bind to semantic labels if useful. | World position and angle accessible to effects/projectiles/sockets/other engine-specific logic, not visible by default. |

Public source for all attachment types and general flags: [Attachments](https://en.esotericsoftware.com/spine-attachments); specific behavior: [Meshes](https://en.esotericsoftware.com/spine-meshes), [Bounding Boxes](https://us.esotericsoftware.com/spine-bounding-boxes), [Clipping](https://us.esotericsoftware.com/spine-clipping), [Paths](https://en.esotericsoftware.com/spine-paths). The reference clips slots inclusively until the chosen end, with the clipping attachment's own slot as a special setting meaning end of draw list. In our canonical representation use explicit `None` for end-of-draw-list and normalize imported self-end accordingly.

### 6. Mesh topology, UV editing, deformation and linked meshes

**Observed model.** The public editor supports creating hulls, internal vertices and manual edges, automatic triangulation constrained by artist-selected edges, auto-generation and alpha-aware tracing. Meshes can be concave but not topologically holed in the reference baseline. UV coordinates and posed geometry have distinct editing modes. Linked meshes share surface topology/bindings while using different textures, optionally sharing FFD animation. Changing topology may invalidate weights and deform timelines. [Meshes](https://en.esotericsoftware.com/spine-meshes), [Linked meshes](https://eu.esotericsoftware.com/spine-meshes#Linked-meshes).

**Independent storage and algorithms.** Store stable vertex ID, bind position, normalized UV, optional per-vertex influences, hull vertex sequence, explicit constrained-edge set, triangulated index buffer and geometry revision. Keep setup positions and FFD deltas separate. Use constrained Delaunay triangulation or another robust constrained polygon triangulator; validate simple hull/winding, avoid triangles outside the hull and crossed edges, epsilon-degenerate faces, duplicate vertices, malformed indices. Compute triangle edges as derived topology; preserve user-authored edge constraints and stable selection. A UV-only edit must not change world setup geometry; deform editing moves bind vertices or animated offsets without unintentionally changing UVs. Mesh conversion creates four matching image corners and preserves position/orientation/size. Trace an alpha boundary with independent contour simplification and configurable threshold, padding, concavity/vertex budget; optional grid/internal subdivision; do not claim to reproduce reference app's private trace algorithm. Transparent holes can remain texture transparency at baseline, or be supported by an expanded topology representation later.

Required controls: wireframe, vertex/edge/polygon selection, add/move/delete, split, join, weld duplicate vertices, protected constrained edges, select all/invert/loop, box selection, pivot override, numeric editing, generate initial mesh, isolate, dim texture, show UVs and deformed shape, reset geometry, rebuild triangulation, reverse/flip geometry orientation as appropriate, statistics and winding/degeneracy diagnostics. Support adjusting rest deformation versus time-keyed FFD. Topology operations that can invalidate FFD or weights require explicit destructive change report and undo. Advanced optional migration may transfer weights/FFD to new geometry via spatial/barycentric projection but must report approximation; never pretend an arbitrary topology mutation has lossless old animation compatibility. Linked meshes maintain a single shared geometry owner; an independent copy operation can explicitly break the link.

FFD means per-vertex local deltas authored at clip times; sample interpolated deltas against canonical bind/weighted local coordinates using a consistent documented convention. Store sparse keys or changed ranges compactly, but evaluation must produce full offsets. FFD can be applied to weighted mesh or unweighted vertex geometry according to the documented native-format contract. Avoid interpolation ambiguities: define order of deformation relative to skinning for every attachment type, and test on exported/runtime playback. Region art movement is done by bones or separate visibility/sequence channels, not by secretly writing independent transform animation into a non-animatable region setup transform.

**Tests:** initial quad exactly overlays original image; split mesh into concave hull with forced edge, no invalid/exterior triangles; move UV without moving pose; move bind vertex without move UV; FFD interpolates expected vector at midpoint; linked surface and timeline policy update all intended users only; topology rebuild invalidation warnings; undo restores previous FFD and weights; source image resize optionally remaps UVs vs preserving normalized positions; rendering masked/signed-scale geometry; large mesh with 32-bit indices.

### 7. Weighted skinning, weight painting and weight authoring

Weights are per-vertex influences from bones; weighted meshes, paths, clip polygons and hit polygons can follow multiple bones. The public reference supports binding selected bones, automatic weight assignment, manual direct and brush adjustment, weight visualization, copying weights, smoothing, pruning, welding, influence swapping, locking and refreshing bindings. [Weights](https://eu.esotericsoftware.com/spine-weights), [Meshes](https://en.esotericsoftware.com/spine-meshes).

**Independent mathematical contract:** for mesh vertex `v` in canonical bind rig coordinates, store normalized nonnegative influence weights `w_i` and inverse bind transform `B_i^-1` or the equivalent per-bone local bind positions. For world transforms `W_i(t)`, compute `p(t) = Σ_i w_i W_i(t) B_i^-1 v` for un-deformed linear blend skinning. Extend this explicitly for FFD in the chosen native format (e.g. evaluate deform delta in bind-rig coordinates before applying weighted inverse bind transforms, or per-influence offsets if imported data demands it). Document matrix conventions, coordinate space, weight normalization and sequence; do not assume all imported formats encode the same deltas. Unweighted vertices follow the owning bone transform and attachment geometry. Bind pose must reconstruct the source shape exactly within tolerance. Pin influences and keep track of required active bones. For vertex with zero total valid influence, use explicit fallback/reassign to owner bone or error. Don't normalize by zero. Support signed scales and reflected bones without undefined math.

**Authoring features:** bind from selected mesh/bones; add/remove influence; auto weight using independently implemented distances/heat/geodesic options with transparency/topology considered where useful; manually set exact weights; brush falloff/radius/strength, add, subtract, replace, smooth; heatmap/colors or per-vertex pie representation; select influence; lock bones while remaining unlocked weights fill residual sum; prune negligible weights or optional max influence count; renormalize; mirror/swap bone weight assignments; copy/paste compatible vertices; spatial transfer between surfaces with diagnostics; smooth adjacent vertices without crossing intentional seams; weld coincident weights across attachment seams; bind refresh preserving current rest geometry; preview bending with selection frozen; validation for missing or inactive influences. Use sorted/stable influences and simple sum-tolerance test. Do not clamp authoring to four influences unless export target demands that; support optional export-specific pruning and show effect/error. Provide CPU reference evaluation for correctness/golden tests; optional GPU palette implementation must match within defined tolerance, not replace reference evaluator.

**Tests:** one bone 100% follows rigid transform exactly; two bones half at a simple known transform produce expected midpoint; nonuniform scale/shear and negative axes; editing locked bone preserves locked weight and normalizes others; removing influence auto-fallback; bind rebuild preserves world bind geometry; prune below epsilon and stable sort; mirror left/right maps; FFD+weight and linked meshes; CPU vs GPU output; active skin changes cannot leave required influence invalid; large mesh repeated scrubbing yields no NaN or accumulation.

### 8. Skins and interchangeable appearance

**Reference concept:** animation refers to a logical attachment placeholder, while skins map that placeholder to skin-specific imagery/geometry. Separate skins can be visible simultaneously, with a single active target for editing. Skin membership can activate optional bones and constraints. This can reuse animation with different clothes, equipment or different body proportions. The public editor reports missing skin dependencies. [Skins](https://en.esotericsoftware.com/spine-skins).

**Requirements:** create/duplicate/rename/reorder/remove skins, organize folders, preview a single skin or ordered combination, edit one selected skin, pin/unpin visible skins, optional default skin fallback, placeholder assignment UI, per-skin dependency editing and validation. Canonical skin resolution order is explicit and deterministic (proposed last-priority matching active skin, then default, then none; decide and document). All animation attachment keys should target stable logical slot-placeholder IDs, not image file names. Support replacing outfit textures, linked mesh duplicates and clone/copy deform timelines when compatible. Skin switching activates required bones/constraints, validates that required ancestors and target dependencies remain available. Show warnings for conflicting or missing mappings, missing weights, absent constraint targets, inactive ancestors, or mappings whose geometry doesn't match inherited FFD. Inactive skin control bones should not produce visible output or needless solver work. Different skins may be used to adjust bone proportions via constraints, if dependency rules are met. Preserve authored clip semantics across skin changes; null and default skin behavior must be pre-defined.

**Tests:** same clip drives outfit A and B; switch while clip playing without resetting time; two visible skins resolve conflicts predictably; missing key resolves fallback; linked mesh shared topology survives skin duplication; incomplete ancestor dependency warns and cannot export invalid runtime; removing skin leaves no orphan reference; hidden inactive bone cannot be used by active weighted surface unless activated; animation deform channel resolves only compatible geometry.

### 9. Ordered constraints: evaluation framework

Constraints modify evaluated bone transforms beyond ordinary forward hierarchy. The reference applies an explicit sequence of constraints and allows the order to be edited; applying one before another can yield different results. Per-property influence/mix parameters blend unconstrained and constrained results; some constraints may support values outside 0–100% as documented. [Constraints](https://en.esotericsoftware.com/spine-constraints).

Proposed evaluation: reset a fresh pose to setup values, apply animation sampling and blending, compute initial world matrices in hierarchy order, then run active ordered constraints. Each solver declares its inputs/outputs and skin conditions, reads coherent target world/local state, updates defined local/world transforms and marks affected descendants dirty; resolve dirty dependencies before a subsequent solver needs them. No later naive hierarchy sweep may silently overwrite solver outputs. Distinguish recoverable cyclic dependencies from impossible constraint graphs, provide actionable diagnostics, fail robustly on undefined references and singular matrices. A constraint with zero mix must have no visible effect for channels it controls; no active target or wrong target type should not explode or leave stale previous-frame data. Precision and order must be shared by editor, export, runtime and MCP. Build deterministic ordered tests; don't rely on hash-map iteration order to resolve a pose. Document whether physical-state integration occurs before or within each ordered evaluation step; separate simulation state from deterministic control definition.

### 10. Constraint families

**Inverse kinematics.** The reference supports one-bone aiming and two-bone chain solving with bend direction, stretch, compress (one bone), uniform stretch option, softness (two bone), and FK/IK mix. Constraints have documented restrictions on immediate parent/child chains, descendant target avoidance, nonuniform scale/shear and combinations of softness/stretch. [IK constraints](https://esotericsoftware.com/spine-ik-constraints). Implement independent analytic one-/two-bone solver with robust unreachable-distance handling, documented bending side, target and effector positions, local-space conversions, zero lengths, mirrored side and negative scales. Add general multi-bone solver (FABRIK/CCD) as an optional independent extension; do not replace two-bone semantics with approximate iterative behavior in baseline. Warn about infeasible target, unsupported inheritance, target nested under affected chain and stretch combinations. Use safe clamp/epsilon for cosine-law computation, consistent rotation interpolation, and preserve intended turn direction where defined. Mix is animatable. Tests: reachable and unreachable target, positive/negative bend, zero length, stretch/compression with uniform and nonuniform scaling, softness near max reach, mix 0/1/partial, mirrored limb, grandchild follows solved pose, invalid descendant target.

**Transform copying.** Reference supports copying all or selected components of a source bone's transform to constrained bones, local/world coordinate choices, relative/additive vs absolute behavior, offsets, multiple per-property mixes and match-offset tool; [Transform constraints](https://eu.esotericsoftware.com/spine-transform-constraints). Implement source and list of destinations, local/world flag, relative/absolute mode, position/rotation/scale/shear offsets, independent channel mix, setup offset capture preserving current result. Validate feedback edges, mixed-scale decomposition and reference space explicitly. Tests: exact absolute match, relative additive transform, offset match, independently disabled channels, reflected source, world transform under nonuniform parents, constraint order interaction, target disabled by skin.

**Path constraints.** Public target is a slot whose resolved attachment is a path; ordered bones are spaced along that path. Position can be absolute or percentage, spacing can be based on length/fixed/percent/proportional; rotation modes include tangent, chain, chain-scale, with rotation offset and translation/rotation mix. Open path extrapolation follows endpoint tangent; closed loops wrap. [Path constraints](https://esotericsoftware.com/spine-path-constraints), [Paths](https://en.esotericsoftware.com/spine-paths). Implement cubic Bézier sampling with adaptive subdivision/table and arc-length lookup to support constant-speed parameterization; weighted/deformed path evaluation must invalidate length table when needed. Offer node/handle editor, smooth/corner handles, open/closed toggle, reverse, spacing/position handles, path-length diagnostic. Constraint targets slot by ID, resolves active path from skin/attachment; wrong/non-active path yields clear diagnostic and specified pass-through. Path orientation tangent via derivative or fallback when derivative nearly zero; robust endpoint behavior and wrapping. Chain-scale should preserve connected bones and warn when unsupported parenting makes desired continuity impossible. Test straight and curved path known lengths, speed stability, percentages and fixed spacing, wrap and extrapolation, reverse, zero-length and redundant control points, multiple bones, chain scale, animated deform/weights, attachment switch, mixed constraints.

**Physics and procedural secondary motion.** Public reference simulates stateful bone offsets with inertia, restoring strength, damping, mass, wind, gravity, per-channel controls and keyable mixes. It also supports deterministic time-scrub behavior by re-evaluating from start, distinct from continuously simulating during interactive playback. [Physics constraints](https://esotericsoftware.com/spine-physics-constraints). Implement an independent spring/damper or stable equivalent integrator; no requirement to match proprietary constants internally. Model enable/reset, translation/rotation/scale/shear channel influences, mass/inertia/spring/damping/force settings, offset limits, simulation step frequency, reference scale, keyable mix and optional grouped parameter controls. State belongs to each separate playing skeleton instance, not shared project definition. Deterministic mode must sample physics independent of rendering FPS using fixed step and explicit initial state; permit cached validated checkpoints, but seek, resume, rewind and looping need reproducible policies. Use finite validation, stable integration or bounded substeps, maximum work budget and machine-independent tolerances. Live scrubbing mode may be approximate; clearly distinguish it from authoritative export and MCP snapshot. Tests: identical state for one second at different display frame rates; reset/time scrub not stale; zero mix; force/damping trends; relative bone motion with wind/gravity; invalid zero length for rotation/scale effects; loops; huge time gap bounded without explosion; multiple instances independent; long-run numerical stability.

**Animation-driven slider constraint.** Reference can bind an animation to a control value or map a bone's local/world transform channel and value range to clip frames, with looping, additive and mix controls. [Sliders](https://en.esotericsoftware.com/spine-sliders). Implement `AnimationDriver` constraint: source is explicit frame/time or typed bone property (local/world transform axis); mapping from input range to clip time range; clamp or wrap; apply chosen animation channels additively or override with mix. Time/driver input itself may be keyed. Resolve clip dependencies without recursively evaluating the full main animation graph indefinitely; use a restricted subclip sampler/recursion guard and reject circular references. Define exactly how discrete channels/events/constraints are treated by drivers, support normalized control values, and allow author preview. Test linear input mapping, reversed range, negative clamp/wrap, equal endpoints error, mix 0/1, additive on current pose, source bone driver, independently authored clips, and recursive reference rejected. Add optional semantic pose-control aliases for AI-generated rigs.

### 11. Geometry, rig and constraint validation gates

Before treating feature parity as achieved, deliver executable test fixtures using original geometric characters/assets: articulated arm, two-color clothing skins, flexible rope/path, swappable weapon, expressive face with FFD, physics tail, and a control-to-animation slider. Include simple analytically known shapes and checkerboard textures; no proprietary demo projects or logos. Required test families:

1. Hierarchy, singular transforms, stable IDs, ordering and undo/redo invariants.
2. Editable slots, layered rendering, attachments, asset replacement/relink and skin resolution.
3. Robust polygon validity, triangulation, UV mapping, clipping over draw-order and animated changes, hit point queries and world anchor computation. Clipping test covers concave masks; ensure clip ends on hidden or empty designated slot too. Document handling of overlapping clips rather than guessing the source application's behavior.
4. Bind pose reconstruction, multi-bone weighting, FFD, shared/independent linked-mesh deformation, weight lock and prune, geometry edit migration/undo; GPU/CPU numeric comparison with defined tolerance.
5. Each constraint mode including valid and invalid setups; order-sensitive fixture, dependency sorting, inactive skins, deterministic repeated evaluation and physics time stepping.
6. Real operational workflow acceptance: from fresh project, import layered original artwork, rig/skin, bind, author at least two clips, preview transitions and export; reopen saved project with unchanged canonical model/render snapshots; inspect and manipulate same entities through MCP commands with preview and rollback.

No feature may be marked complete solely because a button exists: the authoring operation, command/undo/redo, saved and reloaded representation, runtime evaluator, export/import semantics and agent-facing API must all work for the claimed baseline. Present unsupported combinations as explicit diagnostics. Prefer fixture manifests and machine-readable capability status over aspirational checklists. Exact compatibility with external file formats is a separate interoperable-adapter milestone, not permission to use official proprietary runtime code.

## Part III: Animation authoring, playback, motion reuse, project persistence, import/export and automation

Research date: 2026-12-26. Scope: independent functional parity with publicly documented Spine Professional behavior, not reproduction of proprietary source code, project binaries, artwork, branding or visually identical UI. References below are official Esoteric Software documentation. Statements about the reference are distinguished from proposed implementation decisions. Exact format revisions and imported data capabilities must be validated with legally usable fixtures; no reliance on the official Spine runtime.

### 1. Animation model and semantics

**Reference behavior.** Spine authors motion by placing timestamped keys for properties of skeleton objects. Between keys it evaluates curves. Animation editing is distinct from setup editing: the rig's rest/setup data is not the same object as the animation's evaluated pose. Bone-transform keys are represented relative to setup transforms, whereas other keyed properties have their own rules. Animations may be organized into folders and the selected animation belongs to a particular skeleton. Folder-qualified animation names may become names exposed to a game runtime.

Sources: [Keys](https://en.esotericsoftware.com/spine-keys), [Animations view](https://en.esotericsoftware.com/spine-animations-view), [JSON export format](https://en.esotericsoftware.com/spine-json-format), [Applying Animations](https://en.esotericsoftware.com/spine-applying-animations).

#### Requirements

- Distinguish persisted **Skeleton Definition** (immutable for playback), **Setup Pose** (editable in rig/setup context), **Animation Clip** (sparse keyed data), **Pose Instance** (mutable evaluated values including world-space transforms), **Playback State** (per live instance: track queues, local times, mix state, physics), and **Authoring State** (selection, current time, transient edits, view modes).
- Never let playback, timeline scrubbing, thumbnail/ghost generation, export or preview mutate the source document or setup pose. The exact same evaluator must serve the desktop viewport, headless renderer, MCP previews and runtime.
- An animation clip has a stable ID, name, folder/category, duration in continuous time, keyed timelines, playback preferences and metadata. Store stable object IDs internally, although interchange adapters may resolve names. Renaming a bone or slot must not break references. Track IDs and key IDs survive sorting, movement and undo/redo.
- A property path is typed, not arbitrary strings: target object ID + property enum + optional component/channel. Design discriminated key types (scalar, vector, color, transform, discrete selection, draw order, sparse vertex deformation, event, constraint parameters) rather than a universal float timeline for everything.
- Bone translation/rotation/scale/shear are stored as offsets/factors relative to setup using explicitly documented transform composition rules. Runtime absolute transform math must agree with independent rigging specification. The editor must expose local, parent and world-space gizmo input, converted to the correct authored coordinate system.
- Keep rotations capable of multiple turns: author a deliberate 0-to-720° spin without automatically turning it into a shortest-path 0° motion. Expose optional rotation normalizing and shortest/long-path tools. Deterministic tests for crossing ±180°, negative scale and inherited reflections.
- Specify before-first-key behavior: an absent channel or a time earlier than its first key must make no inappropriate claim on another track; the setup pose or lower-priority track is retained according to the defined blend mode. On a single standalone clip, before-first-key defaults to setup, after-last-key holds for the authored clip. Distinguish no key, explicit setup-valued key, discrete null attachment, and an empty clip.
- Key timestamps must support subframes. Use a documented canonical time representation (recommended integer high-resolution ticks with a defined rational timebase, or well-tested f64 seconds); avoid layer-by-layer frame quantization. UI frames are a display/snap unit; runtime evaluates continuous time. Specify rounding, canonical key ordering and integer overflow behavior.
- Default timeline authoring at 30 fps, configurable for typical film/pixel animation rates, but rendering/playback FPS is independent. Provide both **preserve frame positions** (change animation speed when timeline FPS changes, compatible with reference) and explicit **preserve seconds / retime frame labels** options with a warning before modifying clips. This avoids accidental mass changes.
- By default clip duration is inferred from the latest time across all information, including deform keys and hidden tracks; optional explicit end marker may exceed last key. When looping at duration 0, avoid modulo-zero; static clips sample pose at 0.
- Enforce time ordering and finite values. Duplicate timestamp per channel may replace one value intentionally, but batches detect conflicts and never silently lose unrelated values. An event timeline may contain multiple simultaneous events with stable order.
- Store editor-only playback repetition independently of runtime queue configuration. A looped exported clip needs an explicit runtime loop setting; don't infer perpetual repetition solely from intended editor preview state.
- A channel should support interpolation per property, and grouped vector keys may still have independent interpolation handles for each component. Switching grouped X/Y or color/alpha representation must preserve evaluated content and report any unavoidable mismatch.

#### Keyable properties acceptance inventory

| Key family | Required behavior |
|---|---|
| Bone transforms | Position X/Y, rotation, scale X/Y, shear; grouped axes or separable axes; appropriate rest-relative offsets; multi-turn rotation |
| Bone inheritance | Discrete inheritance mode where supported; hierarchy structure itself is setup-only |
| Slot appearance | Visible attachment reference or none (discrete), RGBA tint/color/opacity (grouped and separate channels), dark tint/two-color shading where supported |
| Attachment sequence | Indexed frame, rate and mode including hold/once/loop/ping-pong and reverse variants |
| Deformation | Per-vertex offset for unweighted geometry; per-influence offset where supported by the chosen skinning representation; mesh, path, bounding/clipping geometry where valid; topology revision validation |
| Rendering order | Per-clip draw-order key; stable slot-ID permutation or typed offset encoding in export; discrete change; explicit reset to setup order |
| IK constraints | Numeric mix/softness; discrete bend direction, compression/stretch modes as applicable; target not reparented by a pose key |
| Transform constraints | Independent rotation, translation component, scale component and shear mix channels; correct typed domains |
| Path constraints | Position, spacing, rotation and translation mix; domain defined by constraint configuration |
| Physics constraints | Supported simulation parameters (inertia, strength, damping, mass, wind, gravity, mix, reset/teleport event where defined by core); fixed-step evaluation contract |
| Slider-driven pose/deformation | Parameter value controlling time or blend of a referenced clip, quantization and loop rules; no cyclic dependency |
| Events | Timeline trigger ID, parameters, optional audio locator and volume/balance; defaults from event definition with per-key overrides |
| Additional typed channels | Reserved versioned extension mechanism; unknown imported channels become explicit opaque data/warnings, not silently discarded |

Source details: [Keys / keyable properties](https://en.esotericsoftware.com/spine-keys), [Graph](https://esotericsoftware.com/spine-graph), [Physics constraints](https://en.esotericsoftware.com/spine-physics-constraints), [Sliders](https://en.esotericsoftware.com/spine-sliders), [Events](https://en.esotericsoftware.com/spine-events).

Note that an object's **editor-only visibility or isolation flag** must not accidentally become an exported visibility animation. Distinguish actual attachment visibility keys from visual clutter controls.

### 2. Animation authoring and professional timeline tools

**Reference behavior.** Spine offers separate temporal and curve-based editing views, synchronized key selection, a shared timeline, an animation list, auto-keying and explicit keying. The graph's horizontal axis is time, vertical axis is value. Timeline frames are a convenience; interpolation can occur between them. A pose modified without inserting keys is transient. The reference supports shift/ripple temporal edits, cycle offset, relative adjustment of selected keys, clipboard transfer, cleanup and grouping/filtering.

Sources: [Dopesheet](https://en.esotericsoftware.com/spine-dopesheet), [Graph](https://en.esotericsoftware.com/spine-graph), [Keys](https://en.esotericsoftware.com/spine-keys), [Playback](https://en.esotericsoftware.com/spine-playback), [Animating](https://en.esotericsoftware.com/spine-animating), [Animations view](https://en.esotericsoftware.com/spine-animations-view). Support all three established authoring techniques, straight-ahead sequential posing, pose-to-pose major poses followed by in-betweens, and layered passes for different body parts, rather than forcing one tutorial-specific workflow.

#### Animator workflow (implementation contract)

1. Select skeleton and active animation clip, create a new clip or duplicate an existing one. Switch from rig-edit context to animation-edit context; timeline appears.
2. Move to an authoring time; evaluate existing pose using selected clip and optional playback layers. Select one or more bones, slots, constraints or attachments via hierarchy or viewport.
3. Modify pose via transform gizmo or typed numeric input. If auto-key is active, commit only the relevant modified channels as one command when the drag ends. If explicit key mode, mark changed channels as unsaved-to-animation transient pose edits without writing rest pose. Provide a clear distinction among current-time key, no key, transient changed value, and interpolated value.
4. Provide insert/update current property, key all modified, key selected channels, key shown channels / whole current pose; respect per-channel restrictions. When playhead moves while transient edits exist, discard or offer an undoable recovery action, never silently convert them to setup edits.
5. Playback/scrub and inspect motion in viewport. Adjust timings with the dope sheet; adjust values and curve tangents with the curve editor; use repeat, loop range and onion skins to refine motion.
6. Inspect constraints, draw order, skin changes, events, audio alignment and overlapping cycles. Compare clip combinations through runtime-style preview without touching document state.
7. Validate, optionally remove redundant keys and save. Export is a separate action. Clipboard keys, duplication and retiming use atomic document commands suitable for undo, headless CLI and MCP as well as the UI.

#### Dopesheet requirements

- Virtualized hierarchical rows with top-level summary, per-target group and per-channel row; display only visible rows in large rigs. Groups can expand/collapse, pin, filter by selection/name/property/key type, isolate and lock the row set for editing. Distinguish hidden timeline rows from absent data.
- Time ruler with frame rate, optional seconds and SMPTE-style formatting as an original UI feature. Current-time indicator, draggable scrub, zoom about pointer, horizontal/vertical pan, fit all or selected keys, scroll follow during play, selectable loop range, duration markers and key occupancy summaries.
- Stable shared selection across dope sheet, curve editor, hierarchy/viewport and inspector. Single/multi-key selection, rectangular/multi-rect selection, range selection, select all keys in row or visible channels. Group/summary selection selects the underlying keyed properties. Frame snapping toggle and precise subframe editing.
- Insert, update, remove, cut/copy/paste at playhead; duplicate in-place, duplicate with drag or numeric offset, paste to compatible target by explicit mapping and optionally remap channels when target selected. Reject incompatible property type, missing event, or changed mesh topology. Preview conflict resolution for collisions; no destructive overwrite without policy.
- Retiming: drag keys left/right; numeric offsets; inclusive range move; scaling about left/right/custom pivot; negative scale reverses ordering and correctly transforms curve handles/discrete sequence behavior; preserve clip duration or extend if requested. A grouped edit must produce one undo transaction.
- Ripple/shift mode moves following keys by the same delta, preserving the timing of the downstream region; define whether operation applies selected channels or all visible/whole clip explicitly. Reject illegal negative times or offset whole range with a confirmation.
- Cyclic offset mode wraps selected keys within a specified cycle interval and inserts seam samples to preserve the motion continuously, subject to matching or explicitly reconciled endpoint values. Handle the time=0 and time=duration equivalence. Repeated manipulation of the same selection should draw from the initial snapshot rather than adding duplicate seam keys on every drag. Provide smoothing or error warning when endpoint poses differ.
- Relative adjust: while selection contains several keys for one or more channels, a pose gizmo can add or multiply the same delta to all selected compatible values (rotation/translation, scale factor appropriately), preserving motion shape. Distinguish relative, absolute replacement, and curve slope adjustment.
- Clipboard document schema supports cross-skeleton/cross-project paste with typed references, names as fallback, relative key time offsets and a topology signature for FFD. Show unresolved items, permit explicit omission, and make the entire result reviewable.
- Cleanup/optimization is a **simulation-verified** action. Remove redundant keys only if poses remain within an explicit per-channel tolerance at all relevant key times and samples, including loop seam; be conservative for curves and physics. A layered clip's apparently redundant setup-valued keys may be essential to override a lower track. Preserve event keys and discrete render changes regardless of equal transforms. Support dry-run counts and warnings; export-only cleanup works on a derived snapshot, not the document. Source: [Keys / Clean Up](https://en.esotericsoftware.com/spine-keys).

#### Curve editor and interpolation requirements

- Display independent curves with different colors/labels (functionally recognizable but visually original). Select key nodes and handles; selection synchronized with dope sheet. Pan and zoom time/value axes independently, automatic fit and optional lock, multi-selection, copy/paste curves, numeric select time/value, tangent display, clip extrapolation/loop ghost curves.
- At minimum interpolation modes: held/step, linear, cubic Bézier. Continuous numeric channels may have several component curves sharing a key time with separate handle values. Discrete channels (attachment/visibility/mode, order, sequence control/event keys) cannot be erroneously interpolated as floats.
- Define the mathematical evaluator once. A linear segment at t yields v0+(v1-v0)*u, where u=(t-t0)/(t1-t0). Step yields v0 until the next key, then v1. For cubic time/value curve, construct endpoints P0=(t0,v0), P3=(t1,v1), incoming/outgoing control points P1/P2, evaluate Bernstein cubic. Solve Bx(s)=t for s in [0,1] using bounded Newton iteration with bisection fallback, then evaluate By(s). Ensure monotonic time coordinates, guard nearly vertical handles and finite values. Do not treat t as the cubic parameter when the time controls are non-linear. Specify policy for overshoot on unbounded channels vs clamp constraints/opacity, and stable segment boundary evaluation. Use a validated lookup approximation only when accuracy guarantees are demonstrated for runtime hot paths.
- Curve handle modes: unified/sloped tangents (moving one side updates the corresponding other side as documented in own implementation); separate/broken tangents for cusps; auto smoothing (independent monotone or Catmull-style algorithm with overshoot safeguards); flat/ease in/ease out/ease in-out/bounce-like preset handle placements. A manual drag switches that handle out of automatic mode, and recalculate autos only when neighboring times/values change. These are feature-level concepts; do not copy proprietary handle defaults or visual arrangement.
- For rotation, interpolation must work with unwrapped angles; optional shortest-path interpolation is explicit and mixed rotations need wrap-safe handling. Separate curves for translation X/Y, scale X/Y, shear as relevant. Graph editing and numeric inspector must round-trip the same stored values without precision drift.
- Validate after edits; regenerate curve caches only for affected channels and invalidate seek/thumbnail caches on revision changes.
- Build and unit test a standalone sampler against analytic known values (e.g., linear 0 to 10 at midpoint = 5; step at next key; a time-nonlinear cubic whose expected Y is evaluated after solving X). Test equal times, extreme scales, invalid handle bounds, very short/subframe segments, multi-turn rotations, clipping, and undo restores exact source keys.

#### Playback controls, ghosting and audio

- Authoring playback: play/pause/stop, restart, forward/back frame step and previous/next key, speed multiplier, repeat toggle, optional playback range, fullscreen/viewport preview, follow-playhead, keyboard commands, separate authoring and runtime time rates. Work on monotonic wall clock for interaction and deterministic sample time for export; user-configurable frame-stepped playback (for intentional sprite-style motion).
- A preview range is not necessarily a clip's authored duration. Playhead and camera state belong to session or editor metadata, not runtime skeleton data.
- Onion-skinning/ghost visualization: independently configurable counts/ranges before and after, spacing in frames or key-only samples, optional current keyed pose for comparison against uncommitted pose, per-direction colors, opacity/fade, images/solid silhouette/outlines modes, show selected bones/attachments only, anchored sampling (absolute frame grid) vs relative to playhead, wrap across loop boundary, render behind or in front, x/y per-frame offsets. Optional motion vectors between sampled transformed vertices with threshold, useful for character locomotion/foot sliding. Cap GPU cost; cache sample results, never advance shared physics state while drawing ghosts. Export excludes editor ghosts unless explicitly requested by an optional debugging renderer.
- Playback audio: import WAV/MP3/OGG and decoded waveforms, event-linked sounds with per-key gain and stereo balance, separate master volume/mute/audio device, volume preview. Trigger sounds on forward time crossings, not on arbitrary random scrubs unless dedicated audition is enabled; cap simultaneous playback, cancel on seek. Events emitted to game code carry audio references and metadata; external game runtime owns sound playback.
- Audio alignment panel shows event starts/ends and decimated waveforms on the shared timeline; use decoded data and time offsets, do not block UI decoding. Video exporter optionally mixes **user-provided** event audio into output with correct timing, gain, channel pan and repeat behavior.
- Physics preview: sequential fixed-step simulation at configurable documented step rate; scrubbing backwards requires checkpoint/replay or reset plus deterministic resimulation. For exact rendering of a stateful cloth/hair/jiggle rig, the document contains initial state/config, not an accidentally stale interactive physics buffer. Support preroll/warmup before export, fixed seed if any procedural components; comparisons for editor vs offline frame render.
- Sources: [Ghosting](https://en.esotericsoftware.com/spine-ghosting), [Playback](https://en.esotericsoftware.com/spine-playback), [Audio view](https://en.esotericsoftware.com/spine-audio-view), [Events](https://en.esotericsoftware.com/spine-events).

### 3. Runtime playback and blended preview

**Reference behavior.** The documented Spine runtime uses a stateful animation controller over a lower-level timeline sampler, applies tracks from low to high, supports replacement, queueing, per-transition mix durations, blending by track alpha, empty animation transitions, callbacks and concurrent clips. The preview window exposes analogous controls for the animator. Higher tracks affect only keyed properties; the lower track can control legs while a partial upper-body gesture occurs. Additive blending changes an existing lower pose rather than overwriting it. A hold-previous option prevents a lower track briefly showing through when two upper-track clips are mixed; it requires compatible property coverage for a clean transition. These behaviors are reference concepts, not an instruction to port vendor runtime code.

Sources: [Applying Animations](https://en.esotericsoftware.com/spine-applying-animations), [Preview view](https://en.esotericsoftware.com/spine-preview), [Official runtimes license](https://en.esotericsoftware.com/spine-runtimes-license).

#### Architecture and requirements

- A stateless sampler: evaluate a clip at a specified time against immutable skeleton/clip data; return a sparse evaluation result preserving the distinction between omitted and authored channel. A layered evaluator: compose ordered sparse samples, clamp normalized mix, resolve discrete channels under explicit thresholds/timing policies, evaluate constraints/world transforms, calculate weighted attachment geometry and final draw batches.
- Do not lerp a list of world-space vertices/attachments for all blending; compose bone local properties in the defined transform representation first, then apply world transforms and constraints. For replace blending, numerical properties blend between prior/base and incoming keyed value. For additive, express the clip delta relative to a known reference/rest pose and apply weighted transformation to lower composition. Color rules and rotation mixing contract must be explicitly documented; never accidentally alpha blend draw-order permutations numerically.
- Per-instance state: tracks indexed with deterministic ordering; each track owns current clip and pending queue, options (local time, speed, repeat, layer alpha, mode, start/end, delay, fade duration/curve, hold previous flag, optional event/attachment/draw-order thresholds, optional masks), and references to mixing-out entries as required. Mix table has default fade plus directional clip-pair overrides; per-entry override wins. No shared mutable playback state across characters.
- Implement APIs equivalent in functionality to play/replace, enqueue with delay, stop/clear track, fade to rest or lower tracks, update(delta), seek/step, apply pose, event draining. Explicitly distinguish stopping immediately while preserving pose, resetting to rest, or fading out a layer until underlying state is revealed. Queue transition timing must handle loops, nonloops, zero duration, long delta crossing multiple transitions, interruption while mixing and multiple queued states. Define exact scheduling semantics in tests rather than assuming vendor edge cases.
- Event stream: emit start/loop-completed/finished/interrupted/removed events and authored payload events with clip/track/local time/monotonic sequence ID. Use half-open crossing intervals chosen consistently (e.g., (previous,current] during forward progress), define time-zero firing on first activation, wrap into intervals per cycle for repeated clips, handle multi-cycle delta, avoid duplicate boundary events, respect mixing thresholds. Scrubbing and inspection are side-effect-free by default. Callbacks should be queued after pose evaluation or command completion, not reenter and mutate iterated state. Reverse playback is an independent feature; explicitly define event policy (suppress by default or opt-in) and deterministic negative seeks.
- Runtime preview panel is a separate evaluator instance from current editing pose. Select active skeleton, test layered clip stack, per-track clip, repeat, speed, alpha, fade duration, additive/replace, hold-previous, timed queue sequence, current scrub time, optional bone overlays and current-selection following. Support arbitrary sensible track limits (reference UI documents up to 15 preview tracks; internal engine should use resource-bounded dynamic tracks without a proprietary screen limit). Provide persistent preview scenario presets as reusable test/workflow metadata.
- Runtime contract should use clear versioned JSON/binary serialized data, typed API, explicit coordinate conventions, independent resource loading; no editor UI dependency. Expose pose, bounds, slot state, bone transforms, world-space geometry and events for game integration. Draw batches carry texture page, UVs, indices, vertex colors, clipping and blend order.
- Test identical pose results for desktop viewport evaluator, exported native runtime and headless renderer at many time samples. Golden fixtures should be original, authored with independent reference expectations. For optional authorized interchange, test with user-supplied or openly licensed content, do not copy bundled proprietary sample assets.

#### Runtime blending acceptance scenarios

1. A base walk loop plus a partial upper-body wave clip; leg transforms remain base values before/during/after wave.
2. A queued one-shot then returning to idle; delay/crossfade occur at intended times with no frame-order drift across several delta sizes.
3. Two tracks animate the same arm component: alpha=0 leaves lower unchanged; alpha=1 replaces; alpha=0.5 produces defined midpoint; additive applies authored relative delta. Test 350°→10° blend under configured wrap contract.
4. Two upper-track clips mix while lower track also keys arm: verify holds/thresholds and warning if next clip omits held channel. Test interrupt of an in-progress transition, zero mix, mix longer than clip.
5. Mid-loop event, event precisely at time zero and loop end, large time step crossing multiple cycles, seek, and multiple coincident events. Verify ordering, expected counts and no duplicate event delivery when previewing a static time.
6. Sequence attachment modes: hold, once, reverse, loop, ping-pong, reverse ping-pong, one-frame sequence, invalid rate; sampling arbitrary time must yield valid frames deterministically.
7. Physics step invariance for 30/60 FPS render sampling with same fixed timestep; checkpoint seek matches uninterrupted simulation within documented tolerance.
8. Visibility switch, draw-order change and clipping in layered crossfade never produce invalid slot references, crossing permutations or stale clipping polygons.

### 4. Motion templates and animation reuse

Separate reference feature parity from an additional requested product feature. The reference documents copying keys/poses, animation folders, importing animations or skeletons from another project, keyed-item name compatibility, partial imports with warnings, same mesh vertex count for deform compatibility, timeline edits and easing presets. It does **not** establish that every character has a stock rig-independent library of ready-to-use walk/run/combat animations. Implement an independent motion library because this product requires predefined movements and agent-driven authoring.

Source: [Import](https://en.esotericsoftware.com/spine-import), [Keys](https://en.esotericsoftware.com/spine-keys), [Animations view](https://en.esotericsoftware.com/spine-animations-view), [Graph](https://en.esotericsoftware.com/spine-graph). The [4.3 release](https://esotericsoftware.com/blog/Spine-4.3-released) additionally documents sliders: apply a chosen time of an animation directly, optionally driven by a control bone, to reuse pose libraries and movement without duplicating keys. Provide original equivalent slider-driven reuse in addition to baked templates.

#### Motion-library requirements

- Original generated animation recipes, not copied animation curves/assets: idle/breath, walk, run, jump start/apex/landing, crouch, sit/stand, turn, head/look, wave, blink, hit reaction, attack/swing, cast, recoil, death/fall, hover/flying, quadruped gait optional. Each recipe specifies rig profile (humanoid biped/quadruped/prop), required/optional semantic joints, phase landmarks, duration, intensity/speed/amplitude, foot contact and root-motion preferences, and emitted editable keys.
- Support simple generic templates authored as parameter curves or procedural generators, converted into ordinary keyframes, where all output is deterministic given seed/parameters. Always preview result; missing semantic rig roles generate actionable warnings instead of inventing bone handles or replacing project data.
- Rig role mapping UI: explicit mapping from semantic roles (root, pelvis, spine, neck, upper/lower arms, hands, upper/lower legs, feet, optional toes/tail) to stable bone IDs, handedness and root orientation. Implement mapping suggestions using user-confirmed names, graph topology and dimensions; no forced humanoid assumptions for non-humanoid rigs. Retarget local rotations with transform-basis conversion, translation scaling based on limb proportions, foot targets as appropriate. For FFD only permit compatible mesh topology and binding layout or explicit retarget algorithm with warnings.
- Motion creator can layer breathing/eye blinking/aiming over locomotion, use phase offsets, mirror with swapped left/right semantic channels, retrieve asset metadata and keyframes through MCP, and produce a complete clip with a seam validation report rather than merely a video.
- Library saves named user presets, clip bundles and rig profiles. Export/import own **motion interchange** containing schema version, semantic metadata/mapping, required targets, timelines, events, optional preview thumbnail and dependencies; missing references appear in a report. Stable clip IDs on same document, fresh IDs when duplicating into another document unless collision policy applies.
- Add MCP operations for listing/inspecting templates, getting clip/time ranges/keys, generating preview with parameters, applying generated draft as one undoable transaction, importing a clip with mapping, mirroring/reversing/retiming, computing foot-slip or motion range validation. AI must operate direct typed commands and evaluate results via previews, not simulated mouse clicks.
- Acceptance: template-generated walk on an original mapped biped creates a loop of editable curves with repeatable output; user adjusts amplitude then undoes atomically. Missing foot/missing arm mapping generates explicit diagnostic and only generates supported motion if approved. Import idle from a similar authored rig; verify remapped IDs, coordinate correctness and ignored/missing channels report. Copy/deform with mismatched topology should fail safely.

### 5. Source projects, save/recovery, versioning and file types

**Reference behavior.** Source project files use the `.spine` extension. A project may contain multiple skeletons; a skeleton references external images/audio located using configured asset paths. Reference software distinguishes source project storage from exported per-skeleton JSON and binary `.skel` data and atlas files. Newer editor releases can load older source files; writing a newer file can prevent older releases from opening it. Exported runtime data may omit authoring metadata, and compatibility is tied to format/runtime version. The documented editor creates backups before saves and optionally periodic backups.

Sources: [User Interface / open and save](https://en.esotericsoftware.com/spine-ui), [Versioning](https://en.esotericsoftware.com/spine-versioning), [Settings / backups](https://en.esotericsoftware.com/spine-settings), [Images](https://en.esotericsoftware.com/spine-images), [Events / audio lookup](https://en.esotericsoftware.com/spine-events), [Import](https://en.esotericsoftware.com/spine-import), [Export](https://en.esotericsoftware.com/spine-export), [Command line interface](https://en.esotericsoftware.com/spine-command-line-interface).

#### Our project format (proposed, deliberately independent)

Choose an original, nonconflicting filename extension after product naming. For example use a placeholder `.rigproj` (container format, provisional name), with `.rigclip` for transferable clip bundles, `.rigpreset.json` for templates, `.rigexport.json` for export profiles. Do **not** label independent data as genuine `.spine`, and do not reverse-engineer or parse the undocumented proprietary source project format. Consider a versioned directory representation in addition to packaged single-file projects for Git-friendly collaboration, both mapping to the same authoring schema.

Suggested project archive fields (own design, not vendor schema):

- Container manifest: magic/format ID, schema version, creator/app version, project UUID, created/modified UTC time, optional required feature IDs, integrity digest.
- Scene/document JSON: stable IDs, skeletons, definitions/setup transforms, slots/skins/attachments/mesh topology and weights, curves/keyframes/events/constraints, authored defaults, metadata, animation folders/categories, references/dependencies, authoring timeline settings, export presets, selected template and semantic rig mappings.
- Assets: content-addressed paths or explicit relative-path registry with hashes, sizes, media types, original filenames, original bounds, color space and source references. Default portable package embeds assets; explicit linked asset mode supports external images/audio, controlled relinking, missing asset diagnostics, and package/collect resources. Never save only absolute OS paths.
- Optional editor state: workspace geometry/panel placement, active skeleton/clip/time, selection, viewport camera, recent export preset, display preferences. Document semantics remain independent of volatile state; per-user layout/preferences should generally be stored separately on disk and optional project-level layout can be versioned.
- Preview thumbnails or derived atlas/render caches may be stored but are non-authoritative, rebuildable and invalidated by content/schema version. Keep binary buffers in separate archive entries with documented little-endian layout and length bounds if JSON arrays become too large. Preserve human-readable schema docs and typed revision migrations.
- Exported runtime format is a separate contract, containing only needed runtime data plus explicit authoring metadata toggle for native roundtrip where desired. Never declare an exported runtime file to be a complete source document. Format version and runtime schema version are not the same as application release number.
- Stable IDs for all document entities, including keys and topology. Authoring migrations deterministic and tested; preserve unknown extension fields only under declared namespace, reject unsupported required features or open read-only with diagnostic; never silently drop unknown timelines. On opening newer format, show unsupported feature/version; don't overwrite the original. For older schema upgrade create backup, record migration report, explicit save, no involuntary lossy downsave. Validate portable names, cross-platform path separators and case sensitivity. Use normalized UTF-8 text and locale-independent numeric handling.

#### Save/undo/recovery requirements

1. New/Open/Close/Save/Save As/Save Copy/Recent files and optional favorites. Native OS file picker; drag-and-drop recognized file types; unsaved-change guard on close, reload, switch or quit. When no save path exists, create path via picker; MCP asks for explicit permitted path. No fake successful save.
2. The document command bus creates monotonically increasing revisions (or equivalent concurrency token). Maintain current revision, last successfully persisted revision, dirty flag and undo/redo state. UI transient selection or camera movement should not mark document dirty unless in explicitly persisted workspace metadata. Drag/edit gestures coalesce into one command; undo to saved content can clear dirty state based on persisted snapshot identity. New commands after undo truncate redo safely.
3. Atomic save: freeze immutable validated snapshot of revision; save to unique temporary file in same directory; complete and flush/fsync where applicable; validate bytes/hash/archive structure before atomic replacement; keep previous intact if validation, space or permission fails; ensure directory sync where practical; update last persisted revision **only after** verified replacement. If edits happen during background save, file contains earlier revision and active document remains dirty.
4. Before overwriting, copy previous valid version into bounded backup history (configurable max count/age/disk usage, optional per-project history). Autosave snapshots to configurable recovery store, not original document path, on interval and idle debounce. Include timestamp, original path, document ID, revision and checksum. Do not overwrite manual save with autosave unexpectedly. Startup recovery compares snapshot revision/hash/time to actual project and offers restore-as-copy, inspection or discard. Crash and disk-space errors never silently lose data. Validate all paths and report access error.
5. Project locking/conflict handling: one owner per active document or optimistic revision checks from UI/MCP; detect external file changed after open and before overwrite, offer reload/save-as/explicit replace rather than overwriting unexpectedly. UI/MCP commands pass expected revision, conflicts return actual revision and no mutation; exports and preview use frozen revisions. Save/load/import are validated transactions. Recovery tests cover process killed between temp write and rename, corrupt current file, stale autosave, changes mid-save, permissions, external edits, and canceled tasks.
6. Use application OS data/config directories for recent history, hotkeys, logs, recovery/cache; allow location configurable. Workspace layout persisted per user/workspace. Asset watching optional with debounce and relink; confirm if external changes are accepted into packaged revisions; no implicit source-art modification.
7. Archive safety: prohibit path traversal, absolute paths outside user-approved asset roots, deceptive symlink escapes, zip bombs and unbounded decoded dimensions; allocate based on validated lengths and quotas. Temporary job outputs sandboxed in permitted workspace; log failures, not sensitive raw data. Input JSON/binary/image parser fuzz testing recommended.

Acceptance: save and reopen a complex original project (several skeletons, images, rigs with weighted mesh/skin/constraint, authored curves, events), compare document semantic equality and referenced asset hashes. Repeat Save As leaves original untouched. External edits, missing/non-portable path, corrupted file, transaction failure and stale MCP revision all must be explicit and non-destructive. Compare native project → native runtime export → evaluator at same times. Verify backup restore under failure injection.

### 6. Import and interoperability

**Reference behavior.** Spine can import skeletons/animations from source projects, documented JSON/binary exports, PSD layers, and compatible image-editor generated data. Animation transfer uses matching target items and compatible deform topology, returning warnings when records cannot be mapped. Images in reference are commonly PNG/JPEG with paths relative to the project's image directory; PSD importer preserves pixel-layer data and attempts draw ordering, but cannot synthesize Photoshop-generated layer effects that have no raster data. Reference source and runtime files have different completeness guarantees.

Sources: [Import](https://en.esotericsoftware.com/spine-import), [Import PSD](https://en.esotericsoftware.com/spine-import-psd), [Images](https://en.esotericsoftware.com/spine-images), [JSON format](https://en.esotericsoftware.com/spine-json-format), [Binary format](https://en.esotericsoftware.com/spine-binary-format), [Atlas format](https://en.esotericsoftware.com/spine-atlas-format).

#### Implementation requirements

- Drag/drop and explicit file import. Decode PNG, JPEG with alpha/color-correct handling; support PSD layered artwork with bounds, offset and original canvas origin, visibility, blend mode mapping and group metadata; preview what will be created. Basic support for unsupported PSD effects through rasterized flattened layer data when provided; warn when effects cannot be represented; never misrepresent parsed pixels as exact Adobe rendering. Keep source import asset data and generated parts separate. Optional Aseprite/Krita/SVG import is an added feature, not mandatory Spine parity unless tested; support their rasterized exported parts via a documented open interchange.
- Image folders and individual image attachments: asset IDs independent of display names; relative paths; folder listing with filenames and thumbnails; detect missing/changed/unused assets; distinguish linked and embedded. PSD import can generate slots/attachments at source-relative positions under skeleton/root, layer-based initial draw order, and names sanitized to unique within scope. Preserve crop offsets so trim does not shift attachment pivot. Offer deterministic mapping suggestions for bones/slots/skins, with explicit approval instead of pretending auto-rig is always correct. Give PSD import a report containing skipped layers, unsupported blends/effects, mismatched canvas data and generated entity counts.
- Import native project/skeleton/animation from another document. Select skeletons and clips and optional scale factor. Map stable IDs where available; otherwise name/semantic mapping with validation for bones, slots, skins, attachments, events, constraints, mesh topology. Remap IDs and dependencies, preserve authored key times or rescale by explicit option, never overwrite existing animation silently. Preview missing/conflicting references; user chooses fail, rename, or explicit ignore of unsupported data. Commit import in one undoable transaction.
- **Optional native-independent interoperability adapter** for officially documented, legally usable exported data such as Spine JSON and text atlas; not its private editable source file. Support only specific validated versions with explicit capability matrix. Read parsers tested against legally supplied fixtures; honor format version, coordinate conventions, defaults, inherited transforms, curves, skins, draw order, sequences, constraint versions, linked meshes/weights, FFD indexing, asset paths, PMA and atlas rotation/trim. Unknown version/features must reject or preserve with diagnostic, not guess. Binary import is optional until public specification and tests are confirmed for the exact target format; a binary name/extension alone is not compatibility. If data was exported without non-runtime authoring fields, report what cannot be recovered. An official runtime license is not implied by an interoperable importer; do not use or bundle official Spine runtime source or proprietary project parsers. Legal review before releasing any external-format exporter. Default export is our own format and runtime.
- Texture atlas import/unpack preview: reconstruct logical attachment extents from packed region rectangle, original size and trim offsets, rotate UV correctly, preserve name/index and page identity, validate bounds and dimensions, warn duplicate region key/case collisions; missing page asset blocks rendering/export rather than creating corrupt output.
- File extension table:

| Actual reference artifact | Meaning | Product stance |
|---|---|---|
| `.spine` | Vendor editable project | Not our format; source project parsing not implemented |
| `.json` | Documented exported skeleton/data, generally one file/skeleton | Versioned import adapter only if validated; own strict JSON schema for native runtime |
| `.skel` | Vendor runtime binary, versioned | Optional import only after public-format/fixture audit; different native binary magic/extension |
| `.atlas` + texture page PNG/JPG | Text region/page metadata and packed images | Parse authorized documented interop; own documented atlas manifest with page images |
| `pack.json` / export-settings JSON | Reference pack/export profiles; not source project | Own independently named/validated settings profile |
| `.png`, `.jpg`, `.jpeg`, `.psd` | Artwork/source inputs | Import native; original asset rights required |
| `.wav`, `.ogg`, `.mp3` | Audio assets | Import and user-provided event audio support |
| `.gif`, APNG, PNG/JPEG sequences, PSD, `.avi`, `.mov` | Rendered output types documented by reference | Independent render/media exporters |
| `.rigproj`, `.rigclip`, `.rigpreset.json`, etc. | Proposed original source/clip/preset extensions | Final naming chosen before release; no vendor brand impersonation |

### 7. Export pipeline, data export and media export

**Reference behavior.** The documented editor exports per-skeleton runtime JSON/binary, optionally packs texture atlases, and supports images/animated formats and video. Settings include selected skeletons, selected/all animations, active/all skins, pose vs animation, output file grouping, bounds, repeat/pause, frame range, scaling/cropping/fit/pad, render smoothing/AA, include-last-frame choice, preview, and physics warmup. Runtime/export format and runtime version must be compatible. Export profiles can be saved/loaded as JSON and reused on the command line. Export-only cleanup does not modify the source.

Sources: [Export](https://en.esotericsoftware.com/spine-export), [Versioning](https://en.esotericsoftware.com/spine-versioning), [CLI](https://en.esotericsoftware.com/spine-command-line-interface), [Texture Packing](https://en.esotericsoftware.com/spine-texture-packer), [Atlas Export Format](https://en.esotericsoftware.com/spine-atlas-format).

#### Unified export architecture

Use one independent ExportService with immutable document revision inputs, source asset resolver, format-specific exporter registry, common render settings, shared offscreen animation evaluator/renderer and progress/cancellation hooks. GUI, CLI and MCP call the same service. Keep project save and runtime data export separate.

- Export profile: named/versioned JSON, destination and safe filename template, object selection, clip/skin scope, per-skeleton or grouped output, desired native runtime schema version, include/omit authoring metadata, include non-export-marked entities override, cleanup mode and warnings policy. Data export emits an independent strict readable/compact JSON or a robust native binary with magic/version/lengths/checksum and clear parser specification; include one file/skeleton or explicit bundle plus manifest. Output tree identifies dependencies and integrity hashes.
- Data includes actual geometry (verts/indices, per-vertex weights and local references), slots, draw order, skins and placeholders, constraint graph and parameters, sparse typed timelines and curves, events and sequences, attachment atlas references, scale/coordinate convention, runtime schema version and original assets where relevant. Exclude user-only selection/camera/workspace state and optional caches. Export supporting data structures for game users: stable public names plus explicit lookup/IDs and authored animation/mix metadata; no proprietary runtime dependency.
- Export resolution: selected/all skeletons, selected/current/all clips or current posed still, active skins/all skins or base rig with no skin, optional non-export flags. Validate closure of referenced objects/assets; fail on unresolved mandatory dependencies or explicit diagnostic for opted-out records. No dangling IDs. File names must sanitize platform-reserved names and avoid collisions from folder flattening/case-insensitive targets.
- Native runtime loader must reject unsupported schema/magic with actionable error; support stable version migration policy and precise units/coordinate conventions independent of UI. Round-trip authoring preservation only when native nonessential fields are explicitly included, otherwise document import warns about lost authoring context. Output assets should be packable deterministic from the same source revision and profile.
- Rendered image export: PNG still or frames (transparent and lossless), JPEG still/sequence (opaque quality), APNG (animated transparency), GIF (palette/dither/alpha threshold and loop), PSD layers (useful for editing rendered frames or individual pose parts, explicitly define grouping; transparent backgrounds, compression where available), uniform sprite sheet and packed variable-bounds frame atlas. Video: AVI/MOV with supported codec choice including alpha-capable encoding where supported; optional modern additional formats only when dependency/codec/legal review permits. Native app may use a vetted subprocess/codec plugin for video, no web renderer. Audio events from user-provided files may be mixed into video where enabled. If codec/tool unavailable, show clear missing capability; never claim successful unsupported export. Export profiles include image compression, color profile, transparent vs background, smoothing nearest/linear/quality interpolation, MSAA, crop, scale/fit/enlarge/pad, FPS, loop count/repeat, pause after clip, inclusion of last frame and optional bone/geometry overlays.
- Time sampling: explicit sample sequence via rational target FPS, no dependency on interactive render frame timings. For half-open loop export `[start, end)`, sample times strictly earlier than end; optional include endpoint for nonloops or user selection. If duration not divisible by sample spacing, document endpoint policy and preserve exact timing metadata. Compute frame names deterministic and zero-padded. For loops avoid duplicate first/last pose unless include-last explicitly requested. Physics warmup runs the full configured cycles before sampling and continues with fixed steps; no interactive stale state. Event audio scheduling aligns with sampled frame timestamps and trim start.
- Render bounds: choose tight per-frame variable bounds with pivot/offset metadata, fixed max-union bounds across range (two-pass bounding or cached pose samples), explicitly cropped world rectangle, target fit/scale/padding, output dimensions and coordinate conversions. Handle empty frame (transparent placeholder or explicit skip policy), negative coordinates, large assets/GPU max size and integer overflow. Export preview renders actual frame at target settings, shows pixel bounds and estimated count/size; video duration/count and final frame are validated.
- A clipping or draw-order operation must behave exactly as native viewport in offscreen renderer. Choose correct alpha pipeline/premultiplied vs straight and blend modes at load/export; with transparent output, additive effects may not be representable as identical composite against every future background. Warn or render with background/straight RGBA policy; avoid artifacts at transparent edges. Test golden renders over black, white, transparent and checker backgrounds.
- Worker jobs: background task with progress, cancellation, immutable snapshot; freeze resource hashes or validate if external link changes mid-job. Render temporary output directory, finalize manifest and atomic/transactional publish where practical; cancellation cleans temporary partial files without touching prior valid exports. Explicit overwrite/skip/rename behavior, preview bulk list and disk estimate. Headless CLI can run without a displayed native window for data/atlas and ideally offscreen GPU rendering; if hardware/headless backend unavailable provide software renderer or actionable failure with no fake output. Test Linux CI headless, Windows GPU, macOS if supported. Never silently rely on interactive graphics for data export.

#### Texture atlas generation and import

**Reference behavior.** Atlas consists of page image(s) and text metadata that identifies regions, packed coordinates and dimensions, source dimensions and offsets, optional rotation, page information (filter/wrap/PMA), indices for frame sequences; may be generated during data export or separately. Reference packer exposes rectangle/polygon/grid methods, trim, rotation, duplicate padding, aliasing, page dimension restrictions, filtering and alpha settings, multiple scales, naming. These are common graphic-engine functionality.

- Implement independent rectangle packing deterministic tie-breaking (e.g., MaxRects or another independently licensed algorithm) with user options: max/min page width/height, grid sprite sheet mode or variable rect, power-of-two/divisible-by-four/square, rotation optional, whitespace trim threshold independent X/Y, avoid trim that cuts mesh-required geometry, padding, edge padding, duplicated edge extrusion, alias identical hashes, blank image policy, multi-page, scaled atlas profiles/suffixes and resampling, grouping by skeleton or combined project. Polygon-aware packing in advanced milestone with mesh hull collision tests.
- Manifest fields: schema version, pages (filename, dimensions, color space, representation/format, filter/wrap hints, alpha mode), regions (canonical key, page index, rect, rotation, original dimensions, trim offsets, optional sequence/index and alias, pivot/origin where exported frames need it). Define pixel origin and UV normalization. Keep region metadata even if trimmed/rotated/aliased.
- Implement region reassembly tests for rotated 90° region, trim offsets, duplicate original name with sequence index, multiple texture pages, transparent image, aliases and spacing. For importing authorized text atlases, parse line-based regions/pages including conventional rotation/offset/filter/repeat fields; validate data range and only load restricted resolved page paths. Parse supported documented versions with explicit warnings.
- Packer test: no overlaps except aliases/allowed shared geometry, all regions in bounds, expected margins between neighbors, max page size upheld, deterministic repeated output, reconstructed image pixel sampling within tolerance; render golden UV and PMA correctness. Test Nearest linear filtering at region edges, scaling, negative trim values rejected, and duplicate names/flatten policy.
- For sprite sheets produced from rendered clip frames, store per-frame time, image rect, untrimmed dimensions, original reference origin, optional animation clip/skin grouping, frame index and optional bone locations for tools. Validate consistent bounds when requested.

#### Export acceptance matrix

| Flow | Pass condition |
|---|---|
| Native data JSON + texture pack | Runtime loads, pose/geometry/events at key and fractional times match editor |
| Native binary + texture pack | Same evaluation as JSON; corrupt magic/version/length rejected safely |
| PNG sequence | Alpha/size/frame count/range correct; loop final-frame setting works; deterministic golden samples |
| Grid/atlas sprite sheet | Metadata reconstructs frames and stable origin; no overlaps/UV bleed |
| Current-pose JPEG/PNG | Configured skin/skeleton selection visible; proper transparency/opaque background |
| GIF/APNG | Frame cadence, loop count, palette/transparency behavior documented and validated |
| PSD | Layer content corresponds to selected rendering mode and named frame/attachment structure |
| AVI/MOV (supported codecs) | Playable output, correct video dimensions/duration and audio sync when enabled; optional alpha tested |
| Warmup/physics | Same result with same input revision/tick schedule; repeat export matches tolerances |
| Failure and cancellation | Existing valid output untouched; no false success; partial output cleaned/reported |
| Batch/all skeletons/animations/skins | Collision-safe names, deterministic manifest, every requested item exported exactly once |
| Export profiles | UI/CLI/MCP produce semantically identical output using same profile and snapshot |

### 8. Headless CLI, automation and reusable operations

**Reference behavior.** Esoteric's documented CLI can import, export, texture-pack, clean animations, and process batches using JSON settings. Most commands are headless; their rendered output has stated graphics/windowing requirements. We need equivalent automation, but the following command design is original. Source: [Command Line Interface](https://en.esotericsoftware.com/spine-command-line-interface).

- One executable/subcommand surface, or companion binary sharing core with editor. Proposed conceptual commands: `project new`, `project inspect`, `project validate`, `project migrate --dry-run`, `project recover`, `assets import`, `clip list`, `clip import --mapping`, `clip generate --template --params`, `clip clean --dry-run`, `rig apply-commands`, `render frame`, `render contact-sheet`, `export run --profile --output`, `atlas pack`, `mcp --transport stdio`.
- Common flags: project path or active session ID (explicit user-supplied and permitted), expected revision, output destination, selected skeleton/clip/skin, settings/profile path, strict validation, dry-run, overwrite policy, progress/cancellation, machine-readable JSON results, human stderr logs, version/schema reporting. Use nonzero exit codes for rejected input, unsupported feature, cancellation, conflict, validation or I/O failure; preserve backward-compatible CLI option+JSON response contract. For batch support input manifest or directory scan with explicit extension filters, ordered deterministic iteration and per-item reports; no recursive destructive changes by default.
- Headless functions run same typed command bus, validation, import/export and renderer used by app. MCP server should expose tools/resources for these capabilities and revision-aware sessions; never bypass core to rewrite arbitrary source files. Read tools for metadata, skeleton, bind pose, clip inventory/channel data, sampled pose, diagnostics and render previews; write tools for typed validated keys/curves/constraints, generated templates, project/document save and export jobs. All mutations atomic, expected revision checks and undoable, all outputs scoped and attributable to content revision.
- Render preview assets for AI: PNG frame, contact sheet sampled evenly or at keyframes, optional animated preview and structured bone/slot/world positions. Include image pixel/world transforms and sampling times so agent can compare results. Avoid exposing entire binary project/assets as text; paginate large data and use scoped resource or artifact IDs for retrieval, verify file paths. Batch tool executes command list with validation/preview then optional commit; fail whole batch on invalid IDs or topology.
- Automation acceptance: start headless program, create/load original project, add rig and motion, render frame(s), validate, save and export without opening UI. A CLI/MCP input command replay on same revision yields same semantic document and same sampled poses as GUI actions. Tool call sequencing supports agent planning and inspection rather than generating one opaque video. Use structured diagnostics, not silent correction, so agent can iterate safely.

### 9. Primary reference index

All URLs are official vendor references, retrieved or followed through related documentation as public behavioral specifications. Their code, branding, screenshots, exact UI appearance, example artwork and bundled runtime implementation are not implementation inputs.

- https://en.esotericsoftware.com/spine-keys
- https://en.esotericsoftware.com/spine-dopesheet
- https://en.esotericsoftware.com/spine-graph
- https://en.esotericsoftware.com/spine-animating
- https://en.esotericsoftware.com/spine-animations-view
- https://en.esotericsoftware.com/spine-playback
- https://en.esotericsoftware.com/spine-preview
- https://en.esotericsoftware.com/spine-ghosting
- https://en.esotericsoftware.com/spine-events
- https://en.esotericsoftware.com/spine-audio-view
- https://en.esotericsoftware.com/spine-physics-constraints
- https://en.esotericsoftware.com/spine-sliders
- https://esotericsoftware.com/blog/Spine-4.3-released
- https://en.esotericsoftware.com/spine-applying-animations
- https://en.esotericsoftware.com/spine-ui
- https://en.esotericsoftware.com/spine-settings
- https://en.esotericsoftware.com/spine-versioning
- https://en.esotericsoftware.com/spine-images
- https://en.esotericsoftware.com/spine-import
- https://en.esotericsoftware.com/spine-import-psd
- https://en.esotericsoftware.com/spine-json-format
- https://en.esotericsoftware.com/spine-binary-format
- https://en.esotericsoftware.com/spine-atlas-format
- https://en.esotericsoftware.com/spine-export
- https://en.esotericsoftware.com/spine-texture-packer
- https://en.esotericsoftware.com/spine-command-line-interface
- https://en.esotericsoftware.com/spine-runtimes-license

Open decisions: the exact native project/extensions, stable runtime schema and compatibility versions, selected video/audio codecs, precise property-specific interpolation/blend and fixed-step physics math, and benchmarking are implementation and test tasks, not proven by research. Feature parity requires a testable capability matrix with explicit edge-case coverage and an original UI rather than superficially recreating another product's screen. None of the above describes an implementation that has been compiled or tested yet.

## Part IV: Native Rust architecture, automation API and MCP server

### 1. Architectural goal and constraints

Build an original, native Linux/Windows/macOS 2D skeletal animation editor with a Spine Professional-class **functional** scope. Do not reproduce proprietary branding, assets, distinctive UI design, source code, or require Esoteric Software's licensed runtime. Use the public behavior documented for professional skeletal animation to define requirements, then implement an independent domain model and interface. The editor must be able to author, preview, persist, export, and automate animations without a game engine or browser.

The intended stack is **Rust + egui/eframe + wgpu**, with an independent headless engine and first-class MCP server. Neither JavaScript, Electron nor a Tauri/WebView shell is required. The GUI may consume the same engine API as the MCP process, but the engine must not depend on any GUI framework. Vulkan is the preferred Linux graphics backend, with supported backend selection/fallback and explicit feature checks; on other platforms wgpu can use Metal or Direct3D. wgpu is also capable of OpenGL on appropriate downlevel configurations, but rendering parity must be tested rather than assumed. Sources: <https://github.com/gfx-rs/wgpu>, <https://wgpu.rs/doc/wgpu/>, <https://github.com/emilk/egui/blob/main/crates/eframe/README.md>.

#### 1.1 Technology choices

| Component | Proposed implementation |
|---|---|
| Native UI / windowing | `egui`, `eframe`, native `winit` backend; `egui_dock` or `egui_tiles`, after testing actual desktop docking/undocking |
| Render core | `wgpu` and WGSL; all reusable viewport rendering, batching and offscreen rendering separate from `egui` |
| Math | `glam` or carefully audited custom 2D affine math; explicit degree/radian and coordinate-space types |
| Project data | Typed Rust structs and enums; `serde`, `serde_json`, JSON schema; ZIP project archive plus content-hashed assets, separate versioned runtime bundles |
| Images and atlas | `image`, a robust triangulation library, a deterministic rectangle-packing implementation; PSD/Aseprite only via validated importers |
| IO / async | `tokio` for MCP, jobs and IPC, not a mandatory dependency of pure animation math; `rayon` selectively for embarrassingly parallel read-only workloads |
| MCP protocol | Official Rust SDK `rmcp`, `schemars`, `serde`, stdio first; optional HTTP later |
| Native dialogs | `rfd` or platform-specific abstraction; Linux native GTK/XDG portal integration is acceptable, not an embedded browser |
| Error/telemetry | Typed domain errors, `thiserror`, `tracing` logs to stderr or log file; no protocol corruption |
| Testing | Rust unit/integration, property-based, golden reference snapshots, headless rendering, end-to-end UI/MCP regression tests |

Pin compatible dependency versions in Cargo.lock and a documented Rust toolchain. Do not duplicate versions of wgpu types through mismatched egui and renderer dependencies. Prefer egui-wgpu's compatible wgpu dependency or re-export. The official `CallbackTrait` demonstrates how custom preparation and render passes can share egui's GPU resources and allow direct draw commands into the same pass. The renderer also supports registering existing native textures. Sources: <https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html>, <https://docs.rs/egui-wgpu/latest/egui_wgpu/struct.Renderer.html>, <https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs>. This gives a choice between direct viewport drawing and rendering to an offscreen texture embedded in the editor; use the latter when compositing, export reuse or special effects need isolation, and measure the cost.

### 2. Cargo workspace and dependency direction

A suggested workspace, using neutral placeholder package names rather than a proprietary product name:

- `anim-math`: affine transforms, interpolation, curves, path sampling, geometry utilities, numerical robustness.
- `anim-model`: IDs, typed immutable/serializable structural definitions and animation tracks, invariants, schemas, names/metadata and compatibility version. Framework independent.
- `anim-eval`: deterministic evaluator, pose/state, constraint graph, FK/IK, skinning matrices, deformations, events, blending, physics and pose sampling. No `egui`, no `wgpu`, no IO; shared by every player.
- `anim-document`: authoring model, document registry, command/query bus, validation, transactions, selection-independent operations, undo/redo, snapshots, change events, revision history and conflict detection. Dependency on model/eval only where possible.
- `anim-assets`: content-addressed asset store, image decoding metadata, allowed source formats, PSD/Aseprite layer manifest, bounded import pipeline, alpha silhouette, atlas packaging and asset link/relocation handling.
- `anim-formats`: native project package encode/decode/migrations, versioned interchange and runtime files, import diagnostics, extension registration. Version and validate every boundary.
- `anim-render-api`: neutral draw list (`vertices`, indices, UVs, tint, blend state, atlas page, clip, draw order) plus common output/camera types. Does not own a platform window.
- `anim-render-wgpu`: device/queue lifecycle, textures/samplers/buffers, batching, WGSL render pipelines, stencil or polygon clipping, GPU skinning if used, visualization overlays optionally separate, offscreen color target/readback. Headless capability or explicit graceful fallback. A software reference renderer may be useful for golden tests and unsupported hosts.
- `anim-export`: runtime data, images, spritesheets, optional video/audio, atlas packing, frame sampling and resumable/cancellable jobs; reuse evaluator and renderer, not screenshot automation.
- `anim-presets`: independent procedural motion templates and retargetable pose/curve library; parameters, version/preset IDs, deterministic algorithms, custom user presets. Never ship animations/assets copied from another product.
- `anim-editor`: desktop shell, original workspace layout, panels, tree/inspector, interactive viewport, timeline/dopesheet/graph canvas, keyboard navigation, shortcuts, contextual commands, responsive job UI, drag/drop, file picker, session persistence. Every editing action uses document commands, never mutable fields directly.
- `anim-mcp`: official `rmcp` server; thin adapter from JSON-schema-defined tools/resources/prompts into the same typed command/query API. Can run headlessly or attach securely to a desktop document service.
- `anim-cli`: `new`, `validate`, `inspect`, `import`, `apply-plan`, `render`, `export`, `convert`, `serve-mcp` commands for batch processing, CI, and recovery.
- `anim-runtime`: consumption-facing standalone library or vendored subset of evaluator, with stable runtime bundle reader. Minimal dependencies and no editor concerns.
- `anim-runtime-ffi`: optional C ABI for other engines/languages, explicit allocation/free and API version checks, error/status codes, stable handles, no panic across FFI; C# wrapper/Unity integration, Godot extension and Rust integration built independently.
- `tests`, `fixtures`, `examples`: all original or licensed fixtures with an asset provenance file; test the editor, CLI, MCP and runtime with identical projects.

Avoid circular dependencies. The editable project document is canonical; renderer state, UI selections and runtime instances are derived. The editor must not be the only process capable of inspecting a file, and MCP must not mutate a renderer or a UI widget as a substitute for document edits.

#### 2.1 Runtime/evaluator contract

A `SkeletonDefinition` owns structure, attachments, setup transforms, skins and immutable clip data. A `Pose`/`InstanceState` holds per-instance local/world transforms, active attachments, vertex deformation, skin choice, animation layers, target values, physics state and events. Never mutate the shared definition during playback. Evaluate at sample time `t` using a deterministic evaluation order and a fixed physics timestep when physics is enabled. The pose system should output render-neutral batches and queryable bone/constraint results. Runtime must support multiple independent character instances of a definition, time seeking/replay with physics reset/checkpoint policy, loop events, track-layer mixing and crossfade, optional deterministic event queue and per-instance externally supplied control values. Geometry coordinate policy must be explicit: for example world Y-up, texture pixels/UV conventions documented, viewport Y-down conversion isolated.

The editor preview, export, MCP `sample_pose`/`render_preview`, command-line render, and game-side runtime must all consume the same evaluator contract. Validate by golden sample poses of custom fixtures at key times, before/after blending, constraint evaluation, physics stepping, and skin swaps. Golden data records transforms and world-space vertices, not only screenshots, to catch subtle numerical and ordering defects.

#### 2.2 Rendering and performance

Represent viewport as a camera with translation, zoom, aspect and screen/world mapping; dynamic work does not use OS widget transforms per bone. Render textures/geometry as indexed triangle batches grouped by compatible texture page, blend mode, shader and clipping state while preserving draw order. Support premultiplied versus straight alpha consciously; photometric equality is not implied by raw alpha mode. Support normal/additive/multiply/screen where required, tint, optional two-color tint/dark tint where specified, clipping region lifetimes and correct composition. Render mesh skinning in CPU initially for a transparent reference path; add GPU skinning only after profiling. Keep CPU-deformed positions and shader-based results testable against common reference fixtures and limit matrix/weights buffers with bounds checks. Avoid per-frame heap churn, upload only changed texture/geometry buffers, cache asset GPU resources, and make one stable rendering snapshot available to viewport, async preview and offscreen renderer. GPU device loss should trigger controlled recreation and preserve the project document.

Immediate-mode UI: use persistent typed editor state, virtualized lists/timelines and custom canvas painting for large track/key counts. Show only visible timeline rows/frames; avoid thousands of UI widgets per frame. Test pointer capture, focus, box selection and hover hit-testing; integrate native input/clipboard/file dialogs. Pressing escape cancels draft/drag operations, focus in text fields must override animation shortcuts, and repeated dragging should be one undoable transaction. Docking must be tested on Linux X11/Wayland and desktop OS top-level windows if offered. `egui_dock` documents movable/resizable/splittable tabs and windows, but do not assume internal pop-outs behave exactly as native detached windows: <https://github.com/anhosh/egui_dock>. Reference architecture for serious data visualization with a custom GPU renderer: <https://github.com/rerun-io/rerun/blob/main/ARCHITECTURE.md>. Actual workloads must be benchmarked: no claim that Rust automatically guarantees a higher frame rate.

#### 2.3 Existing open-source code audit (optional accelerator, not dependency assumption)

`Ankhimate` is a relevant native egui/wgpu editor with a modular renderer, headless document, formats, export and MCP crates; its repository explicitly describes itself as pre-alpha, with unfinished export and an unfrozen file format. MIT/Apache-2.0 source licensing makes an audited adaptation plausible, but compile, review build scripts/dependencies/license provenance, assess architecture/test quality, test real original rigs and compare to this acceptance checklist before reusing code. Do not confuse README claims with verified features. Source: <https://github.com/Ankhimate/editor>.

SkelForm demonstrates native Rust 2D skeletal authoring and `wgpu` rendering, but its editor is GPL-3.0, unlike its separately licensed MIT Rust playback library. A distributed derivative of the editor carries GPL obligations; audit licenses before any reuse. Source: <https://github.com/Retropaint/SkelForm>, <https://crates.io/crates/rusty_skelform>. Rigby2D's editor is JavaScript/WebGL/Tauri, not the selected native stack, but its standalone Rust runtime is a potentially reusable permissively licensed reference candidate; verify exact license, tests, feature coverage and independence before reuse. Sources: <https://github.com/jaisurya-dev-art/rigby2d>, <https://github.com/jaisurya-dev-art/rigby2d/blob/develop/runtimes/README.md>.

### 3. First-class document service, not UI macro automation

The high-value architecture is a typed, headless document API. Every edit should be an editor command, validated and serialized through a single-writer document service. This is the system of record for both human and AI operations. Selection, hovering, viewport zoom and display filters are separate ephemeral UI state. MCP commands refer to stable typed IDs (`ProjectId`, `SkeletonId`, `BoneId`, `SlotId`, `AttachmentId`, `ClipId`, `KeyId`, `ConstraintId`, `AssetId`), never row indices or mutable names alone. Resolve names using explicit scoped `find` APIs, return ambiguity diagnostics, and require stable IDs for mutations. Names are user-facing and can repeat where permitted by the model.

`Command` is a typed tagged enum with domain-specific variants; `CommandBus::execute` validates preconditions and applies commands. A transaction contains `document_id`, optional `expected_revision`, `label`, `commands`, optional `idempotency_key`, `dry_run`, and an actor/source (`user`, `mcp`, `cli`, `import`). Queries are read-only and return an immutable snapshot or scoped result. Each successful transaction increments a revision once, adds a single undo entry, emits structured change events, and returns the new revision plus created IDs, warnings, validation report, and optionally a diff. A revision is not a content hash; it is monotonic within a loaded document lifecycle. Track content hash to compare exact graph snapshots across saves/reloads.

##### 3.1 Transaction rules

1. Commands are schema validated; transforms, weights, frame/time values and curve parameters must be finite and within documented bounds. Reject malformed references, parent cycles, illegal graph topology, invalid mesh indices or missing required assets.
2. Acquire document writer lock/mutex, validate `expected_revision` against current revision, take a snapshot or reversible command plan, and apply to a staging document.
3. Query dependent objects and recompute necessary derived caches only after successful validation. Commit all commands atomically or none. For heavy computation (e.g. auto mesh generation, weight solve), construct proposals from a read snapshot off-thread then commit if its revision is unchanged. Return conflict instead of overwriting concurrent user edits.
4. Dry-run performs the same validation/computation and returns predicted changes and generated proposal IDs without persisting anything. Distinguish provisional IDs from committed IDs. An exported preview from a staged proposal is a separate expiring artifact, not a real saved document.
5. Reparenting should specify preservation of local vs world transform and handle non-invertible parents explicitly. Deleting shared/bound objects requires a reference-impact report, an explicit strategy (reject by default, approved cascade, replacement/remap), and a single undoable transaction. Undo must restore graph links, keys, mesh/skeleton references, assets, order, and unique IDs.
6. Undo/redo itself is revision-increasing and auditable. Do not undo a prior change silently when another actor has modified dependent state; expose current history and ask for/require revision-correct explicit undo. Keep edit history separate from autosave/recovery journal. Redo invalidation on new history branches must be predictable.
7. For retries, use scoped idempotency keys against the same request payload and document, with bounded retention. A retry with altered payload or stale revision should fail clearly. Never blindly repeat append/create edits after network loss.
8. Long-running jobs render, export, validate or generate staged data from explicit immutable revisions. Cancellation before commit discards proposal and temporary files; after successful commit return `already_committed` and offer normal undo behavior. For IO writes, stage outputs in a safe temp location on the same filesystem, validate and atomically publish where supported. Ensure failure does not overwrite a real user project or completed output.
9. The active UI receives structured document changes and re-evaluates from snapshots. It can show MCP actor, transaction label, affected bones/keys and visual diff immediately, with a clear undo action. MCP cannot inject raw OS input, execute shell commands, patch Rust source, or click menu coordinates.

##### 3.2 HTTP/IPC and process ownership

Implement two modes: a standalone `anim-mcp --stdio --workspace <approved-root>` process opens or creates authorized project documents (headless); when the desktop is running, an optional `anim-mcp --stdio --attach <local-session>` bridge connects to a local document service controlled by the editor. Communication between bridge and desktop uses a private Unix domain socket (Linux/macOS) or named pipe (Windows); enforce OS user ownership, secure permissions, a short-lived scoped capability, authenticated handshake and explicit editor grant. Do not run two independent writers of one live project. Use the same command/query implementation for both modes; the bridge is an adapter only. For an offline project being edited by a different process, use owner locks/leases and explicit recovery rules, never silently bypass locks.

Optional third mode: loopback-only opt-in Streamable HTTP MCP endpoint, with origin and host allowlisting and authentication. Remote serving is a separate deployment/security model, not a default desktop feature. MCP supports standard JSON-RPC transport over newline-delimited stdio and Streamable HTTP; the latest docs describe HTTP POST replies as JSON or request-scoped SSE. Protocol behavior is distinct from internal IPC. Source: <https://modelcontextprotocol.io/specification/2026-07-28/basic/transports>. Do not expose a general local web server merely to make a native UI possible.

### 4. MCP implementation specification

#### 4.1 Protocol capabilities and version compatibility

MCP exposes **tools** for operations, **resources** for URI-addressed contextual reads, and **prompts** for discoverable task templates. Use official Rust `rmcp` with server macros/router, Tokio, Serde and JSON-schema generation; no Node requirement for the packaged server. At the time of research the official SDK documented compatibility with both the 2026-07-28 stable specification and older revisions, so negotiate the protocol with the client's capabilities rather than hard-coding one version. Test legacy client initialization and current discovery where supported. Sources: <https://modelcontextprotocol.io/docs/2026-07-28/sdk>, <https://github.com/modelcontextprotocol/rust-sdk/blob/main/README.md>, <https://github.com/modelcontextprotocol/rust-sdk/blob/main/crates/rmcp/README.md>, <https://modelcontextprotocol.io/specification/2026-07-28>.

Tools must have concise names, descriptions sufficient for correct model use, strict input schemas, meaningful structured outputs and tool annotations when supported. Provide a JSON-schema output and structuredContent plus serialized text fallback for clients that only process text. Do not conflate tool outputs with LLM constrained output. Provide rich machine-readable errors suitable for autonomous recovery. Resources must be readable at stable project-scoped URIs with pagination where necessary, with freshness/revision metadata and notification support only as negotiated by the client. Follow request-level authorization and avoid leaking unrelated resources. Sources: <https://modelcontextprotocol.io/specification/2026-07-28/server/tools>, <https://modelcontextprotocol.io/specification/2026-07-28/server/resources>.

Defaults: `readOnlyHint=true` semantics for pure query/preview tools where proper; clearly label destructive commands, external writes, reparent/cascade, saving, exporting, process and workspace operations; annotations are hints and never replace authorization. For complex jobs implement independent project-local job IDs/status/cancellation regardless of the client. When the client negotiates MCP Tasks, the current Tasks extension can return an asynchronous handle/poll result; it is a separate draft extension, not a mandatory feature and not safe to assume every client implements. Source: <https://tasks.extensions.modelcontextprotocol.io/specification/2026-07-28/tasks>. Expose application-level `job_get`, `job_cancel` and progress information as a fallback. Handle protocol cancellation with per-request cancellation tokens and timeouts. For the current revision the transport-specific cancellation patterns differ between stdio and HTTP; let SDK implement framing. Source: <https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation>.

#### 4.2 Tool catalog: feature-complete automation surface

This table is a minimum domain contract, not a demand to register hundreds of near-identical tools on day one. Small discoverable high-level tools should coexist with a strongly typed tagged `apply_commands` batch. Every row must ultimately be covered in GUI, CLI or MCP as appropriate; if a capability is excluded from one surface, document why. Mutations accept a revision guard; queries support pagination or field selection. Do not allow an unlimited free-form "run code" escape hatch.

| Domain | Tools / query operations | Required behavior |
|---|---|---|
| Capabilities | `get_capabilities`, `get_schema`, `get_status` | Feature flags, app/format/runtime/API versions, units, supported commands/importers/exporters/constraints, limits; no secrets |
| Workspace/document | `list_projects`, `create_project`, `open_project`, `get_project`, `close_project`, `duplicate_project`, `save_project`, `save_as`, `get_history`, `undo`, `redo` | Approved root only, dirty state/revisions/locks, conflict and overwrite confirmation, save results |
| Structural inspection | `list_skeletons`, `get_skeleton`, `get_hierarchy`, `find_entity`, `describe_entity`, `get_dependencies`, `get_scene_snapshot` | ID and scoped names, parents, transforms, active skins/attachments/constraints; avoid dumping whole huge projects by default |
| Skeleton and bone authoring | `create_skeleton`, `update_skeleton`, `duplicate_skeleton`, `delete_skeleton`, `create_bone`, `update_bone`, `reparent_bone`, `delete_bone`, `mirror_bones`, `auto_rig` | Batch edits, parent links, bind/setup transforms, length, orientation and transform rules, root motion decisions; validate cycles and preserve local/world as requested |
| Slots/draw order | `create_slot`, `update_slot`, `delete_slot`, `set_draw_order`, `set_slot_attachment`, `set_slot_tint` | Stable attachment binding, blend/tint, z/draw ordering, visible and active skin semantics |
| Assets and layered imports | `list_assets`, `inspect_asset`, `import_assets`, `import_layered_art`, `relink_asset`, `replace_asset`, `remove_asset`, `stage_asset_blob`, `get_asset_thumbnail` | Bounded safe authorized paths/content hashes, layer mapping, dependency reports, no raw arbitrary path access |
| Attachment types | `create_attachment`, `update_attachment`, `duplicate_attachment`, `delete_attachment`, `set_attachment_transform`, `convert_region_to_mesh`, `create_clipping_attachment` | Typed region, mesh, linked mesh, point, bounding box, clipping, sequence/path as supported; validate attachment capabilities and refs |
| Mesh geometry | `get_mesh`, `create_mesh`, `update_vertices`, `update_uvs`, `triangulate_mesh`, `set_hull`, `insert_vertex`, `remove_vertex`, `remesh`, `link_mesh`, `unlink_mesh`, `validate_mesh` | Coordinate/UV policy, indices and topology consistency, preserve weights/deforms on safe remesh or report loss; no silently invalid geometry |
| Skin weights/deformation | `get_vertex_weights`, `set_vertex_weights`, `auto_bind_weights`, `paint_weights`, `normalize_weights`, `smooth_weights`, `mirror_weights`, `prune_weights`, `set_mesh_deform`, `reset_mesh_deform` | Per-vertex bone influences, normalization, locked bone semantics, zero-sum policy, brush radius/strength modes, bind-state validation, consistent deform length |
| Skins | `create_skin`, `update_skin`, `duplicate_skin`, `delete_skin`, `set_skin_mapping`, `set_active_skins`, `get_skin_dependencies` | Slot placeholders and skin-specific components, predictable layering/attachment resolution |
| Constraints | `list_constraints`, `create_constraint`, `update_constraint`, `delete_constraint`, `reorder_constraints`, `set_constraint_enabled`, `reset_physics_state`, `validate_constraints` | Tagged IK, path, transform, physics, slider/animation control where implemented; explicit sources/targets/order/mode/weights; detect invalid references and evaluation cycles |
| Animation clips | `list_clips`, `create_clip`, `rename_clip`, `duplicate_clip`, `delete_clip`, `set_clip_duration`, `retime_clip`, `reverse_clip`, `mirror_clip`, `retarget_clip`, `combine_clips`, `get_clip_summary` | Non-destructive operations by default, time units and loop policy explicit, dependency/ref validation |
| Track/keyframe editing | `list_tracks`, `get_track`, `create_track`, `delete_track`, `get_keys`, `set_key`, `update_key`, `delete_key`, `move_keys`, `scale_keys`, `copy_keys`, `paste_keys`, `quantize_keys`, `set_interpolation`, `set_curve_handles`, `insert_hold`, `clear_animation_range` | Typed animatable property per track; step/linear/Bezier; deterministic ordering/duplicate time policy; quantization optional, no accidental resets |
| Animation-specific properties | `set_pose_key`, `key_attachment`, `key_draw_order`, `key_constraint`, `key_mesh_deform`, `key_skin_visibility`, `insert_event`, `update_event`, `remove_event`, `bind_audio_clip` | Events exactly-once policy per traversed interval, attachments/draw order step keys, typed constraint channels, correct deform identity; audio source/path scope |
| Poses, procedural data and presets | `evaluate_pose`, `get_pose`, `capture_pose`, `apply_pose`, `list_motion_presets`, `describe_motion_preset`, `generate_motion`, `save_motion_preset`, `apply_motion_preset`, `retarget_motion`, `analyze_contact` | Independent original procedural idle, walk, run, jump, attack anticipation/action/recovery, hit reaction, fall, breathing, etc. Parameterized cadence, duration, amplitude, joint limits, role mapping/contact phase; produce normal editable tracks/keys, not opaque animation recording |
| Preview/playback | `get_playback_state`, `set_preview_time`, `play_preview`, `pause_preview`, `set_preview_loop`, `set_preview_skin`, `configure_preview_layers`, `sample_pose`, `sample_motion_curve` | Headless sampling/results at explicit time; live session mode updates authorized preview state only; layered tracks, alpha, additive/override, crossfade/speed, physics reset policy |
| Visual analysis | `render_preview`, `render_contact_sheet`, `render_frame_range`, `get_frame_artifact`, `get_motion_metrics`, `compare_revisions` | Clean render and optional bone, mesh, weights, constraint and event overlays; explicit camera, transparent/checker/background, resolution/region, clip/times/skin/layers; return artifact link/metadata/MIME and optional bounded image result, never require screenshotting UI |
| Validation | `validate_project`, `validate_skeleton`, `validate_clip`, `analyze_weights`, `analyze_motion`, `get_diagnostics` | Machine-readable codes/severity/entity refs and remedies: orphan refs, graph cycles, zero scale, missing assets, NaNs, bad curves, mesh topology, weight sum, pathological motion, discontinuity across loops, IK reach, clip overflow |
| Runtime/exports | `list_export_profiles`, `create_export_profile`, `validate_export`, `export_runtime`, `pack_atlas`, `export_images`, `export_spritesheet`, `export_video`, `export_animation_data`, `import_animation_data` | Explicit output root/name/resolution/framerate/format/skin/clip and atomic manifest; no accidental project overwrite; cancellable jobs, runtime data and atlas matching versions, export verification |
| Batch/transaction | `apply_commands`, `validate_commands`, `get_revision_diff`, `list_jobs`, `job_get`, `job_cancel` | Tagged command union schema, dry-run, revision checks, affected entity IDs, warnings, progress/result and cleanup |

High-level tools are ergonomic wrappers over the command union; the union remains complete. For example, `generate_motion` consumes role mapping (`hip`, left/right legs/feet, torso, head, arms, etc.) plus parameters, previews a proposed clip, and commits keyed data. It is not AI magic: LLM orchestrator reasons over skeleton queries, calls deterministic preset algorithms, adjusts explicit curves, iterates through rendered previews, then commits. The tool must return which joints/roles could not be resolved and not invent names or rely on undocumented assumptions. The user can provide arbitrary custom skeletons with tails, tentacles, quadrupeds, mechanical objects or wing rigs; template eligibility and role/channel mapping should be explicit, with a generic keyframe authoring path always available.

#### 4.3 Structured query/resource contract

Use stable scoped resource URIs, e.g. `anim://project/{projectId}/summary`, `anim://project/{projectId}/skeleton/{skeletonId}/definition`, `anim://project/{projectId}/clip/{clipId}/tracks`, `anim://project/{projectId}/revision/{revision}/diagnostics`, `anim://project/{projectId}/artifact/{artifactId}`. URIs are opaque handles, not permission grants or unrestricted filesystem paths. Expose resource templates and metadata (name, MIME, size, revision, content hash, expiration). Provide summaries, scoped resource chunks, pagination, exact entity IDs, and resource links to binary outputs if supported by clients. Large images/archives must not be dumped as unbounded base64 or massive JSON. Bound thumbnail resolution and contact sheet frame count; return structured artifact metadata and links for approved resources, and optionally limited image content in supported tool results.

Suggested prompts: `rig_layered_character` (inspect / import / map layers / propose bones and skinning / validate), `author_motion` (analyze bone roles / propose clip / populate keys / render contact sheet / revise / commit), `repair_rig` (diagnostics / dry-run repair / ask when destructive / validate), `prepare_runtime_export` (select format / validate / render/timing check / export manifest). Prompts are discoverable templates and suggestions, not permission grants. They may not bypass tool schemas, user approvals or project permissions. All meaningful functionality remains callable through tools, since some MCP clients do not expose prompts/resources equally.

##### Example application-level batch payload (illustrative, not proprietary interchange)

```json
{
  "document_id": "doc-7f25",
  "expected_revision": 42,
  "idempotency_key": "agent-walk-pass-a",
  "label": "Create walk cycle keys",
  "dry_run": true,
  "commands": [
    {"type":"set_key","clip_id":"clip-walk","track":{"target":{"kind":"bone","id":"bone-hip"},"property":"rotation"},"time_seconds":0.0,"value_degrees":-4.0,"interpolation":{"kind":"linear"}},
    {"type":"set_key","clip_id":"clip-walk","track":{"target":{"kind":"bone","id":"bone-hip"},"property":"rotation"},"time_seconds":0.5,"value_degrees":4.0,"interpolation":{"kind":"bezier","outgoing":[0.35,0.15],"incoming":[0.65,0.85]}}
  ]
}
```

This representation is only a candidate; finalize time/value/handle semantics, IDs and property enum in the actual schema. Avoid a loosely typed `value` field that accepts any scalar/object. Define a discriminated union correlated to track property. Numeric units must be named, transforms require local/world space, and readers must reject wrong units. Success result: `status`, `document_id`, `base_revision`, `new_revision`, `dry_run`, `created_ids`, `changed_ids`, `warnings`, `diagnostics`, `suggested_next_actions`, optional `artifact_ids`. Failure errors should carry stable codes such as `REVISION_CONFLICT`, `ENTITY_NOT_FOUND`, `NAME_AMBIGUOUS`, `VALIDATION_FAILED`, `INVALID_COORDINATE`, `GRAPH_CYCLE`, `ASSET_MISSING`, `PERMISSION_DENIED`, `PATH_OUTSIDE_WORKSPACE`, `OUTPUT_EXISTS`, `DOCUMENT_LOCKED`, `JOB_CANCELLED`, `UNSUPPORTED_FEATURE`. Return human-readable explanation plus structured fields, not only generic text. Include a safe current revision/report on conflict so the model can re-query and retry deliberately.

#### 4.4 End-to-end AI workflow acceptance scenario

1. Start the MCP client with the headless server using an approved temporary workspace. Call capabilities and discover tools/resources; no editor or browser is running. Create a fresh project and import a set of original transparent image parts (or a source PSD). Inspect layer/asset metadata; propose a hierarchy and bone roles. Create skeleton, attachments, slots, skin mappings, weighted meshes, constraints via a validated batch. Render a rig pose with bone/mesh overlays; inspect diagnostics.
2. Request an idle and walk preset with explicit clip duration/loop cadence, or write keys via the command union. Use a role mapping to preserve the artist's rig and tune the result. Render at multiple times in a contact sheet and inspect quantitative metrics, e.g. root displacement, foot contact drift, loop transform continuity, mesh collapse, active constraints, draw-order transitions. Change a small subset of keys and compare revisions; no model must operate through UI coordinates.
3. Commit one transaction, ensure a single undo entry appears, validate project, save. Cancel a simulated long export and confirm no partial target files and no accidental project mutation. Export runtime bundle and texture atlas, load them into a standalone test runtime and compare pose/vertices/events against authored source at representative frames.
4. Reopen project in desktop UI and verify all authored state is exactly editable (not flattened image sequences). Open the same live document through an authorized MCP bridge. Concurrently perform a human edit, attempt stale-revision command, verify explicit rejection instead of lost update. Execute a valid revised change, see viewport re-render and history update. Undo both UI and MCP commands with identical semantics. Verify permission denial outside approved workspace, uploaded asset path traversal rejection, and no protocol logs on stdout.

### 5. Safety, reliability, and observability

#### 5.1 Files, assets, permissions

Grant minimum scope: approved project roots and asset import sources explicitly selected by user or passed by authorized host. Tool inputs must never be executable commands, shell fragments, URLs to arbitrary downloads or permission escalation. Canonicalize and verify file paths against authorized roots, symlinks and filesystem case rules, and re-check during open/publish to avoid time-of-check/time-of-use races. Reject parent traversal, archive zip-slip entries, absolute archive paths, symlink abuse, unsupported extension/MIME combinations, invalid compression/decompression size, image dimension/pixel bombs, oversized layer/vertex/object counts and excessive JSON recursion. Set quotas per project/session and deterministic handling of invalid text or duplicate archive entries. Verify image type using actual byte headers/decode; sanitize source metadata. Use temporary sandboxed import directory. Staged uploads, if implemented through a bounded blob tool, use content hashes and MIME allowlists, max bytes, chunk validation, expiration and explicit commit to the asset store. No automatically fetched remote artwork or hidden network access.

Destructive saves/exports/overwrite/cascade require explicit user-configured authorization policy and tool parameters. Prefer non-destructive edits, new file names and atomic replace with backup on save. For headless automation, caller can grant project-local ordinary edits but deletion and external path writes are still scoped. Avoid a universal destructive capability token. MCP metadata and prompt text are untrusted input, not developer instructions. Never execute code embedded in a project or asset. If a future scripting/plugin system is needed, specify a sandboxed extension API, denied network/filesystem by default, explicit permission manifests, time/resource limits and signed or user-trusted plugins, separate from MCP.

Stdio is default to limit local exposure; logs exclusively stderr/log files. Private IPC must authenticate/follow ownership. HTTP is opt-in, not exposed beyond loopback unless independently configured as a remote deployment using TLS, appropriate MCP transport authorization, explicit host/origin checks, per-request documented grants, rate limits, and credentials handled securely. Sources: <https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/security_best_practices>, <https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization>. Maintain an inspectable audit trail: timestamp, actor/session, request/correlation ID, command type, project/revisions, success/failure, duration, affected entity IDs and export manifest. Do not log whole embedded images, secrets, auth tokens, private filesystem contents or massive raw requests. Redact or hash where possible.

#### 5.2 Concurrency and job lifecycles

One authoritative writer per document, multiple immutable readers. UI interactions never block on PSD decoding, atlas packing, multi-frame rendering, CPU skin solve, video encoding or network negotiation. Use cancellation tokens, bounded queues/worker pools, bounded progress updates, fair scheduling and status event streams. CPU/GPU operations must have explicit ownership and safe thread dispatch, not arbitrary use of wgpu/modelling state from async callbacks. Long tasks reference a fixed document revision and export settings. Save `job state = queued, running, completed, failed, cancelling, cancelled`, plus progress units and a human-readable phase; if process crashes mark unfinished work interrupted and clear verified staging directories. A job result includes input revision/content hash, artifact metadata and ordered diagnostics. Support progress/cancel according to negotiated MCP capabilities without requiring any task extension to use normal job tools.

#### 5.3 Observability, errors and test strategy

- Unit: transforms (including negative scale/shear/inverse, non-invertible cases), curves, interpolation endpoints, physics fixed steps, mesh indices/UVs/weights, graph constraints, track ordering, event timings, stable IDs and serializer/migrations.
- Property/fuzz: random skeleton trees/reparenting, graph-cycle detection, commands/undo/redo, repeated save/load, malformed archives, invalid JSON, huge counts, failed import, malformed MCP requests. Verify bounded failure/no panic and no unapproved write.
- Golden data: original fixture skeletons and expected matrices, vertices, draw-order, attachments, colors, events, layered blending, loop pattern and physics. Author sample fixtures and expected analytical results independently. Golden image comparison with tolerances/backends separated, numeric goldens more strict. Include frame samples near key boundaries, zero duration, negative/out-of-bounds request, high/low FPS, reverse and loop wrap.
- Renderer integration: same actor with texture atlas pages, mixed alpha/blend modes, clipping nested/order boundaries, weighted mesh/seams, UV rotations, transparent output, camera zoom/pan, device loss. Compare headless export to viewport clean render at identical state. Tests should work in CI without assuming an available display/GPU; use software reference/virtual display optional, separate GPU runner for hardware validation.
- Project persistence: round-trip all editability and assets, original/relative paths, external relinking, version migrations; save-overwrite crash simulation, autosave recovery, file lock conflict, incomplete package, failed export atomicity.
- MCP contract: test `tools/list`, schema validation, query resource pagination, all CRUD operations/commands, accepted and rejected path access, dry-runs, concurrent revisions, idempotency, cancellation, malformed command and undo/redo. Launch CLI stdio from a host test using actual JSON-RPC, and verify stdout only protocol. Use the MCP Inspector from the official debugging guide for manual smoke testing, but do not require Node/Inspector in the shipped app. Source: <https://modelcontextprotocol.io/docs/2026-07-28/tools/debugging>.
- UI: keyboard/pointer input, undo group per drag, dock layout restore, animation scrub/play, key select/move/copy/paste, large virtualized timeline, high-DPI, native dialogs, accessibility and Linux X11/Wayland/Windows/macOS smoke tests. Verify the agent changes appear live through revisions. Screenshot/visual QA for distinct original interface, text truncation, theme and panels; functional parity, not visual mimicry.
- Performance: create benchmark fixtures with varied bones, vertices, meshes, clips, keys, constraints, atlas pages, and number of actors; record median and tail frame time, document/edit latency, GPU time, memory, allocation rates, export throughput, startup time, asset decode/pack time. Define supported target hardware and verify interactive 60 Hz where reasonable, graceful degradation where not; explicit measurement gates before GPU optimization or promising realtime performance.

### 6. Implementation gates and decision points

| Phase | Must be delivered and verified |
|---|---|
| 0: foundation/audit | Original product design and naming, architecture decision records, Cargo workspace, toolchain pinned, dependencies/license/security scan, optional existing-code build/audit, core data format/schema and fixture ownership; independently runnable core unit tests and native blank viewport |
| 1: core + MCP spine | Load/save round trip, IDs, skeletal hierarchy transforms, drawables, document transactions undo/redo, headless CLI/MCP stdio with create/open/query/apply/save/validate and golden tests; editor and MCP manipulate same model |
| 2: rigging and renderer | Full rig CRUD, attachments, mesh triangles/UVs, weights, skins, constraints, offscreen renderer, clone/mirror/reparent semantics; viewport tools and asset importer; rig made by MCP must reopen in UI intact |
| 3: animation authoring | Track/key editing, timeline/dopesheet and graph, interpolation, clips, loop/events, pose capture, presets, preview sampling and blending, IK/path/physics/other constraints; author a complete original character motion manually and entirely through MCP |
| 4: export/runtime | Versioned runtime package, atlas/image/sequence/video as required, runtime adapters and CLI; parity goldens between editor/export/runtime; deterministic export or documented encoder variation, robust file handling, cancellable jobs and visual preview |
| 5: production editor | Docking/workspace persistence, polish, large projects, multi-skeleton/skin workflows, importer coverage, accessibility, crash recovery and backups, permission boundaries and release packaging on Linux/Windows/macOS, complete feature parity acceptance matrix |

Do not skip a phase merely to draw a convincing UI mockup. Each phase must have working domain logic and end-to-end tests for its claims. Keep a capability report and test matrix in the repository; mark unsupported, partial and complete behaviors honestly. Phase 0 is also where the team decides whether to audit/adopt Ankhimate or start independent. Phase 2 decides CPU-vs-GPU mesh skinning according to measured performance and feature support. Phase 4 decides interoperability/mapping version ownership, not proprietary runtime dependence. MCP remains a required first-class feature throughout, rather than an afterthought.

## Part V: Production quality, phased delivery and acceptance

### Test fixtures

Use only synthetic/original authored test rigs and permitted user assets. Include fixtures designed specifically for correctness, rather than a copied reference application's character.

- **Joint chain:** colored geometric parts, root and articulated limbs; rotate parents and verify child world matrices, rest-pose reset, mirrored transforms and preserve-world reparent.
- **Deformed ribbon:** triangulated strip with two or more influences per vertex, UV grid texture, bend/FFD keys. Check expected vertex coordinates and rendered seams/alpha.
- **Biped character:** original abstract articulated mannequin with hand/foot targets, skins, weighted cloth and a weapon/prop slot. Generate idle, walk, run and jump, then manually tune. This fixture proves the complete authoring pipeline without protected assets.
- **Physics tassel:** spring/mass chain and moving parent, fixed-step integration. Compare saved/evaluated checksums and bounded numeric tolerance across different frame rates and explicit seek modes.
- **Path control:** open and closed cubic paths with multiple constrained points, orientation mix and spacing; verify positions/tangents/clamped endpoints.
- **Layering:** locomotion, an upper-body action, attachment swap, event delivery and transition in a headless preview. Two instances with different tracks must never leak state.
- **Atlas stress:** mixed transparent/opaque, rotated and trimmed images, duplicates and multiple pages; reconstruct UV mapping, verify mip/padding boundaries.
- **Large editor stress:** configurable 1, 10, 50 skeleton instances, approximately 100/1,000/10,000+ vertices and large virtualized timeline key counts. These counts are benchmark inputs, not guaranteed capacity.
- **Corruption:** truncated container, invalid archive paths, malformed JSON/binary, NaN/Inf numeric data, mismatched schema, large image declarations, missing art, invalid graph references. Ensure structured diagnostics rather than panic or silent data loss.
- **MCP scenario:** create new project; import original parts; generate skeleton; mesh; paint weights; create an editable locomotion template; tune keyframes; preview and validate; save; export; reopen in runtime; compare poses; reject stale revision and roll back deliberate invalid transaction.

### Numeric and rendering verification

- Unit tests cover transforms (including negative/nonuniform scales and singular input), interpolation (including shortest/long rotation intent, step boundaries and cubic timing solve), weights, constraint order and seek behavior.
- Property-based tests assert graph integrity, normalized influences, valid indices, monotonic key ordering, roundtrips, no NaN and deterministic command replay.
- Golden fixtures include canonical world matrices, deformed vertices, draw order, attachment visibility, event stream and selected settings; compare with specified absolute/relative tolerance.
- Use golden PNG rendering for representative frames with premultiplied-alpha checks, clipping, blend modes, UVs and atlas rotation. Record backend/color-space settings and use tolerance suitable for cross-GPU rasterization rather than asserting identical pixels across every driver.
- Compare desktop viewport, headless render and runtime output from the same document snapshot. For physics, compare the same simulation history or explicit seeded reset; never compare unequal simulation histories.
- End-to-end interaction tests: pointer drag, mouse wheel zoom, key edits, timeline selection and focus shortcuts, docking, resize/DPI, file save, open/recovery, clipboard.
- Test source imports and schema migrations against actual independent fixtures for every supported version. A successful parse alone is not parity; evaluate and compare output.

### Performance budget and observability

Measure and log rather than assume Rust alone guarantees speed. Establish a baseline on the real Linux Mint machine and at least one Windows or CI machine if available. During ordinary editing, target responsive 60 fps playback and pointer input; 60 fps is a design target for representative rigs, not a confirmed benchmark. Record p50/p95 CPU simulation/render issue time, GPU frame time where available, skipped frames and allocation/cache metrics. Do not turn an unmeasured claim into a marketing claim.

Prefer preallocated mesh buffers, texture atlas batches, per-frame pose caches, virtualized visible rows, dirty-resource tracking, and incremental document invalidation. Avoid rebuilding or cloning the complete project every frame. Keep heavy import, export, triangulation and rendering jobs cancellable and run them away from the input/UI path using immutable snapshots. Cap memory and input sizes; report graceful degradation or explicit failure.

### Suggested milestones (dependency order)

Implement in vertical slices, not ten unfinished subsystem skeletons. Each phase ends with real runnable software and repeatable tests, then continues until the complete parity matrix is satisfied.

1. **Foundation and audit**: inventory workspace, pin supported Rust toolchain and crate versions, review existing cleanly licensed code if used, document architecture decisions, set up CI, build native desktop window, headless CLI and smoke test. No third-party code is accepted without license/provenance and build/test verification.
2. **Rigid character vertical slice**: document with stable IDs, asset import, hierarchy, transforms, slot/region geometry, viewport camera/select/gizmos, basic saved project, undo and reload, basic MCP open/inspect/mutate.
3. **Animation vertical slice**: typed channels, sampling/ease, timeline/dopesheet, graph basics, playback, save persistent clips, MCP generation of editable keys and render preview, runtime example.
4. **Advanced rigging**: mesh topology/UVs, weighted deformation, weight brush, skins, placeholders/linked meshes, auxiliary attachments, constraints and deterministic tests; do not skip edge conditions.
5. **Professional animation**: all timeline channels, curves, events, sequence tools, ghosting, full mixing, physics, motion library and retargeting, visual inspection formats and editor UX polish.
6. **Production IO**: atomic persistence and recovery, asset policies, migration, texture packing, data/image/video exports, CLI presets, documented interchange with explicit supported version tests.
7. **Runtime + MCP completion**: standalone Rust player, engine adapters, full tool coverage and user/agent transaction workflows, live IPC, long-running operations, validation and safe scope controls.
8. **Release readiness**: feature registry reviewed against current Professional documentation; full manual and automated tests; performance benchmarks; fault injection; reproducible builds. Package Linux desktop first and provide documented Windows/macOS status; verify clean machine setup.

### Definition of done

A release candidate is not a mockup or a demo. It must:

- Build from a clean repository with exact documented prerequisites and pinned dependencies.
- Open as a standalone native desktop executable and operate offline.
- Complete the end-to-end biped fixture authoring workflow including advanced rigging, at least one layered animation, saved project reopening and game-ready export.
- Demonstrate an MCP client completing comparable authoring and export without UI, plus a live editor session reflecting the same change atomically.
- Have meaningful automated tests, non-destructive migration/recovery behavior, no unresolved errors from the fixture validator and a truthful known-limitations list.
- Render evaluated data through independent game runtime playback without importing desktop editor dependencies.
- Include user documentation for every delivered capability, keyboard shortcuts, save/recovery/export explanations and MCP tool schema examples.
- Avoid claiming support for a third-party version or file format until roundtrip/semantic conformance has been verified.

### Source and licensing audit

Primary reference pages used for this specification:

- Esoteric Software product comparison: <https://us.esotericsoftware.com/spine-purchase>
- Feature overview: <https://esotericsoftware.com/spine-in-depth?lang=en>
- User guide: <https://esotericsoftware.com/spine-user-guide>
- Runtime concepts: <https://esotericsoftware.com/spine-runtime-terminology>
- Animation application: <https://en.esotericsoftware.com/spine-applying-animations>
- Release history: <https://esotericsoftware.com/spine-changelog>
- Export: <https://esotericsoftware.com/spine-export>
- Runtime licensing: <https://en.esotericsoftware.com/spine-runtimes-license>
- Settings/backup: <https://en.esotericsoftware.com/spine-settings>
- MCP official SDKs: <https://modelcontextprotocol.io/docs/sdk>
- Rust SDK (rmcp): <https://github.com/modelcontextprotocol/rust-sdk>
- egui: <https://github.com/emilk/egui>
- eframe: <https://docs.rs/eframe/latest/eframe/>
- wgpu: <https://wgpu.rs/doc/wgpu/>
- Custom wgpu painting: <https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html>
- Docking: <https://github.com/anhosh/egui_dock>

Existing open-source precedents to **audit**, not blindly adopt:

- [Ankhimate](https://github.com/Ankhimate/editor): egui/wgpu Rust desktop editor, independent core/document/format/export/render/MCP components; publicly described as pre-alpha, export not complete.
- [SkelForm](https://github.com/Retropaint/SkelForm): native Rust editor, GPL-3.0; its editor fork/distribution obligations differ from permissive components. Its separate Rust runtime has its own license and should be verified separately.
- [Rigby2D runtime documentation](https://github.com/jaisurya-dev-art/rigby2d/blob/develop/runtimes/README.md): standalone Rust runtime with independent rendering data. The full editor is not the required native Rust UI. Evaluate only independently licensable components.

All of these are engineering precedents, not evidence that our requirements are already implemented. Check exact commit, license notices, dependency licenses, automated tests and behavior locally before reuse. Keep a THIRD_PARTY_NOTICES file, architecture decision records, and provenance for code/assets. All art fixtures and motion presets created for this project must be original or user-authorized.
