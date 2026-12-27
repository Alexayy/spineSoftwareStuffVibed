# Godot 4 players

Use the native player for real-time IK, bone controls, animated constraints, arbitrary skin stacks and layered clips. The sampled player below provides fixed-rate playback without loading a native library. Both draw textured triangles in the same Godot renderer.

## Live player

1. Export a runtime bundle, for example `luma-cli export Workspace/Beacon.rigproj Beacon`. The native player consumes this directory directly.
2. Copy `adapters/godot/luma_live.gd`, `luma_player.gd`, `luma.gdextension` and the packaged native library together to `res://luma/`. For a source build run `cargo build --release --locked -p luma-bridge`. Copy `adapters/godot/luma.gdextension.in` as `luma.gdextension` and copy `target/release/libluma_bridge.so` on Linux x64 or `target/release/luma_bridge.dll` on Windows x64. The GDExtension entry point uses the Godot 4.2 ABI. The tests run on Godot 4.8.
3. Keep the bundle in a real directory. During development `res://Beacon` works with a loose folder. For an exported game use an unpacked folder alongside the executable or under `user://`. Rust cannot read through a Godot PCK archive.
4. Add this script to a Node2D. Place the node in the camera's field of view.

```gdscript
extends Node2D

var actor := preload("res://luma/luma_live.gd").new()

func _ready() -> void:
    add_child(actor)
    if actor.load_bundle("res://Beacon") != OK:
        push_error(actor.last_error)
        return
    actor.playback_notice.connect(func(track, clip, tick, kind, payload):
        if kind == "authored":
            print(track, clip, tick, payload.name))
    actor.play("Walk")
    actor.play("Wave", 1)
    actor.set_mask(1, ["arm right"])
    actor.mix_track(1, 0.7)
    actor.set_skins(["Lagoon"])
```

Play starts automatic advancement. Set `actor.playing = false` to step with `actor.advance(seconds)` manually. Other times use 120,000 ticks per second. Call `actor.play("Idle", 0, true, 24000)` for a 200 ms crossfade. The second argument selects the track. For a delayed or reversed action use `actor.enqueue("Walk", 0, false, 6000, 12000, "reverse_with_events")`. Use `actor.set_mask(1)` to remove a mask, `actor.mix_track(1, 0.5, true)` for additive blending and `actor.stop(1, 12000)` to fade out that layer.

For a rig with an IK constraint, pass its target bone name to `actor.set_target("Hand goal", actor.get_local_mouse_position())`. The goal stays in actor-local Godot coordinates as the target's parent animates. To override a bone transform in its parent's space, use `actor.set_control("Root", Transform2D(0.1, Vector2(5, -7)))`. Release either override with `actor.clear_control(bone_name)`. A target changes the specified bone. A chain follows it when the rig has an authored IK solver. The test fixture creates that solver independently of the basic Beacon demo.

`actor.bundle` lists bone names, clips, assets and skins. `actor.tracks` contains current clip IDs, ticks and queue counts. Query `bone_active(name)`, `bone_transform(name)` and `hit_test(local_point)` for sockets and gameplay. Use `actor.command({"op":"speed","track":0,"speed":1.5})`, `{"op":"hold","track":0}`, `{"op":"resume","track":0}` or `{"op":"reset_physics"}` for additional controls. Commands return a Godot error code and populate `last_error` on failure. Failed evaluation preserves the actor's previous pose. Use `close()` to release the active bundle before freeing the node. Node destruction releases a remaining native handle.

Each native update evaluates, clips and serializes the new pose synchronously. Set a stationary goal once. Profile large meshes and many actors on the intended target. A request is limited to 1 MiB and a response to 64 MiB. Use trusted bundle paths.

## Sampled player

The [Rust compiler](../crates/runtime/examples/godot.rs) loads a Luma runtime bundle and evaluates one rig at a fixed sample rate for the base appearance and each selected skin. The [Godot player](../adapters/godot/luma_player.gd) switches skins and clips, drives a game-side clock, queues actions, publishes event payloads, submits textured triangles and exposes bone transforms and hit polygons. It uses trusted build output. Keep the bundle and its generated stream together.

## Try the viewer

From the source tree, create a new bundle and add its playback stream.

