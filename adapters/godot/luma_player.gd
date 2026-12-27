extends Node2D
## Godot 4 player for trusted Luma build outputs. Each instance owns its playhead.
## All time-dependent geometry comes from the independent Rust evaluator.

signal skin_changed(label: String)
signal marker(label: String, tick: int)
signal finished(clip: String)
signal started(clip: String)
signal authored_event(clip: String, payload: Dictionary)

const MAX_NOTICES := 65536
const MAX_TRANSITIONS := 1024

# Each command has its own CanvasItem to preserve the interleaved blend order.
# Its sibling BackBufferCopy is enabled only for a destination-aware blend.
class Batch extends Node2D:
    var packet := {}
    var texture: ImageTexture
    var copy: BackBufferCopy
    var draws := 0
    var tinted: ShaderMaterial

    func _draw() -> void:
        if packet.is_empty():
            return
        RenderingServer.canvas_item_add_triangle_array(
            get_canvas_item(), packet.indices, packet.vertices, packet.color, packet.uvs,
            PackedInt32Array(), PackedFloat32Array(), texture.get_rid())
        draws += 1

var bone_names := PackedStringArray()
var speed := 1.0
var frame_updates := 0
var _batches: Array[Batch] = []
var _materials := {}
var _queue: Array[Dictionary] = []
var _fraction := 0.0
var _ended := false
var _last_clip := ""
var _variants := {}
var _default_skin := ""
var _skin := ""
var _backwards := false
var reverse_events := false
var skin_names := PackedStringArray()

var playing := false
var looping := true
var clip_names := PackedStringArray()
var current_tick := 0.0
var sample_index := 0
var submitted_triangles := 0
var _animations := {}
var _textures := {}
var _clip := {}
var _rate := 120000.0

func _read_json(path: String, limit: int) -> Dictionary:
    var file := FileAccess.open(path, FileAccess.READ)
    if not file or file.get_length() > limit:
        return {}
    var parsed = JSON.parse_string(file.get_as_text())
    return parsed if parsed is Dictionary else {}

func _unpack(directory: String, atlas: Dictionary) -> Dictionary:
    var pages: Array[Image] = []
    for page in atlas.pages:
        if page.file != "page-%04d.png" % pages.size():
            return {}
        var path := directory.path_join(page.file)
        if FileAccess.get_sha256(path) != page.sha256:
            return {}
        var image := Image.new()
        if image.load_png_from_buffer(FileAccess.get_file_as_bytes(path)) != OK:
            return {}
        if image.get_size() != Vector2i(int(page.width), int(page.height)):
            return {}
        image.convert(Image.FORMAT_RGBA8)
        pages.append(image)
    var textures := {}
    for region in atlas.regions:
        var index := int(region.page)
        if index < 0 or index >= pages.size():
            return {}
        var r: Array = region.rect
        var part := pages[index].get_region(Rect2i(int(r[0]), int(r[1]), int(r[2]), int(r[3])))
        if region.clockwise:
            part.rotate_90(COUNTERCLOCKWISE)
        var w := int(region.original[0])
        var h := int(region.original[1])
        if w < 1 or h < 1 or w > 4096 or h > 4096:
            return {}
        var original := Image.create(w, h, false, Image.FORMAT_RGBA8)
        original.fill(Color.TRANSPARENT)
        var shift := Vector2i(int(region.trim[0]), int(region.trim[1]))
        original.blit_rect(part, Rect2i(Vector2i.ZERO, part.get_size()), shift)
        textures[region.asset] = ImageTexture.create_from_image(original)
    return textures

