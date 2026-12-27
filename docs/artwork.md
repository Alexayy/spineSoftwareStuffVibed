# Import and manage artwork

## Choose files and review

1. In **Setup**, select an unlocked joint. **Import art** opens a multiple-file picker. In **Rig → Assets**, **Import folder** reads a folder and its subfolders. You can also drop artwork files or folders onto the window.
2. Check the thumbnails, order and notices in **Review artwork**. The title identifies the destination rig and joint. Use the checkboxes to exclude individual parts and the arrows to adjust the order. **All** and **None** apply across pages. Hover over a preview for source modification time and SHA-256.
3. Choose how to attach the selected images. Leave **Watch PNG and JPEG files** enabled to receive change notifications in this window.
4. Click **Import selected**. The entire selection is one undo step. Closing the review discards it. A changed project revision or destination blocks an outdated review.

| Mode | Result |
|---|---|
| Slots on selected bone | One slot and region per image, in listed draw order. The last visible item draws on top. |
| One child bone per image or layer | Each child uses the file or layer label. Its origin is at the image center and its length starts at half the image width. A PSD layer's offset moves to its bone. Review these starting points before setting pivots or assigning semantic roles. |
| One image sequence in listed order | One slot and one sequence attachment. Select at least two equally sized PNG or JPEG files. The first selected frame is the setup image. Use **Auxiliary art** to revise the frame list and the animation inspector to key playback. |

For example, a folder containing `foot1.png`, `foot2.png` and `foot10.png` starts in numeric order. The review flags the gap from 3 through 9. It checks numbers immediately before the extension within each exact prefix. Gaps are advisory. Skipped frames stay absent and the sequence uses the order you approve.

Folder imports include the selected folder and subfolder names in display names. Individual files use the filename. Case-insensitive naming collisions receive numbered suffixes. Images with identical decoded pixels and dimensions receive a notice and retain separate asset IDs. Text in names can contain Unicode and spaces. Folder labels in a project never initiate filesystem access.

## Layered artwork

For [supported PSD documents](formats.md#artwork), the review shows each raster layer's center relative to the source canvas, visibility, opacity and blend mode. Hidden layers start with an empty slot assignment and retain their imported region. The review includes the decoder's warnings before you commit. Groups are flattened. Check masks, adjustments, effects and approximated blends in the source application. PSD layers are embedded snapshots. Watching and reloading individual files is available for PNG and JPEG.

## Find, reuse and replace

Go to **Rig → Assets → Browse all artwork** or click a thumbnail. The compact list shows the first 16 assets. The full browser pages through every image and searches names, folder paths, source details and direct references. Search for `unused`, `watched`, `missing`, `changed` or `embedded` to narrow results. **Go to attachment** selects a reference across rigs. Usage counts include region, mesh, linked mesh and sequence attachments. Multiple references in a single sequence count once.

- **Rename** changes the asset display name while retaining its ID, pixels and attachment references. It leaves disk filenames and slot names alone.
- **Attach** places a new region on the active joint using the existing asset ID. **Duplicate and attach** creates an independent embedded asset with a fresh ID.
- **Replace or relink** selects a local PNG or JPEG. **Reload** accepts the current watched file. Both preserve the asset ID, attachment dimensions and UVs. Check the result when the replacement image has a different aspect ratio.
- **Unlink** stops monitoring and keeps the embedded pixels. A missing source leaves the last accepted artwork available. Choose **Replace or relink** to reconnect it.

Watch paths, file timestamps and source hashes belong to the current window. Projects remain portable through embedded pixel data. Opening a project never starts a file watch automatically. Monitor support depends on the filesystem and desktop session. Undoing an import removes its watches. Redo restores embedded data. Watching decisions are independent of document history.

## Limits and verification

Folder scans skip hidden entries, unsupported file types, symbolic links and repeated paths. The review reports the number skipped. Select a smaller folder if it exceeds 8,192 entries, 32 directory levels or 1,024 input files or decoded parts. A malformed supported image stops preparation before any edit. The project allows up to 4,096 images and 256 MiB of decoded RGBA. Files and image names must use UTF-8.

The [import tests](../src/files/art/tests.rs) cover numeric ordering, omitted frames, source changes, layer registration, selection checks, cancellation, portable sequences and undo. The [asset browser tests](../src/sources/library.rs) cover identity and reuse. Run the last command separately in a GTK session with local file monitoring enabled.

```sh
cargo test --locked -p luma-studio files::art
cargo test --locked -p luma-studio sources::library
cargo test --locked -p luma-studio native_art_review -- --ignored --test-threads=1
```