```sh
work=$(mktemp -d)
cargo run --locked -p luma-automation --bin luma-cli -- demo "$work/actor.rigproj"
cargo run --locked -p luma-automation --bin luma-cli -- export "$work/actor.rigproj" "$work/runtime"
cargo run --locked -p luma-runtime --example godot -- "$work/runtime" 30
godot --headless --path adapters/godot --script res://smoke.gd -- "$work/runtime"
godot --path adapters/godot -- "$work/runtime"
```

Select an appearance and clip in the viewer’s top bar. Drag the playhead to inspect a pose. Releasing it restores the previous play or pause state.

| Key | Action |
| --- | --- |
| Left / Right | Switch clips at the same percentage through the motion |
| S | Cycle the available skins |
| Space | Pause or resume |
| R | Change direction without a jump |
| [ or ] | Pause and step one sample backward or forward |
| Up / Down | Double or halve the speed |
| Home | Seek to the start in the current direction |

## Compile a subset

The packaged executables are `luma-cli` and `luma-godot`. The compiler defaults to the first rig, 30 FPS, every clip and the base appearance plus all individual authored skins. FPS accepts 1 through 120. Run one of the following commands on a freshly exported bundle.

```sh
luma-godot "$work/runtime" 24 --skin Lagoon --clip Walk --clip Idle
luma-godot "$work/runtime" 24 --base-only
luma-godot "$work/runtime" 24 "$RIG_UUID" "$SKIN_UUID"
```

Repeat `--skin` or `--clip` with exact names or UUIDs. The compiler preserves authored order. Named skins include the base appearance. The original positional form `BUNDLE_DIR [FPS [RIG_UUID [SKIN_UUID]]]` still selects a single fixed skin when given a skin UUID. Use one skin mode per invocation.

The compiler creates `playback.rigpose.json` without replacing existing files. The adapter checks the manifest, atlas and page digests before reconstructing trimmed and rotated textures. The v1 stream keeps its default clips at the top level so older players can still use them. Additional skins share matching clip IDs, events, durations and sample times. A mismatched variant fails the load and leaves the current actor intact.

## Use in a scene

Copy `luma_player.gd` into the game and adjust the preload path. Pass the absolute location of an exported directory, or a Godot path where its original raw files are accessible. The app must include those files in its build.

```gdscript
extends Node2D

const Actor = preload("res://luma_player.gd")
var hero := Actor.new()
var companion := Actor.new()

func _ready() -> void:
    add_child(hero)
    add_child(companion)
    if hero.load_bundle("res://actors/beacon") != OK:
        push_error("Cannot load Beacon")
        return
    companion.share_from(hero)
    companion.position.x = 180.0
    hero.authored_event.connect(_on_event)
    hero.play("Walk")
    hero.enqueue("Wave", false, 0.15)
    hero.enqueue("Idle", true)
    companion.set_skin("Lagoon")
    companion.play("Idle")
    companion.speed = 0.75

func _on_event(clip: String, payload: Dictionary) -> void:
    print(clip, " ", payload.name, " at ", payload.tick)
```

