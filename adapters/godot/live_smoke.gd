extends SceneTree
## Verify a staged GDExtension and a normal Beacon export together.
func _initialize() -> void:
    var args := OS.get_cmdline_user_args()
    if args.size() < 1:
        quit(2)
        return
    var actor := preload("luma_live.gd").new()
    root.add_child(actor)
    if actor.load_bundle(args[0]) != OK:
        push_error(actor.last_error)
        quit(1)
        return
    var version: String = actor.bundle.runtime_version
    var valid := args.size() < 2 or version == args[1]
    valid = valid and actor.play("Walk") == OK and actor.advance(0.25) == OK
    valid = valid and actor.renderer.submitted_triangles > 0 and actor.tracks[0].tick == 30000
    if valid:
        print("Luma native Godot playback passed, bridge version ", version)
    else:
        push_error("Native playback or version check failed " + actor.last_error)
    actor.free()
    quit(0 if valid else 1)
