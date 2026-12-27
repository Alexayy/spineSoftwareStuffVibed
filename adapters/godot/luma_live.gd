extends Node2D
## Live evaluator for unpacked Luma bundles. All points are actor-local Godot
## coordinates. All clip times, delays and fades are integer Luma ticks.

signal playback_notice(track: int, clip_id: String, tick: int, kind: String, payload: Dictionary)
signal failed(message: String)

const Renderer = preload("luma_player.gd")
const TICKS := 120000
var bundle: Dictionary = {}
var tracks: Array = []
var last_error := ""
var playing := false
var renderer := Renderer.new()
var _actor := 0
var _frame: Dictionary = {}
var _carry := 0.0

func _init() -> void:
    add_child(renderer)
    renderer.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
    renderer._materials = renderer._make_materials()

func _request(data: Dictionary) -> Dictionary:
    var result: Variant = ClassDB.class_call_static(&"LumaRuntime", &"request", JSON.stringify(data, "", false, true))
    if result is String:
        var decoded = JSON.parse_string(result)
        if decoded is Dictionary:
            return decoded
    return {"error": "Invalid Luma runtime response"}

func _failure(reason: String) -> Error:
    last_error = reason
    failed.emit.call_deferred(reason)
    return FAILED

func load_bundle(directory: String, rig: String = "") -> Error:
    if not ClassDB.class_exists(&"LumaRuntime"):
        var descriptor: String = get_script().resource_path.get_base_dir().path_join("luma.gdextension")
        if GDExtensionManager.load_extension(descriptor) != GDExtensionManager.LOAD_STATUS_OK:
            return _failure("Install luma.gdextension and the native Luma library beside luma_live.gd")
    var path := ProjectSettings.globalize_path(directory)
    var frame := _request({"op":"open","path":path,"rig":rig})
    if frame.has("error"):
        return _failure(frame.error)
    if frame.bundle.get("protocol", 0) != 1 or frame.bundle.ticks_per_second != TICKS:
        _request({"op":"close","id":int(frame.id)})
        return _failure("Incompatible Luma runtime protocol")
    var atlas := renderer._read_json(path.path_join("textures.rigatlas.json"), 32 << 20)
    var textures := renderer._unpack(path, atlas)
    var bones := PackedStringArray(frame.bundle.bones)
    if textures.size() != frame.bundle.assets.size() or renderer._decode_sample(frame, textures, bones) != OK:
        _request({"op":"close","id":int(frame.id)})
        return _failure("Failed to decode textures or geometry")
    close()
    _actor = int(frame.id)
    bundle = frame.bundle
    renderer._textures = textures
    renderer.bone_names = bones
    _publish(frame)
    return OK

func close() -> void:
    if _actor != 0:
        _request({"op":"close","id":_actor})
        _actor = 0
    playing = false
    _carry = 0.0
    _frame = {}
    bundle = {}
    tracks = []
    renderer._submit([])
    renderer._textures = {}
    renderer.bone_names = PackedStringArray()

func _notification(what: int) -> void:
    if what == NOTIFICATION_PREDELETE and _actor != 0 and ClassDB.class_exists(&"LumaRuntime"):
        _request({"op":"close","id":_actor})
        _actor = 0

func _publish(frame: Dictionary) -> void:
    last_error = ""
    _frame = frame
    tracks = frame.tracks
    renderer._submit(frame.draws)
    for n in frame.notifications:
        playback_notice.emit.call_deferred(int(n.track), n.clip, int(n.tick), n.kind.type, n.kind.get("payload", {}))

## The native bridge commits a change only after evaluation succeeds.
func command(data: Dictionary) -> Error:
    if _actor == 0:
        return _failure("Load a bundle first")
    if data.get("op", "") in ["open", "close"]:
        return _failure("Use load_bundle or close for lifecycle changes")
    var input := data.duplicate()
    input.id = _actor
    var frame := _request(input)
    if frame.has("error"):
        return _failure(frame.error)
    if renderer._decode_sample(frame, renderer._textures, renderer.bone_names) != OK:
        return _failure("Malformed native pose")
    _publish(frame)
    return OK

func play(clip: String, track: int = 0, looping: bool = true, fade: int = 0, direction: String = "forward") -> Error:
    var result := command({"op":"play","track":track,"clip":clip,"looping":looping,"fade":fade,"direction":direction})
    if result == OK:
        playing = true
    return result

func enqueue(clip: String, track: int = 0, looping: bool = false, delay: int = 0, fade: int = 0, direction: String = "forward") -> Error:
    return command({"op":"play","track":track,"clip":clip,"looping":looping,"delay":delay,"fade":fade,"direction":direction})

func mix_track(track: int, alpha: float, additive: bool = false) -> Error:
    return command({"op":"mix","track":track,"alpha":alpha,"additive":additive})

func set_mask(track: int, bones: Variant = null, descendants: bool = true) -> Error:
    return command({"op":"mask","track":track,"bones":bones,"descendants":descendants})

func seek(track: int, tick: int) -> Error:
    return command({"op":"seek","track":track,"tick":tick})

func stop(track: int = 0, fade: int = 0) -> Error:
    return command({"op":"stop","track":track,"fade":fade})

func set_skins(names: Array) -> Error:
    return command({"op":"skins","skins":names})

func set_target(bone: String, point: Vector2) -> Error:
    return command({"op":"target","bone":bone,"point":[point.x,-point.y]})

func set_control(bone: String, local: Transform2D) -> Error:
    var size := local.get_scale()
    return command({"op":"control","bone":bone,"transform":{
        "x":local.origin.x,"y":-local.origin.y,"rotation":-rad_to_deg(local.get_rotation()),
        "scale_x":size.x,"scale_y":size.y,"shear_y":-rad_to_deg(local.get_skew())}})

func clear_control(bone: String) -> Error:
    return command({"op":"control","bone":bone})

func bone_active(bone: String) -> bool:
    var index := renderer.bone_names.find(bone)
    return index >= 0 and not _frame.inactive.has(index)

func bone_transform(bone: String) -> Transform2D:
    var index := renderer.bone_names.find(bone)
    return _frame.transforms[index] if index >= 0 else Transform2D.IDENTITY

func hit_test(point: Vector2) -> PackedStringArray:
    var result := PackedStringArray()
    for id in _frame.get("hits", {}):
        if Geometry2D.is_point_in_polygon(point, _frame.hits[id]):
            result.append(id)
    return result

func advance(seconds: float) -> Error:
    if not is_finite(seconds) or seconds < 0.0 or seconds * TICKS > 9007199254740991.0:
        return _failure("Invalid time delta")
    var total := seconds * TICKS + _carry
    var ticks := floori(total)
    var result := command({"op":"advance","ticks":ticks})
    if result == OK:
        _carry = total - ticks
    return result

func _process(delta: float) -> void:
    if playing and advance(delta) != OK:
        playing = false
        push_warning(last_error)
