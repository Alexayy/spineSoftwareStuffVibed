# Luma evaluator and playback v1

The [model](../crates/core/src/lib.rs) and [evaluator](../crates/core/src/eval.rs) have no editor, graphics or file dependencies. Validate constructed projects with `Project::validate()` before playback. Both runtime loaders do this automatically. [The Rust example](../crates/runtime/examples/player.rs) loads the same bundle through both decoders, advances an actor and checks a second instance against its own stationary pose.

```sh
cargo run --locked -p luma-runtime --example player -- /path/to/bundle Walk
cargo test --locked -p luma-core
```

## Pose contract

- The coordinate system uses art pixels, positive Y up, counterclockwise degrees and column vectors. [Transform math](../crates/core/src/math.rs) computes X and Y axes at rotation plus X shear and rotation plus 90° plus Y shear, respectively. Each axis is multiplied by its signed scale. Ordinary world transforms multiply parent by local. `setup_world` returns unconstrained bind matrices. `sample(None, tick, skin)` applies setup constraints including spring offsets for that tick.
- All inheritance modes transform the joint position with the full parent matrix. For partial inheritance, canonical decomposition assigns the first axis direction to rotation, reflection to Y scale, and axis skew to Y shear. Translation mode discards the parent basis. NoRotation removes the canonical rotation. NoScale removes axis magnitudes and shear while preserving handedness. NoReflection makes canonical Y scale positive. Preserve-world reparenting uses this basis and rejects singular inverses. Decomposition can change authored turn counts.
- The timebase is 120,000 ticks per second. Inputs are nonnegative, authored duration is explicit and limited to 24 hours, and the default authoring frame is 4,000 ticks. Before the first key a channel has no effect. The last key holds. Inspecting a pose has no event side effects.
- Position, rotation and shear keys add to setup. Scale keys multiply setup. Rotations retain authored turns, including in layer blends. Linear and step interpolation use exact key boundaries. Cubic control points are normalized relative to the segment, with ordered X in [0, 1]. Bisection solves time in 48 iterations. Values may overshoot, with RGBA and solver mixes clamped to [0, 1]. Attachment, order and sequence indices always switch discretely.
- The evaluator accumulates sparse tracks from bottom to top. Override blends toward the incoming value. Additive adds the difference from the channel's setup value, including scale factor deviations from one. Discrete overrides take effect at alpha 0.5 and additive layers skip discrete switches. Instance control transforms override local transforms before constraints. Named IDs resolve within a rig.
- [Geometry](../crates/core/src/eval/geometry.rs) uses normalized UVs with a top-left origin. Region vertices run from top left clockwise. Each drawable follows slot painter order. A skin maps a logical attachment ID to another in its slot. `sample_skins` and `Player::set_skins` resolve the last matching active skin, with the logical attachment as fallback. A null attachment remains hidden. [Conditional skin members](mesh.md#skin-specific-controls-and-constraints) use the union of active memberships. Inactive bones keep rest-local matrices, and their solvers and artwork are skipped. Sequence keys may select a fixed image or a timed mode. Linked meshes share an independent mesh's vertices, weights and UVs in the same slot, with optional shared deformation.
- Mesh vertices, polygon corners, curve controls and their deformation offsets use attachment-local coordinates. Apply the delta first. Unweighted vertices follow the posed owner and attachment matrix. For a weighted vertex, transform to setup rig space with the setup owner and attachment matrix. Sum each influence's posed world matrix times its inverse bind times this point, multiplied by normalized weight. Inverse bind uses the current rest pose. Weights must be nonnegative and sum to one within 0.000001.
- Hit, path and clip points in `Pose::auxiliary` are evaluated in world space. A point attachment yields its origin and the image of its local unit X endpoint. Masks intersect, begin after their own slot, and end inclusively even if the end slot is empty. A missing end means through the last slot. Every keyed order must place each possible mask before its end. `Pose::bounds` gives conservative unmasked draw bounds, `Pose::pick` tests frontmost visible nearest texels, and `Rig::hits` queries active hit polygons.

## Ordered constraints

[Solvers](../crates/core/src/eval/constraints.rs) run in authored order with a hierarchy refresh after each active constraint. [Validation](../crates/core/src/validate.rs) rejects parent and target feedback, missing dependencies and invalid setup solver inputs. Zero mix bypasses a solver. Runtime evaluation can still reject a particular animated pose, for example if a keyed parent scale makes an inverse singular.

| Solver | Behavior | Limits |
|---|---|---|
| IK and IK chain | Parent-space aim, analytic two-link reach with bend choice and shortest-angle mixing. IK chain also handles longer chains and nonuniform upper transforms using cyclic coordinate descent. Stretch extends reach, compression shortens a single link and a soft zone eases into the reach limit. | Continuous chains of 1 to 64 full-inheritance bones. Multi-link stretch requires uniform scale. Softness excludes stretch. The iterative solver retains its best result after at most 64 sweeps. Bend choice seeds the iteration and convergence is approximate. |
| Copy and Transform | Copy a single local scalar or mix seven fields independently in local or world space. Absolute replaces values. Relative multiplies scale and adds other channels. Offsets are added before blending. Capture setup offsets to preserve the unconstrained relationship in absolute mode. | One destination per solver. World mode uses canonical decomposition and shortest absolute rotation. |
| Follow and Path chain | Follow an arc fraction or place a chain at a distance or fraction. Fixed spacing uses pixels. Percent uses a fraction of path length. Length adds a pixel gap to each link's world length. Proportional divides a fraction of the path by link lengths. Tangent aims along the curve, Chain aims at the next point and Chain scale also fits each link. Separate translation and rotation mixes, deformation, open endpoint extrapolation, closed wrapping and inactive path bypass are supported. | Full inheritance. Open cubics use 3n+1 controls, closed cubics use 3n. Adaptive flattening has a depth limit of 10. Paths are sampled in world space after applying local offsets and skinning each control point. |
| Spring and Dynamics | Spring uses a 120 Hz unit-mass angular offset under constant torque with exponential damping. Dynamics integrates one local channel using the same animated inputs as Physics. | Existing solver definitions load without conversion. Moving parents and additional layers can give different Dynamics results from builds that sampled one raw local track. |
| Physics | A shared fixed-step spring and damper acts on up to seven local channels. Each channel has an independent weight, force and limit. | Reconstructs motion from blended animation and controls before constraint solving. See [fixed-step physics](#fixed-step-physics). |
| Driver and Slider | Driver maps a local property to bone keys. Slider maps a local or world property to a clip subrange with clamping or wrapping. Both ranges may descend. A fixed tick overrides the mapping. Slider supports override and additive transforms, tint and deformation. Override also supports attachment, sequence and order switches. | Sampling is direct, without recursion or event dispatch. Slider cannot drive solver mixes. Its source bone can be keyed. Fixed time and individual solver parameters have no dedicated timelines. |

The [extended solvers](../crates/core/src/eval/constraints/extended.rs) coexist with the original v1 variants. Existing v1 files open unchanged. A reader predating the new variants will reject files that use them. In Setup use the [constraint forms](../src/constraints/extended.rs) to choose chain endpoints, capture offsets and set solver parameters. In Animate, key each constraint's overall mix, or select its owner bone and choose a control under **Solver / Selected Bone**. Enter the absolute value, press the diamond, then choose **Show parameter graph** to edit the curve. Use × to delete the key at the playhead.

| Solver | Numeric controls |
| --- | --- |
| IK chain | Softness when stretch is off |
| Copy and Follow | Copy offset or path position |
| Transform | Per-channel weight and offset |
| Path chain | Position, spacing, rotation offset, translation mix and rotation mix |
| Dynamics | Mass, stiffness, damping, inertia, force and limit of the active channel |
| Physics | Mass, stiffness, damping, inertia, wind, gravity, reference scale and per-channel weight, force and limit |

A parameter track uses a `scalar` key and an absolute setup-space value. For example, target `{"kind":"parameter","constraint":"<constraint UUID>","parameter":{"force":"rotation"}}` drives local rotational force. A shared control uses a string such as `"gravity"`. Setup values supply the reference for additive layers. Invalid solver and parameter combinations fail validation. Interpolated and blended values clamp to the control's allowed range before evaluation.

## Fixed-step physics

In Setup, select a bone and choose **Add constraint → Physics**. In the [form](../src/constraints/physics.rs), **Enable physics** bypasses or restores the effect without deleting the settings. Choose 60, 120 or 240 Hz. Set a positive mass, nonnegative stiffness and damping, and an inertia from 0 to 1. Higher inertia increases resistance to changes in motion. Increase damping to reduce oscillation. Positive wind pushes right, and positive gravity pulls down. **Ref scale** multiplies these two forces in rig pixels.

Each row has a weight from 0 to 1, a constant local force and a positive maximum offset. The row order is X, Y, rotation, X scale, Y scale, X shear and Y shear. Translation offsets use pixels, angular offsets use degrees and scale offsets add to the local scale. Disable unused rows with a zero weight. The solver applies the constraint's animated mix and each row's weight after clamping the offset. Scale, rotation and shear require a nonzero bone length and an uncollapsed active axis. A limit is a displacement bound, so a scale can still cross zero when its offset exceeds the initial scale.

**Force key** optionally reads another bone's animated local change from setup on each corresponding channel. Scale input is the change in scale ratio where setup scale is nonzero. In Animate, key the overall constraint mix to blend the effect. The force bone provides animated driving values. Every fixed step samples the animated coefficients and per-axis forces at its own time. Zero weight clears that axis at the next step. Output gain follows the requested tick even between steps.

The [integrator](../crates/core/src/eval/constraints/physics.rs) samples unconstrained forward kinematics for the bone and its ancestor chain. It measures changes in velocity at the joint and the tips of both local axes. It projects the resulting inertial force and world fields into the inherited local basis, including reflection and nonuniform scale. The joint drives translation, radial force drives scale, and tangential force drives rotation and shear. For timestep $h$, mass $m$, damping $d$, stiffness $k$, offset $x$, velocity $v$ and combined force $F$, implicit Euler gives

$$
v' = \frac{mv+h(F-kx)}{m+hd+h^2k}, \qquad x'=x+h v'.
$$

When the offset crosses its limit, clamp it and clear velocity. A pose permits one million active axis steps and 16 million units of input work across all Dynamics and Physics constraints. The input budget counts the scanned bones and tracks, sampled layers and scalar inputs, controls and chain transforms. Over-budget samples return an error.

### Seek, reset and layers

- With default settings each sample starts from zero offsets and velocities at clip tick zero. Only whole fixed steps contribute. **Reset tick** optionally restarts the solver at a specific tick in each clip. Leave it blank for no additional reset.
- In Preview, **Reset physics** pauses and records a reset at the current lowest track's clip tick. The runtime exposes the same action as `Player::reset_physics()`. No keys or events are created. The reset belongs to that player's track entry and clears when it loops, seeks or is replaced. Sampling before a reset, including reverse playback, reconstructs the earlier pose. Where two resets apply, the later one wins.
- The lowest track supplies the simulation clock. [History sampling](../crates/core/src/player/physics.rs) follows current layer alpha, additive mode, active fade, release, held values, masks, relative speed and playback direction. It holds instance controls constant across reconstruction. Direct `sample_layers` inputs have no speed or loop metadata, so their clocks move backward together from each supplied tick and stop at zero.
- Inputs describe the current configuration. The player does not retain past control changes, completed transitions or a history of previous constraint outputs. Earlier solvers can change the final pose, but their motion is outside the reconstructed input. A player with one fully weighted replacement track and no mask, skin, controls, held values or transition reuses up to 256 solver checkpoints keyed by constraint, clip, reset and step. Other configurations replay their input history. Work limits count the full reconstruction even on a cache hit.
- **Physics preroll** in media publishing accepts 0 through 16 previous full clip cycles. The saved profile field is `preroll_cycles`. The CLI accepts `--preroll-cycles N` on `sample`, `frames` and media `profile`. The Rust equivalent is `Rig::sample_preroll(clip, tick, skin, cycles)`. Before tick zero the integrator wraps animated inputs across clip boundaries and honors the latest authored reset. Bounds and rendered frames use exactly the same history. Preroll emits no earlier events or audio and leaves the exported frame count, timing, clip and runtime data unchanged. Zero preserves the original evaluation. Long clips or high step counts can exceed the normal physics budget.

[Analytical tests](../crates/core/src/eval/tests/physics.rs) cover all seven channels, moving ancestors, reflected bases, layer masks, fades, force inputs, independent players, resets, damping and bounded work. [Bundle tests](../crates/io/tests/physics.rs) compare sampled poses and rendered pixels after project save and load and through both runtime readers. Run the focused checks with

```sh
cargo test --offline --locked -p luma-core physics
cargo test --offline --locked -p luma-io --test physics --test migration
```

## Auxiliary attachments and sequences

Under [Auxiliary art](../src/constraints/auxiliary.rs), choose a bone and create or update an anchor, hit polygon, mask, cubic path or image sequence. Enter local coordinate pairs such as `0,0; 24,0; 24,12`. The bones overlay draws active auxiliary shapes and setup path handles. The inspector accepts numeric coordinates. New masks go before the other slots and new keyed orders preserve the mask interval. The [Mesh and Weights tools](mesh.md#hit-areas-clipping-masks-and-paths) edit individual polygon corners, path knots and handles. They support weights, painting and direct deformation keying.

For a sequence, list image numbers in playback order, starting at 1 in the inspector. In Animate choose the starting image, mode and ticks per frame. The [sequence sampler](../crates/core/src/sequence.rs) counts whole intervals from the most recent key and restarts at every new key. Once clamps to an endpoint, Loop wraps, PingPong visits each endpoint once per turn. Each has a reverse variant starting on the specified image. Hold stays on that image. The serialized start index is zero-based. `Track::sample` returns the authored settings and `Rig::sample_track` resolves the current image index.

## Player

The [Player](../crates/core/src/player.rs) shares an immutable `Arc<Rig>`. Tracks run in ascending numeric order. Use `play_with` to replace a track and clear its queue. Use `enqueue_with` for a change at the next playback boundary, including a looping clip. The final pose holds for the requested nonnegative delay. A zero-duration clip remains at zero until queued work is ready. The range in `PlayOptions` includes both endpoints. Speed is quantized to thousandths from 0.001 to 16 and applies to the per-track clock, delays and fades. Fractional ticks carry between updates.

- `configure` controls alpha and additive mode. `set_mask` filters a track to selected bones and optionally descendants, including their attached slots and meshes. A mask excludes global order and solver mix channels. Solvers still run on the blended pose. `None` removes the mask.
- An explicit transition takes precedence over a directional `set_transition` clip pair and then `set_default_transition`. Queues resolve this choice on insertion. The short `play` and `enqueue` calls request explicit linear transitions. Use `Transition` to select a curve and separate eased thresholds for order and attachment or sequence switches.
- [Fades](../crates/core/src/player/mix.rs) blend shared channels and return omitted channels to lower layers. With `hold_previous`, omitted channels stay at the outgoing contribution. Inspect them with `held_targets` and clear them with `release_held`. Immediate replacement advances the outgoing cursor. A queued replacement holds it on its final pose. Interrupting a fade freezes its current sparse contribution so lower layers remain live.
- `stop` supports Hold with `resume`, Clear for immediate removal, and Fade to release the layer over time and discard its queue. `seek` silently resets fades and held values, rejecting out-of-range absolute ticks. `seek_relative` accepts signed offsets in local clip coordinates and clamps to the active range. Negative offsets always move toward smaller ticks.
- Set `PlayOptions.direction` per entry. `Direction::Forward` advances from start to end. Both reverse modes start at the upper limit and play toward the lower limit. `Direction::Reverse` suppresses authored events, including activation. `Direction::ReverseWithEvents` emits at the upper limit on activation and on descending crossings in [current, previous). Simultaneous keys keep author order. Authored events at the lower limit precede LoopCompleted and any events at the restart. Lifecycle messages continue in both modes. The player clock, queue delays and fade timers advance with nonnegative deltas in all modes. Hosts choose whether to audition sound from returned event metadata.
- [Lifecycle notifications](../crates/core/src/player/timing.rs) include Started, Authored, LoopCompleted, Finished, Interrupted and Removed. Forward activation dispatches keys at the start tick. Forward updates dispatch in (previous, current], including each loop. Terminal events precede restart events. Equal-time authored events preserve author order. Updates order notifications by elapsed player tick then track number. Each committed notification receives a monotonic sequence number. Outgoing authored events are suppressed by default. Set `outgoing_events_until` to the fraction of fade duration through which they remain enabled, inclusive. Alpha and masks only affect the pose.
- Call `drain_notifications()` regularly. The older `drain_events()` consumes the same queue and returns only authored events. The player accepts 256 active tracks, 4,096 queued entries per track and 65,536 undrained notifications. Oversized advances reject atomically. Use `stop(track, StopMode::Clear)` for error reporting when the queue is full. Legacy `clear` always removes the track.

## Preview and presets

Open [Preview](../src/preview.rs) to run a snapshot of the committed rig and active skin stack in a separate player. Reopen after changing the rig. Choose a track, clip, alpha, speed, mask and blend mode. Play now replaces the track. Queue appends a clip using that track's existing settings. Apply track settings changes the current layer without replaying it. The preview takes the editor frame rate at launch. Fade and delay are in frames. Expand Playback range and switch thresholds to specify a subrange, change attachment and order thresholds or release held values. The event cutoff and switch thresholds are fractions. Mute events discards notifications. The monitor reports queued entries, held channels, active tracks and recent events. Step advances the player clock by one frame. Seek and pause moves only the selected track. The adjacent frame arrows move this track silently backward or forward in clip coordinates and pause the preview.

Choose **Forward**, **Reverse · silent** or **Reverse · emit events** for each new playback or queue entry. Direction is fixed for the lifetime of that entry. Use **Play now** to restart a track in another direction.

Expand **Directional mix rules** to set the default or a clip-pair rule. Choose the destination clip at the top of the sidebar and the source in the rules panel. Set the fade, easing, hold mode and thresholds, then use **Set pair**. **Read pair** restores those parameters into the controls. **Remove** deletes that pair and leaves the opposite direction untouched. **Set default** sets the fallback for all tracks. Clear **Use transition table** to override the table with the current controls for an individual entry. The summary lists the first 16 pairs and a count of any others. The player accepts at most 4,096 unique pairs. Existing queued entries keep their resolved rules until Replay rebuilds the queue.

Save a new preset name and enter that name to reload. Files live under the application data directory at `previews/<rig ID>/<name>.rigpreview.json` with a 2 MiB limit. [PlaybackPlan](../crates/core/src/player/plan.rs) stores a recipe with rig ID, skin list, track settings, masks, initial clips, directions, queues, default transition and ordered clip pairs. Replay recreates the player from the beginning. The plan omits the current playhead and any in-progress transition. Original v1 recipes load with forward direction, zero-duration linear default and no pair overrides. The writer omits these fields when unchanged. The Rust API also exposes custom Bézier transition handles.

Tests cover [analytic poses, weighted deforms, controls and instance isolation](../crates/core/src/eval/tests.rs), [IK](../crates/core/src/eval/ik.rs), [spring and path checks](../crates/core/src/eval/constraints.rs), [extended solvers](../crates/core/src/eval/tests/solvers.rs) and [timing, transitions and sequence playback](../crates/core/src/eval/tests/playback.rs). Small analytic pose checks use absolute tolerances of 1e-8 or tighter. The long-chain reach test uses a residual below 1e-5. Mesh validation checks indices, degenerate and duplicate faces, normalized UVs and influences. It does not establish that arbitrary triangulations are manifold or free of overlapping faces.

## Motion library

The [recipe panel](../src/recipes.rs) converts the current editor's frame count to ticks. Select one of 21 original [recipes](../crates/document/src/motion.rs) to see required roles, phases and repeat behavior. Missing or duplicate roles fail with the role name. **Assign suggested roles** is a separate undoable action limited to exact unambiguous name matches after normalizing case, spaces and hyphens. It never overwrites an existing assignment. Use the Setup role field to supply any other mapping.

1. Set duration, amplitude, optional mirroring and a blink cue. For Walk or Run, enable **Plant feet** to bake contact-aware joint rotations. A blank distance chooses a value proportional to the shorter leg and amplitude. Customize stride, swing lift and hip bounce in pixels. Use 8 to 128 samples per cycle, in multiples of four.
2. Choose **Move root by stride** to encode travel on root X. Otherwise the clip stays in place and the host moves the actor by the chosen stride per cycle. With root travel enabled, accumulate that displacement once when looping. Mirroring swaps side roles and contact cues and reverses travel. Automatic mirroring follows role conventions and cannot guarantee symmetry for an asymmetric setup.
3. **Preview draft** dry-runs the exact candidate on a document snapshot and opens a separate player. Inspect the estimated loop seam, foot drift and root travel in the inspector. **Add clip** commits that same candidate as one undoable edit. Changing parameters or the source revision requires another preview. **Save preset** stores the recipe parameters. See [motion interchange](motions.md) for transfer behavior.

[Contact baking](../crates/document/src/motion/gait.rs) requires a root, its pelvis child and two direct thigh, shin and foot chains with full inheritance. Pelvis and thigh world axes must be orthogonal and uniform in magnitude. The leg lengths derive from hip, knee and ankle positions. Feet preserve setup orientation. The initial floor is the lower ankle height. Left and right contacts are half a cycle apart. Stance covers half a walk cycle and three eighths of a run cycle. The solver places the knee by the cosine law, then converts hip, shin and foot angles to editable local keys. It rejects unreachable targets. It does not impose anatomical limits or handle terrain. Disable planting for the simpler rotation-based motion.

The [draft report](../crates/document/src/motion/recipe.rs) measures unconstrained forward kinematics, with a warning if constraints could change the results. The seam is the largest distance between corresponding bone origins or tips at the two endpoints, after removing root translation. Slip is the maximum displacement of either ankle during stance compared with its initial contact. For in-place motion this accounts for the host's expected uniform travel. Sampling includes intermediate points between authored keys. A warning appears above 0.5 pixels. The preview displays the actual constrained pose. [Recipe tests](../crates/document/tests/recipes.rs) exercise both travel policies, mirroring, reach checks, role failures, repeatability, editable presets and undo. Each generation gets fresh object IDs.

## CPU baseline

Run the [benchmark](../crates/core/src/eval/tests/benchmark.rs) manually in release mode.

```sh
cargo test --locked -p luma-core --release benchmark_player -- --ignored --nocapture
```

Measured on Linux Mint 22.3, AMD Ryzen 7 6800HS, Rust 1.100.0 on 26 December 2026. Each row includes 100 serial updates after five warmups. Each actor has 64 bones, 65,536 linear animation keys, one weighted grid with two influences per vertex and no constraints. Each update advances by 2,000 ticks, evaluates and drops the complete pose and draw packets. Actors share one rig. Times cover the entire group. They exclude loading, validation, UI, rasterization, GPU submission and presentation. System load and CPU scaling were uncontrolled.

| Vertices per actor | Actors | Median µs | p95 µs |
|---:|---:|---:|---:|
| 100 | 1 | 46 | 65 |
| 100 | 10 | 448 | 479 |
| 100 | 50 | 2,202 | 2,491 |
| 1,000 | 1 | 76 | 92 |
| 1,000 | 10 | 744 | 848 |
| 1,000 | 50 | 3,745 | 4,175 |
| 10,000 | 1 | 322 | 344 |
| 10,000 | 10 | 3,189 | 3,337 |
| 10,000 | 50 | 15,252 | 15,908 |

## Viewport raster baseline

Run the [release comparison](../crates/gpu/tests/performance.rs) on a machine with a Vulkan driver.

```sh
cargo test --locked --release -p luma-gpu --test performance -- --ignored --nocapture
```

On 26 December 2026, Linux Mint 22.3, Ryzen 7 6800HS, Rust 1.100.0, the software Vulkan adapter was Mesa llvmpipe with LLVM 20.1.2. The test used one Beacon actor in Walk, 2,000 ticks per step, 10 warmups and 120 timed samples per size and backend. The camera was fixed from frame zero. CPU times cover evaluation and RGBA rendering. Vulkan times include evaluation, command preparation, submission, synchronization and RGBA readback. The same renderer and texture cache serve both Vulkan sizes.

| Backend | Pixels | Median µs | p95 µs | Samples over 16.67 ms | Process RSS after run, KiB |
|---|---|---:|---:|---:|---:|
| CPU | 848 × 480 | 3,465 | 3,678 | 0 / 120 | 7,116 |
| CPU | 1280 × 720 | 7,851 | 8,422 | 0 / 120 | 12,728 |
| Software Vulkan | 848 × 480 | 1,657 | 1,914 | 0 / 120 | 111,300 |
| Software Vulkan | 1280 × 720 | 3,954 | 5,229 | 0 / 120 | 120,680 |

RSS is the whole process at the end of each run, measured in order, including driver and allocator state. No peak or per-frame memory allocation is inferred. This excludes GTK layout, input handling, timeline work, overlays, display synchronization and actual presentation. The 16.67 ms column measures elapsed compute work only. Physical GPU and display pacing still need independent measurements. See also the [timeline benchmark](timeline.md#timeline-performance).