func load_bundle(directory: String) -> Error:
    var stream := _read_json(directory.path_join("playback.rigpose.json"), 64 << 20)
    var manifest_path := directory.path_join("manifest.json")
    var manifest := _read_json(manifest_path, 4096)
    var atlas_path := directory.path_join("textures.rigatlas.json")
    if stream.get("version") != 1 or manifest.get("format") != "luma.bundle" or manifest.get("version") != 1:
        return ERR_FILE_UNRECOGNIZED
    if FileAccess.get_sha256(manifest_path) != stream.manifest_sha256 or FileAccess.get_sha256(atlas_path) != manifest.atlas_sha256:
        return ERR_FILE_CORRUPT
    var atlas := _read_json(atlas_path, 32 << 20)
    if atlas.get("version") != 1 or stream.get("clips", []).is_empty() or stream.get("ticks_per_second") != 120000:
        return ERR_INVALID_DATA
    var textures := _unpack(directory, atlas)
    if textures.size() != atlas.regions.size():
        return ERR_FILE_CORRUPT
    var bones := PackedStringArray(stream.get("bones", []))
    var quota := {"samples": 16384}
    var variants := {}
    var primary: String = stream.get("skin") if stream.get("skin") != null else ""
    var primary_name: String = stream.get("skin_name", primary)
    var clips := {}
    var result := _decode_clips(stream.clips, clips, textures, bones, quota, {})
    if result != OK:
        return result
    variants[primary] = {"name": primary_name, "clips": clips}
    var names := {primary_name: true}
    var skins = stream.get("skins", [])
    if not skins is Array:
        return ERR_INVALID_DATA
    for skin in skins:
        if not skin is Dictionary or not skin.get("name") is String or not skin.get("id") is String or not skin.get("clips") is Array:
            return ERR_INVALID_DATA
        if skin.id.is_empty() or skin.name.is_empty() or variants.has(skin.id) or names.has(skin.name):
            return ERR_INVALID_DATA
        var alternate := {}
        result = _decode_clips(skin.clips, alternate, textures, bones, quota, clips)
        if result != OK:
            return result
        names[skin.name] = true
        variants[skin.id] = {"name": skin.name, "clips": alternate}
    _install(variants, primary, primary, textures, bones, _make_materials())
    return OK

func _decode_clips(source: Array, clips: Dictionary, textures: Dictionary, bones: PackedStringArray, quota: Dictionary, reference: Dictionary) -> Error:
    if source.is_empty() or (not reference.is_empty() and source.size() != reference.size()):
        return ERR_INVALID_DATA
    for clip in source:
        if not clip is Dictionary or not clip.get("name") is String or not clip.get("samples") is Array or not clip.get("events") is Array:
            return ERR_INVALID_DATA
        if clip.name.is_empty() or clip.samples.is_empty() or clip.duration < 0 or clips.has(clip.name):
            return ERR_INVALID_DATA
        var base: Dictionary = reference.get(clip.name, {})
        if not reference.is_empty():
            if base.is_empty() or base.duration != clip.duration or base.get("id") != clip.get("id"):
                return ERR_INVALID_DATA
            if base.samples.size() != clip.samples.size() or base.events != clip.events:
                return ERR_INVALID_DATA
            # Timeline events are shared. Only the solved pose changes.
            clip.events = base.events
        var last := -1
        for event in clip.events:
            if event.tick < last or event.tick < 0 or event.tick > clip.duration:
                return ERR_INVALID_DATA
            last = int(event.tick)
        if clip.events.size() > MAX_NOTICES - 2 or clip.samples[0].tick != 0:
            return ERR_INVALID_DATA
        last = -1
        for frame in clip.samples.size():
            var sample: Dictionary = clip.samples[frame]
            quota.samples -= 1
            if not base.is_empty() and sample.tick != base.samples[frame].tick:
                return ERR_INVALID_DATA
            if quota.samples < 0 or sample.tick <= last or sample.tick > clip.duration:
                return ERR_INVALID_DATA
            last = int(sample.tick)
            var decoded := _decode_sample(sample, textures, bones)
            if decoded != OK:
                return decoded
        if last != clip.duration:
            return ERR_INVALID_DATA
        clips[clip.name] = clip
    return OK

