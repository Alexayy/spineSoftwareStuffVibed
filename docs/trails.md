# Inspect motion in the View tab

Select a clip and one or more bones. Open **View** and enable **Trails** to follow each selected tip. Coral dots mark earlier samples and cyan dots mark later ones. Turn **Use tips** off to track joint origins. **Step (fr)** accepts 1 to 120 frames. **Per side** accepts 1 to 24 samples before and after the playhead. Press Enter to apply a number.

Enable **Velocity** independently or alongside trails. Gold arrows show bone velocity. **Vertices** adds purple arrows at transformed vertices of attachments in the selected bones’ slots. **Min px/s** filters out slow motion in world pixels per second. For example, to check foot sliding, select the foot and inspect the arrows while it should be planted.

Arrows estimate motion from neighboring grid samples using their actual tick separation. At range boundaries they use one side. Their length represents 0.1 seconds at that speed, clamped to 6 to 120 screen pixels for visibility. Attachment changes and vertex count changes break correspondence. The grid follows the timeline frame rate, stops at the playback range and never connects the end of a loop to its start.

## Compare poses

**Ghost style** selects **Images**, **Solid silhouettes** or **Outlines**. The two mask styles use rendered transparency, including cutouts. Enable **Compare keyed pose** to overlay the committed pose at the current tick while adjusting an uncommitted pose. Set the onion counts to zero to isolate this comparison. The existing ghost opacity, front or back placement and selection filter apply. Both selecting a style and enabling comparison turn on **Ghosts**.

Trails and arrows pause while a preview edit is active. Committed ghosts remain available. These overlays are editor settings and stay out of exports.

## Bounds and verification

The [overlay](../src/canvas/trails.rs) tracks up to eight visible selected bones, starting with the primary selection, and up to 64 vertices in draw order across those bones. It caches at most 49 sets of world positions. Each paint reuses the viewport pose and evaluates up to four missing samples, nearest first. After four milliseconds it defers remaining work to another paint. A single expensive evaluation can exceed that budget. This cache applies to motion paths and arrows. The separate onion images still render on each repaint.

Run `cargo test --locked --offline -p luma-studio trails -- --nocapture` to check frame spacing, thresholds, outline coverage, bounded cache behavior and preview isolation. In one local debug run on the Beacon demo at 480 × 360, filling all 49 samples took 12 overlay draws and about 16 ms of total work. That measurement excludes frame scheduling and the main artwork render.
