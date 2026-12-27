# Ember Mage

Open [EmberMage.rigproj](EmberMage.rigproj) in Luma and press Space. The project embeds its textures and has five editable clips at 24 fps. Try `idle`, `attack`, `hurt`, `cast` and `die`. Watch the grip as the staff moves and the casting hand as the sleeve turns.

## Try the MCP tools

Copy [Mage.png](source/Mage.png), [mask-plan.json](source/mask-plan.json) and the project into the same empty folder. Point the MCP client at `luma-mcp --stdio --workspace "<absolute path to the folder>"`. On Windows use `luma-mcp.exe`. The server reads files directly under the workspace root.

1. Call `clean_texture` with `{"path":"Mage.png","destination":"Mage-edge.png","strength":45,"dry_run":true}`. This source already has soft edges. A zero `changed.count` is expected. The dry run writes no PNG.
2. Call `create_project` with `{}`. Copy its `document_id` and use its `revision` as `expected_revision`. Read the mask plan as JSON in your client. Add those two fields and `"dry_run":true` to the object and pass it to `import_cutout`. The plan includes the original PNG digest and 16 parts in draw order.
3. Check `coverage`. At alpha 128, `unclaimed.count` and `outside_repairs.count` should both be zero. Review `unclaimed_faint` and `fragmented_layers` separately. The two eyes belong together. Inspect tiny islands near the boots and cape for stray pixels.
4. Call `open_project` with `"path":"EmberMage.rigproj"`, `"keep_open":true` and the same two project fields from step 2. The finished rig has 22 bones and 19 slots, including three extra wisps.
5. Call `render_preview` with `{"size":512,"tick":0,"supersample":2}`. Repeat with 1 and 4. Compare the hood and staff edges at the same 512 × 512 output size. Supersampling applies only to that preview.
