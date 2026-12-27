# Working in Luma Studio

Start the editor with Beacon, select **Wave** and press Space. Stop on a frame where the hands overlap the body to try the selection tools. Use **Setup** for changes to the rig. Select a clip in the transport to return to animation.

## Navigate and select

- Scroll over the viewport to zoom at the pointer. Middle drag pans. Press **F** to frame all artwork or **Shift+F** to frame the selection. **View** has 100% zoom, rulers, checkerboard and artwork visibility. The **Reference** image has separate opacity and center coordinates.
- Click a joint or visible artwork. Right-click to inspect overlapping joints and painted surfaces in picking order. Choose a name, use the plus or minus next to a result, or choose **Select similar siblings** for visible unlocked bones with the same parent and inheritance.
- Shift-click toggles a joint. Drag on empty space to select joint origins in a rectangle. Add to the selection with Shift or subtract with Ctrl. The inspector always has one primary bone. Click a selected bone to make it primary. **Keep primary only** removes the others.
- **Rig** lists the hierarchy, including a role search, fold arrows, parent and child selection, locks, local visibility and favorites. Hiding a joint also hides art assigned to its slots in this view. Locking protects joint edits and picking. These window preferences have no effect on runtime data.
- **Browse** searches the entire project. Use [Links and clip folders](browser.md) to follow dependencies or reorganize animations without changing IDs.

## Pose and rig

Choose **Move** or **Rotate** and drag a joint. **Scale** and **Shear** use the two axis handles on the primary joint. Dragging across the origin can reflect a scale. Alt gives finer motion. In **View**, use **Pixels** and **Degrees** to set position and angle snapping. Zero disables the corresponding snap. Moving a parent and child together applies the displacement once. By default, rotation and scale edits use the bones' individual pivots.

Enable **View → Shared pivot** to transform the selection around the mean of its world-space joint origins. The point stays fixed until changed. **Selection center** recalculates it and **Active joint** uses the primary origin. **Pivot X** and **Pivot Y** accept relative and absolute entries. Use the rotation ring or scale along world X and Y, including signed scale. A single drag can key position, rotation, scale and shear to achieve the requested world transform. The editor avoids double-transforming selected descendants. Locked, inactive, collapsed or solver-driven joints can block the edit. Each rig remembers its own pivot in the window. The pivot is excluded from saved projects.

Type a number in the local transform fields and press Enter. Relative inputs include `+=12`, `-=2`, `*=1.25` and `/=2`. **View → World position** converts a requested X or Y through the parent and checks the evaluated result before applying. If a constraint controls that position, move its target. The inspector shows evaluated position and rotation in parent and world space. Hover over a readout for scale and shear. Editable local, world and pivot fields retain round-trip precision.

In **Setup**, a change to the rest pose can change playback across clips. Inspect the drag before releasing the mouse. Escape cancels an active gesture. Undo restores the entire edit. The following options operate on the bind skeleton before constraints.

- **Keep in place → Children** adjusts the local transforms of unedited children so that they retain their world position and axes. Locked children that require a correction block the transaction.
- **Keep in place → Artwork** adjusts local attachments under moving owners. This includes linked meshes, hidden variants and weighted shapes. Inverse bind matrices derive from the new rest pose. Vertex coordinates, weights and animation keys stay intact.
- Use both options to reposition a joint pivot. Neither option compensates solver output or bakes new animation. A collapsed basis that would require inversion rejects the edit. Parent and inheritance menus preserve the bind transform. Recheck animation on reflected or sheared chains.

Choose a bone in Setup and use **Import art** for a file set or **Rig → Assets → Import folder** for a directory. [Artwork import and management](artwork.md) covers reviewing PSD layers, building a sequence, finding image uses, relinking and reloading. See [mesh editing](mesh.md) for tracing, weights, UVs, auxiliary attachments and skin controls.

Under slot properties, enter eight hexadecimal digits in **RGBA** or **Dark**. Dark applies more color to darker texture channels. Its last byte controls strength, with 00 disabling the effect. It leaves coverage unchanged. In animation use **Key tint** and **Key dark** to animate them independently.

## Direct handles and precision

Choose **Move** with bones visible. In **View → Move handles**, **Tips** and **Targets** control the overlays. **Large** enlarges their hit areas and the scale, shear and shared pivot handles by 50%. These controls use logical screen coordinates at every zoom level. The artwork renderer uses GTK's integer monitor scale up to 4×, stepping down as needed to keep the scaled raster within 16 megapixels and 16,384 pixels per side. Picking, document geometry and export sizes stay independent of display density.

