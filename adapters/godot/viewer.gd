extends Node2D

var actor := preload("res://luma_player.gd").new()
var clips := OptionButton.new()
var skins := OptionButton.new()
var transport := Button.new()
var direction := Button.new()
var speed := Label.new()
var clock := Label.new()
var timeline := HSlider.new()
var scrubbing := false
var resume_on_release := false

func _ready() -> void:
    var args := OS.get_cmdline_user_args()
    if args.is_empty() or actor.load_bundle(args[0]) != OK:
        push_error("Pass an absolute path to a prepared Luma bundle after --")
        get_tree().quit(1)
        return
    add_child(actor)
    actor.scale = Vector2(1.65, 1.65)
    get_window().title = "Luma playback"
    get_window().min_size = Vector2i(700, 340)
    get_viewport().size_changed.connect(_center)
    _center()
    _controls()
    _clip(0)

func _center() -> void:
    actor.position = get_viewport_rect().size / 2.0

func _controls() -> void:
    var layer := CanvasLayer.new()
    add_child(layer)
    var top := HBoxContainer.new()
    layer.add_child(top)
    top.set_anchors_and_offsets_preset(Control.PRESET_TOP_WIDE, Control.PRESET_MODE_MINSIZE, 12)
    for label in actor.clip_names:
        clips.add_item(label)
    if actor.current_skin_id().is_empty():
        skins.add_item("Base skin")
    for label in actor.skin_names:
        skins.add_item(label)
    clips.tooltip_text = "Switch clip at the current phase (Left / Right)"
    skins.tooltip_text = "Change appearance without moving the playhead (S)"
    for picker in [clips, skins]:
        picker.fit_to_longest_item = false
        picker.size_flags_horizontal = Control.SIZE_EXPAND_FILL
        picker.focus_mode = Control.FOCUS_NONE
        top.add_child(picker)
    clips.item_selected.connect(_clip)
    skins.item_selected.connect(_skin)
    skins.disabled = skins.item_count == 1
    transport.tooltip_text = "Play or pause (Space)"
    transport.pressed.connect(_toggle)
    direction.tooltip_text = "Change playback direction (R)"
    direction.pressed.connect(_reverse)
    for button in [transport, direction]:
        button.custom_minimum_size.x = 90
        button.focus_mode = Control.FOCUS_NONE
        top.add_child(button)
    speed.custom_minimum_size.x = 64
    speed.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
    speed.tooltip_text = "Change speed (Up / Down)"
    top.add_child(speed)
    var bottom := VBoxContainer.new()
    layer.add_child(bottom)
    bottom.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_WIDE, Control.PRESET_MODE_MINSIZE, 12)
    bottom.grow_vertical = Control.GROW_DIRECTION_BEGIN
    var row := HBoxContainer.new()
    bottom.add_child(row)
    var hints := Label.new()
    hints.text = "Space play   •   S skin   •   R reverse   •   Up/Down speed   •   [ ] step   •   Home restart"
    hints.add_theme_font_size_override("font_size", 13)
    bottom.add_child(hints)
    timeline.step = 0.0
    timeline.size_flags_horizontal = Control.SIZE_EXPAND_FILL
    timeline.focus_mode = Control.FOCUS_NONE
    timeline.drag_started.connect(_begin_seek)
    timeline.drag_ended.connect(_end_seek)
    timeline.value_changed.connect(actor.seek)
    row.add_child(timeline)
    clock.custom_minimum_size.x = 160
    clock.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
    row.add_child(clock)

func _begin_seek() -> void:
    scrubbing = true
    resume_on_release = actor.playing
    actor.playing = false

func _end_seek(_changed: bool) -> void:
    actor.playing = resume_on_release
    scrubbing = false

func _clip(index: int) -> void:
    clips.select(index)
    actor.switch_clip(actor.clip_names[index])
    # Changing the range can emit value_changed and silently seek to the end
    # when switching from a longer animation. Keep the new matched phase.
    timeline.set_value_no_signal(0.0)
    timeline.max_value = actor.duration_seconds()
    timeline.set_value_no_signal(actor.current_tick / 120000.0)
    timeline.editable = timeline.max_value > 0.0

func _skin(index: int) -> void:
    skins.select(index)
    actor.set_skin("" if index == 0 else skins.get_item_text(index))

func _toggle() -> void:
    if not scrubbing:
        actor.playing = not actor.playing

func _reverse() -> void:
    actor.set_reverse(not actor.is_reversed())

func _process(_delta: float) -> void:
    var seconds := actor.current_tick / 120000.0
    if not scrubbing:
        timeline.set_value_no_signal(seconds)
    clock.text = "%.3f / %.3f s" % [seconds, actor.duration_seconds()]
    speed.text = "%s×" % actor.speed
    transport.text = "Pause" if actor.playing else "Play"
    direction.text = "Reverse" if actor.is_reversed() else "Forward"

func _unhandled_key_input(event: InputEvent) -> void:
    if not event is InputEventKey or not event.pressed or scrubbing:
        return
    if event.keycode in [KEY_BRACKETLEFT, KEY_BRACKETRIGHT]:
        actor.step_samples(1 if event.keycode == KEY_BRACKETRIGHT else -1)
    elif not event.echo:
        match event.keycode:
            KEY_SPACE: _toggle()
            KEY_R: _reverse()
            KEY_S: _skin((skins.selected + 1) % skins.item_count)
            KEY_HOME: actor.seek(actor.duration_seconds() if actor.is_reversed() else 0.0)
            KEY_UP, KEY_DOWN:
                actor.speed = clampf(actor.speed * (2.0 if event.keycode == KEY_UP else 0.5), 0.0625, 16.0)
            KEY_LEFT, KEY_RIGHT:
                _clip(posmod(clips.selected + (1 if event.keycode == KEY_RIGHT else -1), clips.item_count))
