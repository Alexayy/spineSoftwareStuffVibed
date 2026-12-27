extends SceneTree
## Acceptance for the generated Beacon variant from check.py. This is separate
## from smoke.gd so the ordinary smoke test still accepts an unmodified demo.

const Player = preload("res://luma_player.gd")
var failures := 0
var timeline: Array[String] = []

func check(condition: bool, description: String) -> void:
    if not condition:
        failures += 1
        push_error(description)

func _initialize() -> void:
    run.call_deferred()

func run() -> void:
    var a := Player.new()
    var b := Player.new()
    root.add_child(a)
    root.add_child(b)
    a.set_process(false)
    b.set_process(false)
    var path := OS.get_cmdline_user_args()[0]
    if a.load_bundle(path) != OK or b.share_from(a) != OK:
        quit(2)
        return
    a.started.connect(func(clip): timeline.append("start " + clip))
    a.finished.connect(func(clip): timeline.append("end " + clip))
    a.authored_event.connect(func(clip, payload):
        timeline.append(clip + " " + payload.name)
        check(payload.id.length() == 36, "Authored event UUID")
        payload.name = "consumer edit"
    )
    check(a.play("Walk") == OK and b.play("Walk") == OK, "Start two actors")
    check(a.play("Missing") == ERR_DOES_NOT_EXIST and a.current_clip() == "Walk", "Failed play is atomic")
    check(a.bone_names.size() >= 4 and a.bone_transform("Root") == Transform2D.IDENTITY, "Root basis")
    check(a.bone_transform("head").origin.distance_to(Vector2(-3.97753, -75.89584)) < 0.001, "Y reflection on bone socket")
    check(a.hit_test(Vector2.ZERO).size() == 1 and a.hit_test(Vector2(50.0, 0.0)).is_empty(), "Hit polygons")
    await process_frame
    await process_frame
    check(a.submitted_triangles > 0, "Mask produced triangles")
    var modes := {}
    var tinted := 0
    for batch in a._batches:
        var packet: Dictionary = batch.packet
        modes[packet.blend] = true
        check(batch.draws > 0, "A real canvas draw must occur")
        check(batch.copy.visible == (packet.blend != "normal"), "Copy only for destination-aware blends")
        check((batch.material != null) == (packet.blend != "normal" or packet.dark.w > 0.0), "Correct packet material")
        if packet.dark.w > 0.0:
            tinted += 1
            check(batch.material.get_shader_parameter("dark_tint") == Vector4(0.25, 0.5, 0.75, 1.0), "Dark tint sent to material")
        check(packet.clips.is_empty(), "Masks were baked")
        for pt in packet.vertices:
            check(absf(pt.x) < 75.001 and pt.y >= -100.001 and pt.y <= 80.001, "Clipped outer extent")
            check(pt.x <= 55.001 or pt.y >= -0.001, "Concave notch remains empty")
    check(tinted > 0, "Dark-tinted geometry")
    check(modes.size() == 4, "All four blend modes used")
    var updates := a.frame_updates
    var draws := a._batches[0].draws
    check(a.advance(0.0001) == OK and a.frame_updates == updates, "Reuse packed geometry for the same sample")
    await process_frame
    check(a._batches[0].draws == draws, "No redundant redraw")
    check(a._batches[0].texture == b._batches[0].texture, "One decoded atlas across instances")
    a.seek(0.0)
    check(a.enqueue("Idle", false, 0.25) == OK, "Queue a one-shot")
    a.speed = 2.0
    a.advance(0.55)
    check(a.current_tick == 120000 and a.current_clip() == "Walk", "Hold final walk pose during queue delay")
    a.advance(0.1)
    check(a.current_clip() == "Idle" and a.current_tick == 6000, "Consume remaining time after transition")
    check(b.current_tick == 0.0 and b.current_clip() == "Walk", "No cross-actor state leakage")
    a.advance(2.0)
    check(not a.playing and a.current_tick == 240000, "Hold nonlooping terminal pose")
    await process_frame
    check(timeline == ["start Walk", "Walk step_left", "Walk step_right", "end Walk", "start Idle", "end Idle"], "Deferred marker and lifecycle order")
    timeline.clear()
    a.speed = 1.0
    a.play("Walk")
    a.advance(1.0)
    a.seek(0.75)
    check(a.advance(2000.0) != OK and a.current_tick == 90000, "Reject huge update atomically")
    await process_frame
    check(timeline == ["start Walk", "Walk step_left", "Walk step_right", "end Walk", "Walk step_left"], "Loop, silent seek and independent payload copy")
    a.stop()
    check(a.current_clip().is_empty() and a.submitted_triangles == 0, "Stop clears geometry")
    if failures == 0:
        print("Luma Godot acceptance passed. Shared geometry, four blends, clipped meshes, sockets, hits, queue and events.")
    quit(0 if failures == 0 else 1)
