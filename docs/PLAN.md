# Luma Studio implementation plan

| Slice | Code and contracts | Exit evidence |
|---|---|---|
| Foundation | Rust 1.100 workspace, GTK 4.10+, serde, typed IDs, project v2 with v1 migration, transactions | Offline build, invalid batches leave revision untouched, undo and redo |
| Character | Rig transforms, import, slots, camera, software and Vulkan textured draws, portable .rigproj v2 | Compare saved and reopened fixture, picked joints and animated geometry |
| Animation | Clip folders, retiming, graph, pose library, audio cues, headless tools | Sample subframes, author keys without changing setup, preview real PNG |
| Rigging and production animation | Mesh, weights, constraints, skins, mixing, motion library | Analytic transform and solver fixtures, layered event and loop tests |
| Publishing | Standalone runtime v1, atlases, video, audio, profiles, Godot 4 | Load a fresh package independently, compare vertices and pixels |
| Automation and hardening | Headless and live stdio, private session bridge, safety, jobs, QA | Exercise client, stale edits, cancellation, limits, recovery and platform gates |

Track actual coverage and outstanding release criteria in [the requirement matrix](IMPLEMENTATION_STATUS.md). The source spec and implementation prompt remain the acceptance authority.
