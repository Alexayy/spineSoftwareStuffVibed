# Timeline and curve editing

Choose a clip in the transport. The dope sheet occupies the bottom of the window. **Keys** on the right contains selection, timing and curve tools. The **View** tab controls playback and onion skins.

## Time and selection

- The timeline grid defaults to 30 fps. Enter an integer or ratio such as `24000/1001` in **FPS**, from 1 through 240 fps. Changing this window setting leaves key times intact. **Seconds** changes the ruler labels. **Snap** rounds horizontal edits to the nearest frame. For subframes, turn snapping off or type an integer in **Tick**. The engine uses 120,000 ticks per second.
- Scroll the dope sheet to see more rows. Hold Ctrl while scrolling for horizontal zoom about the cursor or Shift to pan time. **Fit keys** frames the selection with padding. **Fit time** restores the whole clip and resets the value axis.
- Click a key to select it. Use Shift or Ctrl to toggle individual keys, or hold either and drag on empty space to add a rectangle. Click a row label to select its keys. With a modifier held, clicking a fully selected label removes its keys. **Channel** selects the active channel.
- **Selected bones** follows the hierarchy selection. Choose a row family or type a substring of a channel label in **Find rows** and press Enter. Clear the field to remove the name filter. **Isolate rows** freezes the row set that contains the selected keys. **Release rows** resumes the prior filters. Filtering changes the display and selection tools only.
- **All** and the previous and next key commands use all matching rows, even those outside the scrolled view. With no filters they also include events. Event navigation visits events in order, including multiple payloads at the same tick. Drag an event marker or its waveform to change its start time. Waveforms occupy a separate lane and display up to 64 overlapping cues in the time window.
- **Mark in** and **Mark out** fill the frame fields from the playhead. **Select** includes both endpoints. **Loop range** activates a playback interval. **Clear loop** disables it while keeping the fields. **Full span** resets the bounds to the clip. **Follow** scrolls time to keep the playhead visible during playback and frame stepping.

## Keyboard access

Press **F6** to move between the file toolbar, left panel, pose tools, viewport, right panel, animation controls, timeline and footer. **Shift+F6** moves in reverse. Tab and Shift+Tab visit controls within each region. An amber outline marks keyboard focus. Timeline navigation updates the status text and the accessible name of the drawing area with the clip, channel, tick, available numeric value and selected count.

| With the timeline focused | Action |
| --- | --- |
| Up or Down | Move to the previous or next visible channel |
| Ctrl+Left or Ctrl+Right | Select the previous or next key on this channel |
| Ctrl+Up or Ctrl+Down | Cycle through components of a color or deformation and open its graph |
| Enter | Select the key at the playhead |
| Shift+Enter | Toggle that key in the selection |
| Home or End | Seek to the first or last tick of the clip |
| Left or Right | Step one frame with the default shortcuts |
| G | Toggle the graph with the default shortcut |

Finish staged pose edits or active drags before switching rows. To edit a key without dragging, select it from the timeline and use the numeric fields under **Keys**.

## Dope sheet overview

The strip below the dope sheet always represents the whole clip. The teal rectangle shows the visible time window. The gold line marks the playhead, including when it is outside that window. Gray ticks show keys on the active channel, merging nearby ticks at low zoom. A thin stripe along the top marks the playback loop.

- With the entire clip visible, drag across the strip to zoom into a range. At any zoom level, hold Shift and drag in either direction to choose a new range.
- Drag inside the visible window to pan. Click outside to center the window there, clamped to the clip. Drag either mint handle to move one edge. When the handles are less than 16 pixels apart, use Shift and drag to resize.
- Click **Fit all** on the left to restore the whole clip. These actions leave the playhead, selection, pending pose, loop and undo history intact. During playback, **Follow** resumes once the gesture ends.

The overview appears on the dope sheet for clips longer than one tick when the drawing area is at least 256 × 110 pixels. The graph uses the same time window. Switch back to the dope sheet to see the overview, or use Ctrl and Shift with the scroll wheel in the graph.

## Editing

Drag selected keys together or enter an offset, multiplier and pivot in frames in **Retime**. **Check** runs the same validated transaction as **Apply** without committing. The typed settings survive toggle changes and reset on clip or FPS changes. **Use playhead** returns the pivot to following the playhead. The multiplier must be finite and nonzero. Negative multipliers reverse a contiguous continuous selection on each affected channel, including its Bézier handles. Reversing discrete or stepped intervals is rejected.