# Shared by the fixed-rate player and the native live adapter.
func _decode_sample(sample: Dictionary, textures: Dictionary, bones: PackedStringArray) -> Error:
    var transforms: Array = sample.get("transforms", [])
    if transforms.size() != bones.size():
        return ERR_INVALID_DATA
    for i in transforms.size():
        var m: Array = transforms[i]
        if m.size() != 6:
            return ERR_INVALID_DATA
        # Convert both the input and output bases to Godot Y-down.
        transforms[i] = Transform2D(Vector2(m[0], -m[1]), Vector2(-m[2], m[3]), Vector2(m[4], -m[5]))
    sample.transforms = transforms
    var inactive: Array = sample.get("inactive", [])
    for index in inactive:
        if index < 0 or index >= bones.size() or int(index) != index:
            return ERR_INVALID_DATA
    sample.inactive = PackedInt32Array(inactive)
    var hits: Dictionary = sample.get("hits", {})
    for id in hits:
        hits[id] = _points(hits[id], true)
    sample.hits = hits
    for packet in sample.draws:
        if not textures.has(packet.asset) or packet.vertices.size() != packet.uvs.size():
            return ERR_INVALID_DATA
        if packet.blend not in ["normal", "add", "multiply", "screen"] or not packet.clips.is_empty():
            return ERR_UNAVAILABLE
        if packet.indices.size() % 3 != 0 or packet.color.size() != 4:
            return ERR_INVALID_DATA
        for index in packet.indices:
            if index < 0 or index >= packet.vertices.size() or int(index) != index:
                return ERR_INVALID_DATA
        packet.vertices = _points(packet.vertices, true)
        packet.uvs = _points(packet.uvs, false)
        packet.indices = PackedInt32Array(packet.indices)
        var dark: Array = packet.get("dark", [0, 0, 0, 0])
        if dark.size() != 4:
            return ERR_INVALID_DATA
        packet.dark = Vector4(dark[0], dark[1], dark[2], dark[3])
        var c: Array = packet.color
        packet.color = PackedColorArray([Color(c[0], c[1], c[2], c[3])])
    return OK

func _points(points: Array, flip: bool) -> PackedVector2Array:
    var packed := PackedVector2Array()
    packed.resize(points.size())
    for i in points.size():
        var p: Array = points[i]
        packed[i] = Vector2(p[0], -p[1] if flip else p[1])
    return packed

# Straight-alpha source over the already composited destination. The screen
# copy is refreshed immediately before each destination-aware packet.
func _make_materials() -> Dictionary:
    var shader := Shader.new()
    shader.code = """
shader_type canvas_item;
render_mode unshaded, blend_mix;
uniform sampler2D destination : hint_screen_texture, repeat_disable, filter_nearest;
uniform int mode;
uniform vec4 dark_tint = vec4(0.0);
void fragment() {
    vec4 dst = textureLod(destination, SCREEN_UV, 0.0);
    vec3 src = COLOR.rgb + (vec3(1.0) - texture(TEXTURE, UV).rgb) * dark_tint.rgb * dark_tint.a;
    vec3 background = dst.rgb / max(dst.a, 0.000001);
    vec3 result = mode == 1 ? min(src + background, vec3(1.0)) :
                 (mode == 2 ? src * background : src + background - src * background);
    COLOR.rgb = mode == 0 ? src : mix(src, result, dst.a);
}
"""
    var result := {}
    var modes := ["normal", "add", "multiply", "screen"]
    for i in modes.size():
        var mat := ShaderMaterial.new()
        mat.shader = shader
        mat.set_shader_parameter("mode", i)
        result[modes[i]] = mat
    return result

func _install(variants: Dictionary, primary: String, selected: String, textures: Dictionary, bones: PackedStringArray, materials: Dictionary) -> void:
    stop()
    _textures = textures
    _variants = variants
    _default_skin = primary
    _skin = selected
    _animations = variants[selected].clips
    _materials = materials
    bone_names = bones.duplicate()
    clip_names = PackedStringArray(_animations.keys())
    skin_names = PackedStringArray()
    for id in variants:
        if not id.is_empty():
            skin_names.append(variants[id].name)
    texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST

## Share decoded textures, materials and pose arrays. Each actor retains its
## own clock, selected skin, clip, playback direction and queue.
func share_from(actor: Node) -> Error:
    if not is_instance_valid(actor) or actor.get_script() != get_script() or actor._animations.is_empty() or actor == self:
        return ERR_INVALID_PARAMETER
    _install(actor._variants, actor._default_skin, actor._skin, actor._textures, actor.bone_names, actor._materials)
    return OK

