extends SceneTree
## Run through check.py to build the IK fixture, native library and atlas.
const Live = preload("luma_live.gd")
var failures := 0
var timeline: Array[String] = []

func check(condition: bool, message: String) -> void:
    if not condition:
        failures += 1
        push_error(message)

func _initialize() -> void:
    run.call_deferred()

func run() -> void:
    var a := Live.new()
    var b := Live.new()
    root.add_child(a)
    root.add_child(b)
    a.set_process(false)
    b.set_process(false)
    var directory := OS.get_cmdline_user_args()[0]
    if a.load_bundle(directory) != OK or b.load_bundle(directory) != OK:
        push_error(a.last_error + b.last_error)
        quit(2)
        return
    check(not FileAccess.file_exists(directory.path_join("playback.rigpose.json")), "Live should use only the runtime bundle")
    a.playback_notice.connect(func(_track, _clip, _tick, kind, payload):
        timeline.append(payload.name if kind == "authored" else kind))
    check(a.play("Walk") == OK and b.play("Walk") == OK, "Two independent playheads")
    check(a.advance(1.0 / 120000) == OK and a.tracks[0].tick == 1, "One tick advance")
    check(a.advance(0.55) == OK and a.tracks[0].tick == 66001, "Continuous time")
    check(a.hit_test(Vector2.ZERO).size() == 1, "Live hit polygons")
    check(a.set_skins(["Lagoon","Echo"]) == OK and a.bone_active("Optional"), "Live skin stack")
    check(a.hit_test(Vector2(60,0)).size() == 1 and a.hit_test(Vector2.ZERO).is_empty(), "Skin swaps hit polygon")
    check(a.set_skins([]) == OK and not a.bone_active("Optional"), "Base appearance")
    var shoulder := a.bone_transform("arm left").origin
    var goal := shoulder + Vector2(35,30)
    check(a.set_target("Hand goal",goal) == OK, "Assign IK goal")
    var hand := a.bone_transform("forearm left") * Vector2(43,0)
    check(hand.distance_to(goal) < 0.005, "Two-bone IK reaches goal")
    check(a.set_control("Root",Transform2D(0.1, Vector2(5,-7))) == OK, "Local procedural FK")
    check(a.bone_transform("Hand goal").origin.distance_to(goal) < 0.005, "Rig-space target follows parent changes")
    check(a.clear_control("Root") == OK and a.clear_control("Hand goal") == OK, "Restore authored pose")
    var base := a.bone_transform("forearm right")
    check(a.play("Wave", 1) == OK and a.seek(1, 60000) == OK, "Upper track")
    check(a.set_mask(1, ["arm right"]) == OK, "Descendant mask")
    var waved := a.bone_transform("forearm right")
    check(not waved.is_equal_approx(base), "Second track influences socket")
    check(a.mix_track(1,0.0) == OK and a.bone_transform("forearm right").is_equal_approx(base), "Zero alpha")
    check(a.mix_track(1,0.5,true) == OK and not a.bone_transform("forearm right").is_equal_approx(base), "Additive mixing")
    check(a.play("Missing") != OK and a.tracks[0].tick == 66001, "Failed play retains state")
    check(a.play("Idle",0,true,24000) == OK and a.advance(0.1) == OK, "Transition")
    check(a.enqueue("Walk",0,false,0,0,"reverse_with_events") == OK and a.tracks[0].queued == 1, "Queue")
    check(a.advance(2.0) == OK and a.tracks[0].tick == 108000, "Queued reverse continuation")
    check(b.tracks[0].tick == 0 and not b.bone_active("Optional"), "Independent actor")
    await process_frame
    await process_frame
    check(timeline.has("step_left"), "Deferred event")
    check(a.renderer.submitted_triangles > 0 and a.renderer._batches[0].draws > 0, "Live triangles reached canvas")
    a.close()
    check(a.advance(0.1) != OK and a.renderer.submitted_triangles == 0, "Closed actor")
    a.free()
    b.free()
    if failures == 0:
        print("Luma live passed. Two-bone IK, skins, queued transitions, layered tracks, controls, notifications and drawing.")
    quit(0 if failures == 0 else 1)