- **Ripple** shifts everything strictly after the latest selected key by the change to that boundary, including other channels and events outside the filter. Affected locked bone tracks block the edit. **Extend** allows the end of a clip to grow during retiming and paste. A collision or negative time rejects the operation.
- **Clone** copies the selection with a numeric offset within the current clip. **Cycle** applies the offset to entire numeric tracks that have matching values at zero and the clip end. It splits each component at the seam and freezes automatic handles so their recalculation cannot change the motion. Splits inside a clipped color overshoot are rejected. Select the whole channel again before a further cycle.
- Clipboard edits stay within the window. Paste places the earliest copied key at the playhead. A selection from one bone maps to the active bone. Other combinations require the original rig. Mesh deformations require matching vertex IDs and order. Deformed polygons and paths require matching setup control points.
- For one selected key, **Key tick** changes its time exactly. **Raw value** sets a scalar directly. Bone tracks store setup-relative offsets or scale ratios. Solver mix values must be in the unit interval. For group edits, **Adjust** multiplies selected scalar values before adding the offset.
- **Clean** is conservative. It tests interior keys in disjoint linear bone segments against a local channel tolerance between zero and one. It preserves events, endpoints, non-bone channels and curves. Check the reported counts before editing. This test does not bound final vertex error after constraints.

## Graph

Select a row or key in the dope sheet and switch to **Graph**. Bone channels, constraint mixes and numeric solver parameters have a single curve. For tint, dark tint and deformation, use **Keys → Graph / Component** to choose a curve.

- For color, select Red, Green, Blue or Alpha. Overshoot is clamped to the range from zero to one.
- For deformation, enter a point number starting at one, then choose X or Y. These are offsets in attachment space.
- **Overlay curves** shows the other components of a color or point, or other channels of the active bone. Scroll to zoom values and Alt-scroll to pan. The time controls work as in the dope sheet.
- Drag a node horizontally to change the shared key time or vertically to change the chosen value. A gesture commits as one undo step. With a single key selected, **Key tick** and **Raw value** accept precise numeric edits.
- In the graph, presets, smoothing and numeric adjustments affect the selected component. Applying an interpolation preset in the dope sheet changes the whole key and clears its independent handles. Copying a key keeps its timing offsets, values, automatic modes and all component curves. **Copy curve** and **Paste curve** transfer just the chosen interpolation and normalized handles.

**Link graph tangents** matches the adjacent cubic handle's slope in value per tick while keeping its time position. A nonzero slope cannot match a constant segment. Unlink to create a corner. Enter **Out x, y** and **In x, y** as normalized time and value pairs. The time coordinates must be ordered between zero and one. Value coordinates can overshoot.

**Smooth** marks outgoing segments for automatic monotone smoothing. Neighboring time or value changes update the affected handles. At an extremum the slope becomes zero. Dragging or entering a handle manually switches the edited segment to manual control. **Flat**, **Ease in**, **Ease out** and **Overshoot** set manual cubic presets. Events and discrete channels have no numeric graph.

### Command and file format

Each key's `curve` applies to all components unless overridden in `components`. The sparse object uses decimal component indices as strings. Color runs from 0 through 3 in RGBA order. Deformation runs X then Y for each point, starting at 0. The optional `automatic` array records indices whose stored handles follow neighbors. Old keys without these fields keep their original behavior. The following `edit_timeline` edit holds alpha independently on the selected color keys.

```json
{"kind":"curve_component","index":3,"curve":{"kind":"step"}}
```

The other component edits are `smooth_component` with `index` and `adjust_component` with `index`, `multiply` and `add`. Edit commands validate component bounds and key values before commit. Weld operations reindex surviving components and reject joins whose motion curves disagree.

## Timeline performance

The [release benchmark](../src/timing.rs) exercises the same timeline drawing, range selection, navigation and preview commands as the editor. It can run without a display server. The second command repeats the test with Linux CPU affinity set to logical CPU 6, as used for the measurements below. Choose an available CPU on smaller hosts.

```sh
cargo test --locked --offline --release -p luma-studio benchmark_timeline -- --ignored --nocapture --test-threads=1
taskset -c 6 cargo test --locked --offline --release -p luma-studio benchmark_timeline -- --ignored --nocapture --test-threads=1
```

Measured on 26 December 2026 with Linux Mint 22.3, AMD Ryzen 7 6800HS, Rust 1.100.0 and Cairo 1.18.0. Each fixture has a root and one child bone per row, each animated on a single linear rotation channel at 30 fps. The smaller clip has 64 rows of 1,024 keys. The larger has 128 rows of 2,048 keys. There are no events, assets, constraints or deformation keys. Each operation discards five warmups. Percentiles use the nearest rank from one serial run per build. All table times are wall clock microseconds per operation.

- **Draw overview** scrolls a viewport of 12 rows on a reused 1280 × 316 Cairo image surface with the entire time axis visible. The editor coalesces unselected diamonds closer than one pixel.
- **Draw filtered window** advances a 60-frame window, including both endpoints, while scrolling through matching rows. A case-insensitive search for `arm` matches one quarter of all rows.
- **Filtered range** moves an inclusive eight-frame selection across the same matching rows. It checks that 128 or 256 key IDs were selected.
- **Next key** clears the filter, sets a different playhead position and checks that the next key is exactly one frame later.
- **Retime preview** moves the last filtered selection by about half a frame using the editor's **Check** action. Each sample creates, validates and discards a real document snapshot. The test checks that the stored revision stays unchanged and clean.

