extends SceneTree
## Run through check.py to exercise the compiler, loader and independent clocks.

const Player = preload("res://luma_player.gd")
var failures := 0
var markers: Array[String] = []
var appearances: Array[String] = []

func check(condition: bool, description: String) -> void:
    if not condition:
        failures += 1
        push_error(description)

func _initialize() -> void:
    run.call_deferred()

func assets(actor: Node) -> Array:
    var ids := []
    for batch in actor._batches:
        if batch.visible:
            ids.append(batch.packet.asset)
    return ids

func run() -> void:
    var paths := OS.get_cmdline_user_args()
    var a := Player.new()
    var b := Player.new()
    root.add_child(a)
    root.add_child(b)
    a.set_process(false)
    b.set_process(false)
    if a.load_bundle(paths[0]) != OK or b.share_from(a) != OK:
        quit(2)
        return
    a.skin_changed.connect(func(label): appearances.append(label))
    a.marker.connect(func(label, _time): markers.append(label))
    check(a.skin_names == PackedStringArray(["Lagoon", "Echo"]), "Authored skin names")
    check(a.play("Walk") == OK and a.current_clip_id().length() == 36, "Start using clip name")
    check(b.play(a.current_clip_id()) == OK and b.current_clip() == "Walk", "Start using clip UUID")
    a.advance(0.25)
    a.playing = false
    var frame := a.sample_index
    var before := assets(a)
    check(not a.bone_active("Optional") and a.bone_active("head"), "Conditional control hidden in base")
    check(a.set_skin("Lagoon") == OK and a.current_skin() == "Lagoon", "Switch by name")
    var skin := a.current_skin_id()
    check(skin.length() == 36 and assets(a) != before, "Substitute images on the same sample")
    check(a.sample_index == frame and a.current_tick == 30000 and not a.playing, "Retain paused pose")
    check(a.bone_active("Optional") and not b.bone_active("Optional"), "Independent conditional sockets")
    check(a.hit_test(Vector2.ZERO).is_empty() and a.hit_test(Vector2(60, 0)).size() == 1, "Switched hit geometry")
    check(b.current_skin().is_empty() and b.hit_test(Vector2.ZERO).size() == 1, "No cross-instance leakage")
    check(a.set_skin("Missing") == ERR_DOES_NOT_EXIST and a.current_skin_id() == skin, "Invalid selection is atomic")
    check(a.set_skin() == OK and assets(a) == before, "Restore the default artwork")
    check(a.set_skin(skin) == OK, "Switch by UUID")
    check(a.switch_clip("Idle") == OK and a.current_tick == 60000 and not a.playing, "Phase-matched switch")
    check(a.step_samples(1) == OK and a.current_tick == 64000, "Step one baked frame")
    a.step_samples(-500)
    check(a.current_tick == 0, "Step clamps to first sample")
    await process_frame
    check(appearances == ["Lagoon", "", "Lagoon"] and markers == ["step_left"], "No spurious markers")
    markers.clear()
    a.play("Walk", false, true)
    check(a.is_reversed() and a.current_tick == 120000, "Begin at end in reverse")
    a.advance(1.0)
    await process_frame
    check(not a.playing and a.current_tick == 0 and markers.is_empty(), "Reverse mutes markers by default")
    a.reverse_events = true
    a.play("Walk", true, true)
    a.enqueue("Idle", false, 0.25, true)
    check(a.advance(0.5) == OK and a.advance(0.625) == OK, "Reverse playback and terminal hold")
    check(a.current_tick == 0 and a.queue_count() == 1, "Delay is active")
    a.set_skin()
    a.advance(0.25)
    check(a.current_clip() == "Idle" and a.current_tick == 225000 and a.queue_count() == 0, "Skin preserves queue delay and overshoot")
    await process_frame
    check(markers == ["step_right", "step_left"], "Reverse markers include each crossed boundary once")
    a.set_reverse(false)
    a.advance(0.125)
    check(not a.is_reversed() and not a.playing and a.current_tick == 240000, "Change direction without jumping")
    a.play("Walk", true, true)
    check(a.advance(5000.0) == ERR_OUT_OF_MEMORY and a.current_tick == 120000, "Atomic reverse budget failure")
    check(a.load_bundle(paths[4]) == ERR_INVALID_DATA and a.current_clip() == "Walk", "Mismatched variant ticks cannot replace a working actor")
    check(a.load_bundle(paths[1]) == OK and a.current_skin() == "Lagoon", "Legacy positional single-skin compilation")
    check(a.clip_names == PackedStringArray(["Walk"]) and a.play("Walk") == OK, "Named clip filter")
    check(a.set_skin() == OK and a.current_skin() == "Lagoon", "Fixed skin remains default")
    check(a.load_bundle(paths[2]) == OK and a.clip_names.size() == 2 and a.set_skin("Lagoon") == OK, "Subset compilation")
    check(a.skin_names.size() == 1 and a.set_skin("Echo") == ERR_DOES_NOT_EXIST, "Excluded skins unavailable")
    check(a.load_bundle(paths[3]) == OK and a.play("Walk") == OK, "Original v1 without gameplay samples")
    check(a.skin_names.is_empty() and a.bone_names.is_empty() and a.current_clip_id().is_empty(), "Legacy metadata defaults")
    check(a.submitted_triangles > 0 and b.current_clip() == "Walk", "Previous actor survives bundle reloads")
    var viewer := preload("res://viewer.gd").new()
    root.add_child(viewer)
    viewer.actor.set_process(false)
    viewer._clip(viewer.actor.clip_names.find("Idle"))
    viewer._begin_seek()
    viewer.timeline.value = 1.5
    check(not viewer.actor.playing and viewer.actor.current_tick == 180000, "Scrubber pauses and seeks")
    viewer._end_seek(true)
    viewer._clip(viewer.actor.clip_names.find("Walk"))
    check(viewer.actor.playing and viewer.actor.current_tick == 90000, "Range change preserves matched phase")
    var event := InputEventKey.new()
    event.pressed = true
    for key in [KEY_S, KEY_R, KEY_HOME, KEY_BRACKETLEFT]:
        event.keycode = key
        viewer._unhandled_key_input(event)
    check(viewer.actor.is_reversed() and viewer.actor.current_skin() == "Lagoon", "Viewer skin and direction shortcuts")
    check(not viewer.actor.playing and viewer.actor.current_tick == 116000, "Viewer reverse home and single step")
    await process_frame
    check(viewer.timeline.size.x > 100 and viewer.timeline.global_position.y > viewer.clips.global_position.y + 100, "Controls fit viewport")
    if failures == 0:
        print("Godot skin and transport checks passed. Independent variants, queues, phase, reverse, events and legacy playback.")
    quit(0 if failures == 0 else 1)