func current_skin() -> String:
    return _variants[_skin].name if _variants.has(_skin) else ""

func current_skin_id() -> String:
    return _skin

## Select an authored skin by exact name or UUID. Empty selects the compiled
## default. This is a pose change only, even in a queued terminal hold.
func set_skin(label: String = "") -> Error:
    if _variants.is_empty():
        return ERR_UNCONFIGURED
    var selected := _default_skin
    if not label.is_empty():
        selected = label
        if not _variants.has(selected):
            for id in _variants:
                if _variants[id].name == label:
                    selected = id
                    break
            if not _variants.has(selected):
                return ERR_DOES_NOT_EXIST
    if selected == _skin:
        return OK
    _skin = selected
    _animations = _variants[_skin].clips
    if not _clip.is_empty():
        _clip = _animations[_clip.name]
        _last_clip = ""
        _refresh()
    skin_changed.emit.call_deferred(current_skin())
    return OK

func bone_active(bone_name: String) -> bool:
    var index := bone_names.find(bone_name)
    return index >= 0 and not _clip.is_empty() and not _clip.samples[sample_index].inactive.has(index)

func current_clip_id() -> String:
    return _clip.get("id", "")

func _clip_name(label: String) -> String:
    if _animations.has(label):
        return label
    if not label.is_empty():
        for item in _animations.values():
            if item.get("id") == label:
                return item.name
    return ""

func current_clip() -> String:
    return _clip.get("name", "")

func duration_seconds() -> float:
    return float(_clip.get("duration", 0)) / _rate

## A socket transform relative to this Node2D. Multiply by global_transform
## before assigning to a node outside the actor's local coordinate system.
func bone_transform(bone_name: String) -> Transform2D:
    var index := bone_names.find(bone_name)
    if index < 0 or _clip.is_empty():
        return Transform2D.IDENTITY
    return _clip.samples[sample_index].transforms[index]

func hit_test(local_point: Vector2) -> PackedStringArray:
    var result := PackedStringArray()
    if not _clip.is_empty():
        var hits: Dictionary = _clip.samples[sample_index].hits
        for id in hits:
            if Geometry2D.is_point_in_polygon(local_point, hits[id]):
                result.append(id)
    return result

func stop() -> void:
    _queue.clear()
    _clip = {}
    _backwards = false
    _ended = false
    _fraction = 0.0
    _last_clip = ""
    current_tick = 0.0
    sample_index = 0
    playing = false
    submitted_triangles = 0
    for batch in _batches:
        batch.hide()
        batch.copy.hide()
        batch.packet = {}
        batch.texture = null
        batch.material = null
        batch.queue_redraw()

func play(clip_name: String, repeat := true, backwards := false) -> Error:
    var label := _clip_name(clip_name)
    if label.is_empty():
        return ERR_DOES_NOT_EXIST
    _queue.clear()
    _clip = _animations[label]
    _backwards = backwards
    looping = repeat
    playing = _clip.duration > 0
    seek(duration_seconds() if backwards else 0.0)
    started.emit.call_deferred(_clip.name)
    var notices: Array = []
    _activation(notices, _clip, backwards)
    _dispatch(notices)
    if not playing:
        finished.emit.call_deferred(label)
    return OK

## Change clips without replaying past markers. Preserve normalized phase,
## direction, loop and pause state. An explicit clip switch clears the queue.
func switch_clip(clip_name: String) -> Error:
    var label := _clip_name(clip_name)
    if label.is_empty():
        return ERR_DOES_NOT_EXIST
    if _clip.is_empty():
        return play(label)
    if label == _clip.name:
        return OK
    var phase := current_tick / maxf(_clip.duration, 1.0)
    _queue.clear()
    _clip = _animations[label]
    seek(phase * duration_seconds())
    if _clip.duration == 0:
        playing = false
    started.emit.call_deferred(label)
    return OK