| Keys | Operation | Samples | Before p50 | Before p95 | After p50 | After p95 |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 65,536 | Draw overview | 100 | 13,895.01 | 19,061.39 | 13,603.24 | 14,025.27 |
| 65,536 | Draw filtered window | 100 | 1,053.99 | 1,094.22 | 1,068.54 | 1,133.81 |
| 65,536 | Filtered range | 100 | 29.22 | 42.07 | 18.68 | 30.31 |
| 65,536 | Next key | 100 | 63.37 | 87.27 | 17.49 | 33.26 |
| 65,536 | Retime preview | 20 | 14,736.97 | 15,508.84 | 14,177.57 | 14,725.16 |
| 262,144 | Draw overview | 100 | 15,151.11 | 19,152.23 | 13,633.27 | 14,134.52 |
| 262,144 | Draw filtered window | 100 | 1,242.56 | 1,395.87 | 1,066.54 | 1,128.32 |
| 262,144 | Filtered range | 100 | 101.02 | 122.66 | 61.40 | 82.33 |
| 262,144 | Next key | 100 | 1,350.56 | 2,254.47 | 39.27 | 68.87 |
| 262,144 | Retime preview | 20 | 87,357.51 | 117,362.10 | 75,701.86 | 78,762.44 |

The first build scanned every key on matching tracks when selecting a range or stepping to another key. The second build uses binary search on the validated, sorted tracks and event list. Range selection only visits the matching slice. Stepping compares at most one candidate per track and one event time. The same inclusive bounds drive visible key and event drawing.

On the larger clip, median navigation time fell from 1.35 ms to 39 µs, and the filtered selection median fell from 101 µs to 61 µs. The retime algorithm and snapshot validation were unchanged. Full-document preview cost remains significant on the larger clip. CPU frequency, system load and randomly generated IDs varied between runs. Treat small differences and the 20-sample preview p95 cautiously. Fixture construction, GTK widget rebuilding, compositor presentation, GPU work, memory use and end-to-end input latency are outside these measurements.

### Overview follow-up

After adding the navigator, the benchmark uses a 1280 × 336 surface to keep the same 12 rows visible. A repeat on the same CPU and sample counts measured the following drawing times. The fixture has an unkeyed root as the active bone, so these timings include the viewport strip and playhead but exclude dense active-channel markers.

| Keys | Full clip p50 µs | Full clip p95 µs | Filtered window p50 µs | Filtered window p95 µs |
| ---: | ---: | ---: | ---: | ---: |
| 65,536 | 13,777.48 | 14,452.13 | 1,094.91 | 1,208.56 |
| 262,144 | 13,608.42 | 14,064.69 | 1,071.44 | 1,137.92 |

### Retime preview with persistent tangents

On 27 December 2026, a release run after adding component curves and automatic tangent settings measured a median of 224.44 ms for the larger retime preview. Repeating the test on CPU 6 gave 103.31 ms. Both runs exceeded the earlier 75.70 ms median. The table compares one run per build pinned to CPU 6 on the same host, using the 1280 × 336 fixture and sample counts above. All times are microseconds.

| Keys | Operation | Before p50 | Before p95 | After p50 | After p95 |
| ---: | --- | ---: | ---: | ---: | ---: |
| 65,536 | Draw overview | 13,379.76 | 18,891.53 | 13,358.66 | 13,701.09 |
| 65,536 | Draw filtered window | 1,049.92 | 1,080.28 | 1,053.96 | 1,079.65 |
| 65,536 | Filtered range | 29.03 | 42.82 | 18.88 | 30.72 |
| 65,536 | Next key | 14.45 | 32.30 | 12.01 | 30.27 |
| 65,536 | Retime preview | 20,419.66 | 22,317.65 | 5,760.82 | 6,556.81 |
| 262,144 | Draw overview | 13,252.59 | 13,691.35 | 13,593.55 | 13,825.64 |
| 262,144 | Draw filtered window | 1,048.57 | 1,089.90 | 1,083.37 | 1,118.00 |
| 262,144 | Filtered range | 65.85 | 87.85 | 64.46 | 98.97 |
| 262,144 | Next key | 36.29 | 75.26 | 40.89 | 78.16 |
| 262,144 | Retime preview | 103,310.72 | 106,426.84 | 57,344.89 | 58,502.40 |

Validation now formats tangent and curve errors only when it encounters an invalid key. It reserves a hash set for unique key and event IDs, checks ordered component indices by their maximum and visits keys in document order. Retiming checks selection membership while finding the time bounds, saving a full traversal. The editor still creates and validates a complete snapshot for **Check**.

The median preview time decreased by 72% on the smaller fixture and 44% on the larger one. Both clips use linear keys with empty tangent settings. These measurements cover the cost of carrying the extra data through ordinary retiming. They exclude the cost of recomputing curves on densely smoothed tracks. The larger preview still takes several frames at 60 Hz. Drawing, range selection and navigation were unchanged in this pass.