- `share_from` shares decoded textures, materials and packed geometry. Each actor keeps independent skin selection, time, direction, queue, speed, visibility and draw commands. Reloading one actor preserves the other's resources.
- `skin_names` lists the compiled authored skins. `set_skin("Lagoon")` and `set_skin(uuid)` immediately change artwork, sockets and hit polygons without resetting time, pause, direction, queue or delays. `set_skin()` restores the compiled default. Use `current_skin()`, `current_skin_id()` and the deferred `skin_changed(label)` signal. The base appearance uses an empty string.
- `play(name, repeat, backwards)` replaces the current clip and clears its queue. Calling `play("Walk")` loops forward. Calling `play("Walk", false, true)` runs backward once. Use `clip_names`, `current_clip()` and `current_clip_id()` to inspect the selection. Clip selection accepts exact names or UUIDs when available.
- `switch_clip(name)` changes motion at the same normalized phase. It preserves pause, direction and looping, clears the queue and emits `started` without replaying earlier events. An unknown clip or skin returns `ERR_DOES_NOT_EXIST` without changing the active pose.
- `enqueue(name, repeat, delay_seconds, backwards)` changes clips at the next end even while looping. Its delay holds the outgoing terminal sample in playback seconds. A nonlooping clip holds its last pose. Use `queue_count()` and `clear_queue()` to manage pending actions. `stop()` clears geometry. Set `playing` to false to pause.
- `set_reverse(enabled)` changes direction in place. `is_reversed()` reports the current direction. Reverse playback mutes authored events by default. Set `reverse_events = true` for reverse crossings in [current, previous), preserving authored order within a shared timestamp. `step_samples(delta)` pauses and moves silently by actual sample indices, clamped at both ends.
- `speed` accepts 0 through 16. Automatic processing calls `advance(delta)`. Disable processing via `set_process(false)` to advance manually. `seek(seconds)` clamps and moves silently within the current clip. `current_tick` uses 120,000 ticks per second. `sample_index` identifies the last sample at or before that time. Geometry changes only when the clip, sample or skin changes.
- `started(clip)` runs on activation. `finished(clip)` runs at an end, including loop boundaries. `marker(name, tick)` and `authored_event(clip, payload)` report authored events at activation and on forward crossings in (previous, current]. The payload is a copy with ID, name, tick and optional audio metadata. The host resolves and plays audio. Signals are deferred until after the update. A single advance accepts at most 1,024 transitions and 65,536 notifications. A track accepts 256 queued entries. Excessive updates fail atomically.
- `bone_transform(name)` gives the sampled local-to-actor transform with both coordinate bases converted to positive Y down. For a world-space socket multiply it by the actor's `global_transform`. Check `bone_active(name)` before attaching to conditional bones. The complete list in `bone_names` includes inactive bones. Missing names return identity. `hit_test(actor.to_local(world_point))` returns a list of active hit attachment UUIDs. Old v1 streams without gameplay data still play but have empty bone and hit lists.

## Geometry and limits

[Mask baking](../crates/runtime/src/clipping.rs) triangulates each simple world-space polygon, clips each textured face against the resulting disjoint interiors and interpolates UVs along cut edges. Multiple masks intersect. Fully hidden draws are omitted. Animated polygons that collapse or self-intersect cause an error with clip and tick. The compiler caps the stream at 16,384 samples, 64 MiB of encoded JSON, two million combined geometry units and a separate clipping work budget. All skins and clips share these limits. Each appearance adds a complete set of poses, while textures stay shared. Lower FPS or use the subset options to fit the limits.

Godot uses nearest texture filtering and ordered CanvasItems. Normal packets with no dark tint use the standard canvas material. Two-color packets use a private shader material per actor batch, with the dark RGB contribution scaled by the inverse texture channels and dark strength. This leaves alpha coverage unchanged. Add, multiply and screen packets each request a backbuffer copy immediately before a destination-aware shader. These copies cost GPU time. Lighting, destination alpha and color management can change pixels. Headless tests verify the draw path, clipping and material selection. They do not establish pixel equivalence with the CPU renderer.

Sampling fixes the rig and each available appearance’s solved geometry at compile time. The game can move the whole actor, attach children and query hits. Changing rig controls, evaluating live IK, combining arbitrary skin stacks, mixing multiple layers and crossfading require the native evaluator. A fixed sample holds until the next sample. It does not interpolate meshes.

## Reproduce acceptance

```sh
cargo test --offline --locked -p luma-runtime -p luma-bridge --all-targets
python3 adapters/godot/check.py
```

The [integration script](../adapters/godot/check.py) needs cached Rust dependencies, Python 3 and Godot 4 on PATH. It builds a fresh original Beacon fixture with a concave mask, a hit polygon, two-color tint and all four blend modes using ordinary document commands. It runs the [smoke test](../adapters/godot/smoke.gd) and [acceptance test](../adapters/godot/acceptance.gd) in temporary directories with isolated home and XDG paths. The [skin and transport suite](../adapters/godot/skins.gd) also switches a hitbox, conditional bone and artwork independently on shared actors. It exercises reverse events, queued delays, invalid stream rollback, old streams, compiler filters, scrubber and viewer shortcuts. The [native suite](../adapters/godot/live_test.gd) builds an unbaked rig with two-bone IK, checks the solved endpoint and exercises masks, additive mixing, crossfades, reverse queues, procedural controls and native lifecycle. Tested with Godot 4.8 on Linux.