## A queued entry supersedes looping at the outgoing clip's next end.
func enqueue(clip_name: String, repeat := false, delay_seconds := 0.0, backwards := false) -> Error:
    var label := _clip_name(clip_name)
    if _clip.is_empty() or label.is_empty():
        return ERR_DOES_NOT_EXIST
    if not is_finite(delay_seconds) or delay_seconds < 0 or delay_seconds > 86400 or _queue.size() >= 256:
        return ERR_INVALID_PARAMETER
    _queue.append({"name": label, "repeat": repeat, "delay": roundi(delay_seconds * _rate), "backwards": backwards})
    if _ended:
        playing = true
    return OK

func clear_queue() -> void:
    _queue.clear()
    if _ended and not looping:
        playing = false

func queue_count() -> int:
    return _queue.size()

func is_reversed() -> bool:
    return _backwards

func set_reverse(enabled: bool) -> void:
    if _backwards == enabled:
        return
    _backwards = enabled
    _fraction = 0.0
    if not _clip.is_empty():
        _ended = current_tick <= 0 if enabled else current_tick >= _clip.duration

func seek(seconds: float) -> void:
    if _clip.is_empty() or not is_finite(seconds):
        return
    current_tick = round(clampf(seconds * _rate, 0.0, _clip.duration))
    _fraction = 0.0
    _ended = current_tick <= 0 if _backwards else current_tick >= _clip.duration
    _refresh()

## Pause and step through the actual baked timestamps, including the final
## sample even when the last frame interval is shorter than the others.
func step_samples(delta: int) -> Error:
    if _clip.is_empty():
        return ERR_UNCONFIGURED
    var count: int = _clip.samples.size()
    var next := clampi(sample_index + clampi(delta, -count, count), 0, count - 1)
    playing = false
    seek(float(_clip.samples[next].tick) / _rate)
    return OK

func _refresh() -> void:
    var samples: Array = _clip.samples
    var low := 0
    var high := samples.size()
    while high - low > 1:
        var mid := (high + low) >> 1
        if samples[mid].tick <= current_tick:
            low = mid
        else:
            high = mid
    if sample_index == low and _clip.name == _last_clip:
        return
    sample_index = low
    _last_clip = _clip.name
    _submit(samples[low].draws)

func _submit(packets: Array) -> void:
    frame_updates += 1
    submitted_triangles = 0
    while _batches.size() < packets.size():
        var item := Batch.new()
        item.copy = BackBufferCopy.new()
        item.copy.copy_mode = BackBufferCopy.COPY_MODE_VIEWPORT
        item.copy.hide()
        add_child(item.copy)
        add_child(item)
        _batches.append(item)
    for i in _batches.size():
        var batch := _batches[i]
        batch.visible = i < packets.size()
        if not batch.visible:
            batch.copy.hide()
            continue
        var packet: Dictionary = packets[i]
        batch.copy.visible = packet.blend != "normal"
        if packet.dark.w > 0.0:
            # A per-batch uniform keeps actors with different timing independent.
            var base: ShaderMaterial = _materials[packet.blend]
            if batch.tinted == null:
                batch.tinted = ShaderMaterial.new()
                batch.tinted.shader = base.shader
            batch.tinted.set_shader_parameter("mode", base.get_shader_parameter("mode"))
            batch.tinted.set_shader_parameter("dark_tint", packet.dark)
            batch.material = batch.tinted
        else:
            batch.material = null if packet.blend == "normal" else _materials[packet.blend]
        batch.packet = packet
        batch.texture = _textures[packet.asset]
        batch.queue_redraw()
        submitted_triangles += int(packet.indices.size() / 3.0)

func _collect(notices: Array, clip: Dictionary, start: int, end: int) -> bool:
    var events: Array = clip.events
    var low := 0
    var high := events.size()
    while low < high:
        var mid := (high + low) >> 1
        if events[mid].tick <= start:
            low = mid + 1
        else:
            high = mid
    while low < events.size() and events[low].tick <= end:
        if notices.size() >= MAX_NOTICES:
            return false
        notices.append(["event", clip.name, events[low]])
        low += 1
    return true

