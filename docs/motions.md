# Sharing editable motion in Luma

In Setup, select a joint and set its **Role**. Roles are explicit, case-sensitive labels. To reuse movement on a second character, assign the same unique role to each corresponding joint. Display names can differ. In the **Motion Library** choose a recipe, amplitude and frame count, then generate a clip or save the settings. **Load motion** imports a recipe or clip bundle as a new clip and chooses an available name from the filename. **Apply pose** adds keys to the current clip. Each import is one validated, undoable edit.

All three v1 formats use UTF-8 JSON. Clips with embedded audio use a v2 binary container. All versions share the 2 MiB file limit and a timebase of 120,000 ticks per second. The importer checks format, version, timebase and typed data. Files contain no scripts or external asset paths.

## Recipe presets

A `.rigpreset.json` file records a deterministic generator and its parameters. It regenerates ordinary editable keys using the receiving skeleton's roles. It does not capture later manual changes to a clip. Use a clip bundle to keep those changes.

```json
{
  "format": "luma.rigpreset",
  "version": 1,
  "ticks_per_second": 120000,
  "motion": "walk",
  "duration": 120000,
  "amplitude": 1.25
}
```

`duration` accepts 8 ticks through one hour. The desktop field uses the active timeline frame rate. `amplitude` accepts a finite value between -10 and 10, including the endpoints. The current [recipes](../crates/document/src/motion.rs) use authored phase landmarks and setup-relative deltas. A legacy preset without an `options` object creates in-place walk or run motion with step events. Advanced presets add `options` with optional `plant` (default true), `stride`, `lift`, `bounce`, `root_motion`, `samples` (default 32), `mirror` and `blink`. Distances default to automatic. Other switches default to false. See the [draft and foot contact workflow](evaluation.md#motion-library).

| Recipe | Required roles |
|---|---|
| idle | pelvis, torso, head |
| walk, run | pelvis, torso, thigh_left, thigh_right, shin_left, shin_right, arm_left, arm_right. Planting also needs root, foot_left, foot_right |
| jump | pelvis, torso, arm_left, arm_right |
| turn, hover | root |
| wave | arm_right, forearm_right |
| attack | torso, arm_right |
| recoil | torso |
| crouch | pelvis, thigh_left, thigh_right, shin_left, shin_right |
| sit, stand | pelvis, torso, thigh_left, thigh_right, shin_left, shin_right |
| look, blink | head for look, eyes for blink |
| reaction, fall | head, torso. Fall also needs pelvis |
| cast | torso, arm_right, forearm_right |
| fly | root, wing_left, wing_right |
| tail | tail, tail_tip |
| trot | root, front_left, front_right, hind_left, hind_right |
| swing | prop |

## Clip bundles

A silent `.rigclip` file contains `format` set to `luma.rigclip`, integer `version` 1, `ticks_per_second`, the source `rig` UUID, its `bones` setup array, and one typed `clip` with tracks, keys, curves and events. Source bone names, roles and transforms are included for mapping. Bone X/Y, rotation, scale and shear channels are supported. Slot, order, constraint, sequence and vertex channels cause rejection of the entire request. Textures, solver definitions and rendered poses are excluded.

The [importer](../crates/document/src/library.rs) validates both the source and mapped animation using the core model. The destination receives new clip, track, key and event IDs. Event names and ticks, subframe timing, curve handles and unwrapped rotations survive transfer.

- Within the original rig, stable bone IDs retain the exact local animation even after a display name changes. A deleted source bone causes an error.
- Across rigs, each animated source role must appear exactly once on both sides. Missing and ambiguous roles cause an error. No matching by guessed names is attempted.
- Translation deltas move through the source setup parent basis and the inverse destination parent basis. The ratio of destination to source world bone length scales the displacement. A zero-length control uses its parent's world length, then one pixel when neither is usable. A rotated basis may create two output axes from a single track. If combining two axes requires incompatible key times or curves, import fails with a request to align them. Singular bases are rejected.
- Scale factors remain multiplicative. Rotation and shear offsets retain the receiving bone's rest orientation. Their signs reverse if the effective parent basis changes handedness. Nonuniform parent scales and different hierarchies can change world trajectories. Check the result at representative poses, especially around contacts.

### Clips with event audio

Save a clip containing one or more cues with **Export clip**, `luma-cli export-clip` or the headless `export_clip` tool. Each writes v2 automatically. Loading the file preserves the samples, timing, gain and stereo balance of each event and rebuilds waveform peaks. The original sound files and FFmpeg are unnecessary for clip transfer. An older reader that supports only v1 cannot open a v2 bundle.

The file begins with seven ASCII bytes `LUMACLP`, a version byte `0x02` and an unsigned 32-bit little-endian manifest byte count. A UTF-8 JSON clip manifest follows with `version` set to 2. The remaining bytes hold one block of stereo 48 kHz signed 16-bit little-endian PCM per distinct audio SHA-256, ordered by first occurrence in the event list. Each block occupies four bytes per frame. Multiple events can share the samples with different mix settings.

The [audio reader](../crates/document/src/library/audio.rs) verifies sample checksums, lengths, frame counts and mix ranges before proposing an edit. Truncation, trailing bytes and audio metadata without matching samples reject the whole file. The 2 MiB limit includes the header, manifest and all distinct samples. This allows at most about 10.9 seconds of unique sound, less for large animations. Use a project for larger transfers.

## Pose snapshots

Choose **Save pose** to capture all bones at the playhead, or capture the rest transforms in Setup. Select a destination clip, move its playhead and choose **Apply pose**. Both endpoints of a clip are valid. Setup captures use tick zero.

The [pose format](../crates/document/src/pose.rs) stores `format` set to `luma.rigpose`, `version` 1, `ticks_per_second`, source `rig` and `clip` IDs, the exact `tick` and a `bones` array. The clip ID is null for Setup. Each bone records its ID, parent ID, role, inheritance mode and seven absolute local values in order. These are X, Y, rotation, signed X scale, signed Y scale, X shear and Y shear. Angles use degrees and retain full turns.

- The sampler reads only bone tracks from the selected clip, before constraints run. The destination solves its own constraints once. Appearance, events, playback layers and solver state stay outside the file.
- Within a rig, bones match by stable ID. Across rigs, every captured bone needs a unique matching role. Parents and inheritance modes must agree. Positions keep their original local units, so check joint spacing across different proportions.
- The importer converts each local value into an offset from the destination rest transform, or a multiplier for scale. The seven keys per bone retain existing IDs and curves at that tick. New keys use linear interpolation. Rest transforms and other keys remain unchanged.
- A snapshot supports 1 through 585 bones within the 4,096 command transaction limit. Missing or ambiguous mappings, zero destination rest scale, unsafe numeric conversions and failed constraint evaluation reject the entire import.

### Selected bones and pose blending

In the inspector, **Save selected bones** saves the primary joint and additional selected joints. Ancestors with `context_only` set to true participate in hierarchy checks but receive no keys. They count toward the size limit. **Pin pose** captures this same selection under a unique name of up to 80 bytes. A window holds up to 64 pins. Select a destination clip and tick, set **Pose mix** above 0 and at most 1 and press a pose name to apply. The blend interpolates local authored values, including full turns. A locked destination rejects the edit. Remove a pin with its close button. Pins are session-local. Use a .rigpose file to keep the snapshot.

## Headless workflow

After building the workspace, run the following from the repository root. The example uses fresh temporary paths and two independently created Beacon rigs.

```sh
work=$(mktemp -d)
target/debug/luma-cli demo "$work/source.rigproj"
target/debug/luma-cli demo "$work/target.rigproj"
target/debug/luma-cli export-clip "$work/source.rigproj" "$work/breathe.rigclip"
target/debug/luma-cli export-preset "$work/stride.rigpreset.json" --motion walk --duration 120000 --amplitude 1.25
target/debug/luma-cli import "$work/target.rigproj" "$work/breathe.rigclip" --name Breathe --expected-revision 0 --dry-run
target/debug/luma-cli import "$work/target.rigproj" "$work/breathe.rigclip" --name Breathe --expected-revision 0 --overwrite
target/debug/luma-cli import "$work/target.rigproj" "$work/stride.rigpreset.json" --name Stride --expected-revision 1 --overwrite
target/debug/luma-cli export-pose "$work/target.rigproj" "$work/reach.rigpose" --ticks 2001
target/debug/luma-cli import "$work/target.rigproj" "$work/reach.rigpose" --ticks 12000 --expected-revision 2 --overwrite
target/debug/luma-cli validate "$work/target.rigproj"
```

The CLI accepts explicit rig and clip UUIDs. Its default export selects the first clip of the first rig. Use `export-pose --setup` to capture rest transforms. The corresponding MCP tools are `export_clip`, `import_clip`, `save_motion_preset`, `apply_motion_preset`, `export_pose` and `import_pose`. Run `cargo test --locked -p luma-document` for roundtrip, scaling, reflection, subframe sampling, unsupported channel, role validation and undo coverage.