- In **Setup**, drag the primary bone's square along its axis to edit length. This changes the length property, leaving child offsets and key data intact. IK results can change. For a short or zero-length joint, the square sits beyond the tip. A small leader also separates it from overlapping targets. The inspector's **Length** field accepts an exact number or a relative change.
- Select the start, end or target of an active IK chain. Drag the diamond to move its target. The dashed line connects the evaluated effector to the target. **IK gap** measures their separation in world pixels. An intentional mix, softness setting or aim-only constraint can leave a gap even when the solve is valid. Position copy and transform constraints also expose a translation diamond. Rotation-only copy and rotation-driven transform controls use a circle. Drag around the joint to turn it. In Beacon, select the tail and turn the head control to try this.
- **Select constraint target** in **View** selects and frames the control by name. Use the inspector's transform fields for keyboard editing, including scale or shear targets. Handles require a visible, active and unlocked target. Disable the extra preview layer before editing. The overlay shows at most 64 relevant constraint handles at a time.
- Hold Alt at the start of a drag for one tenth of the motion. Under **Transform snap**, **Length** rounds the final length and **Scale ratio** rounds changes relative to the starting scale. For example, a step of 0.1 changes scale in increments of 10% of its starting value. **Pixels** and **Degrees** snap movement and turning. Zero disables each setting. Shift and Ctrl retain their selection behavior over direct handles.

A completed drag commits one transaction. Target drags in animation respect **Auto key**. Setup length is never animated. The [authoring tests](../src/tests/authoring.rs) cover reflected axes, zero length, target edits under a transformed parent, manual keying, undo and scaled raster alignment.

## Animation and comparison

Select **+ Clip** to add an animation. **Frames** sets its end without moving the keys. Shortening past existing content fails validation. With **Auto key** enabled, a completed transform drag commits one edit. With it off, press K to insert staged transforms together. Escape discards the staged pose. Seeking also discards it. See [timeline and curves](timeline.md) for rational frame rates, filtering, range editing and Bézier handles.

**Ghosts** or O shows neighboring poses. **View** accepts up to six before and six after the current time. Enter a spacing and choose **Set**. **Key only** counts distinct key times instead of frames. **Fixed grid** aligns frame samples to multiples of the spacing. Change opacity, offset in art pixels, wrap at clip boundaries, tint by direction, draw in front or restrict ghosts to art on selected bones.

See [motion inspection](trails.md) to compare committed and staged poses, display silhouettes or outlines, plot trails and inspect joint or vertex velocity.

With multiple rigs, **View → Other rigs** places the others behind the active rig. Choose a rig name to edit it. Each remembers the selected joints, transform channel, pinned skins, clip and playhead. **Sync time** plays the other clips at the active tick modulo their duration. Otherwise they remain at the remembered time. Enter an X,Y offset per rig to line them up. Stage offsets and references stay out of exports. All rigs in a project share undo history.

Open **Preview** or press Ctrl+P for a separate player using a snapshot. Test queues, transitions, masks and reverse playback there. Reopen Preview to include later edits. See [playback and motion generation](evaluation.md) and [portable poses](motions.md).

## Event sound

1. Select a clip and seek to a contact. Under **Keys → Event audio**, use **New cue** or drop a WAV, MP3 or OGG file on the window. **Link sound** attaches audio to a selected event. **Unlink** retains the event. Use audio you have permission to include in the project.
2. Select the marker or a nearby event in the panel. Drag its waveform to retime it. Set gain from 0 to 4 and balance from −1 to 1. Choose **Audition** to hear the cue or **Stop** to end playback.
3. **Master** ranges from 0 to 2. Leave **Sink** empty for the system default, or enter the PulseAudio or PipeWire Pulse sink name. **Mute** stops existing voices. These monitor controls leave exported levels unchanged.
4. In **Publish** select **Include sounds** to embed the timed mix in MOV or AVI or to add PCM sidecars to a runtime package. The [format guide](formats.md) describes the time and size limits.

Import uses the system FFmpeg decoder. Playback starts up to eight simultaneous voices through paplay. Forward event crossings trigger monitoring. Scrubs and pose samples are silent. Changing animation speed changes trigger timing while the sound retains its original duration. This is a cue monitor. Output latency depends on the selected device and has not been measured. A host implementing runtime playback decides how to handle sound events.

## Workspace and recovery

Drag tabs between sides or into the floating group. **Layout** also has explicit float controls, named layouts and a reset. Under **Keyboard shortcuts**, click an action's binding and press a new combination. Escape cancels recording. Conflicting assignments are rejected. **Save shortcuts** applies changes across project windows.

In the full editor, shortcuts work with the viewport, timeline, toolbar buttons and floating panels focused. Space toggles playback for the selected clip, even when **New** has focus. Enter still activates the focused button. Hold Left or Right to step through frames. Text fields and popovers keep their own keyboard controls. F6 and Shift+F6 move between panels. The focused timeline retains its key and row navigation.

**History** shows document edits. Use Ctrl+Z to undo and Ctrl+Y or Ctrl+Shift+Z to redo. **Projects** contains recent files, **Save copy** and recovery. At startup the editor compares recovery snapshots with their original files. An identical saved copy is omitted. Divergent edits are shown even when the manual file has a higher revision. A missing or corrupt snapshot falls back to its previous valid backup when available. Open a snapshot as a copy, inspect it and save under a fresh name. Recovery covers committed edits every 120 seconds by default. Adjust **View → Recovery → Seconds** from 15 to 3,600. Copies are under `$XDG_DATA_HOME/luma-studio/recovery` or `~/.local/share/luma-studio/recovery`. Ordinary saves keep the preceding valid project as a sibling backup.