func _activation(notices: Array, clip: Dictionary, backwards: bool) -> bool:
    if backwards:
        var end := int(clip.duration)
        return _collect_reverse(notices, clip, end + 1, end)
    return _collect(notices, clip, -1, 0)

## Reverse crossings include the destination and exclude the previous tick.
## At a shared timestamp, preserve authored order in both directions.
func _collect_reverse(notices: Array, clip: Dictionary, start: int, end: int) -> bool:
    if not reverse_events:
        return true
    var events: Array = clip.events
    var low := 0
    var high := events.size()
    while low < high:
        var mid := (high + low) >> 1
        if events[mid].tick < start:
            low = mid + 1
        else:
            high = mid
    while high > 0 and events[high - 1].tick >= end:
        low = high - 1
        while low > 0 and events[low - 1].tick == events[high - 1].tick:
            low -= 1
        if notices.size() + high - low > MAX_NOTICES:
            return false
        for index in range(low, high):
            notices.append(["event", clip.name, events[index]])
        high = low
    return true

func _dispatch(notices: Array) -> void:
    for n in notices:
        match n[0]:
            "event":
                marker.emit.call_deferred(n[2].name, int(n[2].tick))
                authored_event.emit.call_deferred(n[1], n[2].duplicate(true))
            "start": started.emit.call_deferred(n[1])
            "end": finished.emit.call_deferred(n[1])

## Compute the update and notices in locals so an over-budget advance is
## rejected without moving the clock, consuming a queue or publishing events.
func advance(seconds: float) -> Error:
    if not is_finite(seconds) or seconds < 0.0 or not is_finite(speed) or speed < 0.0 or speed > 16.0:
        return ERR_INVALID_PARAMETER
    if not playing or _clip.is_empty() or seconds == 0.0 or speed == 0.0:
        return OK
    var scaled := seconds * _rate * speed + _fraction
    if scaled > 9007199254740991.0:
        return ERR_INVALID_PARAMETER
    var remaining := floori(scaled)
    var carry := scaled - remaining
    var notices: Array = []
    var clip := _clip
    var at := int(current_tick)
    var repeat := looping
    var backwards := _backwards
    var ended := _ended
    var active := true
    var queued := 0
    var transitions := 0
    var wait := 0
    while true:
        if transitions > MAX_TRANSITIONS or notices.size() > MAX_NOTICES:
            return ERR_OUT_OF_MEMORY
        var to_end := at if backwards else int(clip.duration) - at
        var step := mini(remaining, to_end)
        var target := at - step if backwards else at + step
        if backwards:
            if not _collect_reverse(notices, clip, at, target):
                return ERR_OUT_OF_MEMORY
        elif not _collect(notices, clip, at, target):
            return ERR_OUT_OF_MEMORY
        at = target
        remaining -= step
        if step < to_end:
            break
        if not ended:
            notices.append(["end", clip.name])
            ended = true
        if queued < _queue.size():
            var entry := _queue[queued]
            wait = mini(remaining, entry.delay)
            if wait < entry.delay:
                break
            remaining -= wait
            wait = 0
            queued += 1
            clip = _animations[entry.name]
            repeat = entry.repeat
            backwards = entry.backwards
            notices.append(["start", clip.name])
        elif not repeat or clip.duration == 0:
            active = false
            break
        transitions += 1
        at = int(clip.duration) if backwards else 0
        ended = false
        if not _activation(notices, clip, backwards):
            return ERR_OUT_OF_MEMORY
        if remaining == 0 and clip.duration > 0:
            break
    if notices.size() > MAX_NOTICES or transitions > MAX_TRANSITIONS:
        return ERR_OUT_OF_MEMORY
    for i in queued:
        _queue.pop_front()
    if wait > 0:
        _queue[0].delay -= wait
    _ended = ended
    _backwards = backwards
    _fraction = carry
    playing = active
    current_tick = at
    _clip = clip
    looping = repeat
    _refresh()
    _dispatch(notices)
    return OK

func _process(delta: float) -> void:
    if advance(delta) != OK:
        playing = false
        push_warning("Invalid Luma playback update. Check speed, delta and event counts.")
