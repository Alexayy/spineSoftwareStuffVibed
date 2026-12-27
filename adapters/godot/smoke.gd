extends SceneTree

const Player = preload("res://luma_player.gd")

func _initialize() -> void:
    run.call_deferred()

func run() -> void:
    var args := OS.get_cmdline_user_args()
    if args.size() != 1:
        quit(2)
        return
    var a := Player.new()
    var b := Player.new()
    root.add_child(a)
    root.add_child(b)
    a.set_process(false)
    b.set_process(false)
    if a.load_bundle(args[0]) != OK or b.share_from(a) != OK:
        quit(3)
        return
    var name := a.clip_names[0]
    if a.play(name) != OK or b.play(name, false) != OK:
        quit(4)
        return
    a.advance(0.1)
    if a.sample_index <= 0 or b.sample_index != 0:
        quit(5)
        return
    b.advance(8.0)
    if b.playing:
        quit(6)
        return
    await process_frame
    await process_frame
    if a.submitted_triangles <= 0 or b.submitted_triangles <= 0 or a._batches[0].draws == 0 or b._batches[0].draws == 0:
        quit(7)
        return
    print("Luma playback OK, clips=", a.clip_names.size(), " sample=", a.sample_index,
        " submitted triangles=", a.submitted_triangles)
    quit(0)
