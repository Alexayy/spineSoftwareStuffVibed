use crate::schema::{boolean, count, definitions, id, object, string};
use luma_core::Result;
use serde_json::{Value, json};

mod artist;
mod results;

type Fields = Vec<(&'static str, Value)>;

fn guard() -> Fields {
    vec![
        ("document_id", id()),
        ("expected_revision", count(0, u64::MAX)),
    ]
}
fn new_document(mut fields: Fields) -> Fields {
    fields.extend([
        ("keep_open?", boolean()),
        ("document_id?", id()),
        ("expected_revision?", count(0, u64::MAX)),
    ]);
    fields
}
fn selection() -> Fields {
    vec![("rig?", id()), ("clip?", id()), ("skin?", id())]
}

fn supersample() -> Value {
    json!({"type":"integer","minimum":1,"maximum":4,"enum":[1,2,4],"default":1})
}

fn polygon_schema() -> Value {
    let point = json!({"type":"array","items":{"type":"number","minimum":-32768,"maximum":32768},"minItems":2,"maxItems":2});
    json!({"type":"array","items":point,"minItems":3,"maxItems":16384})
}

fn cleanup_fields() -> Fields {
    vec![
        ("path", string()),
        ("destination", string()),
        ("dry_run", boolean()),
        ("source_sha256?", string()),
        ("strength?", count(0, 100)),
        (
            "remove_isolated?",
            json!({"type":"array","maxItems":1024,"items":{
                "type":"array","minItems":2,"maxItems":2,"items":count(0,4095)
            }}),
        ),
        (
            "matte?",
            json!({"type":"string","pattern":"^[0-9a-fA-F]{6}$"}),
        ),
        (
            "polygons?",
            json!({"type":"array","items":polygon_schema(),"minItems":1,"maxItems":5461}),
        ),
        (
            "holes?",
            json!({"type":"array","items":polygon_schema(),"minItems":0,"maxItems":5461}),
        ),
    ]
}

fn cutout_fields() -> Fields {
    let polygon = polygon_schema();
    let fill = object(vec![
        ("polygon", polygon.clone()),
        (
            "color?",
            json!({"type":"string","pattern":"^[0-9a-fA-F]{6}$"}),
        ),
    ]);
    let part = object(vec![
        ("name", string()),
        (
            "polygons",
            json!({"type":"array","items":polygon,"minItems":1,"maxItems":5461}),
        ),
        (
            "holes?",
            json!({"type":"array","items":polygon,"minItems":0,"maxItems":5461}),
        ),
        (
            "fills?",
            json!({"type":"array","items":fill,"minItems":0,"maxItems":5461}),
        ),
        ("alpha_min?", count(0, 255)),
    ]);
    let mut fields = guard();
    fields.extend([
        ("path", string()),
        ("rig?", id()),
        ("bone?", id()),
        ("source_sha256?", string()),
        ("dry_run", boolean()),
        (
            "parts",
            json!({"type":"array","items":part,"minItems":1,"maxItems":128}),
        ),
    ]);
    fields
}
fn sampling() -> Fields {
    let mut f = selection();
    let layer = object(vec![
        ("clip", id()),
        ("tick", count(0, i64::MAX as u64)),
        ("alpha", json!({"type":"number","minimum":0,"maximum":1})),
        ("additive", boolean()),
    ]);
    f.extend([("tick?", count(0, i64::MAX as u64)), ("setup?", boolean()),
        ("layers?",json!({"type":"array","items":layer,"minItems":1,"maxItems":8,"description":"Low to high. Omit clip, tick and setup when using layers."}))]);
    f
}
fn recipe_fields() -> Fields {
    vec![
        (
            "motion",
            json!({"type":"string","enum":luma_document::Motion::ALL}),
        ),
        ("duration?", count(8, 432_000_000)),
        (
            "amplitude?",
            json!({"type":"number","minimum":-10,"maximum":10}),
        ),
        (
            "options?",
            object(vec![
                ("plant?", boolean()),
                ("root_motion?", boolean()),
                ("blink?", boolean()),
                ("mirror?", boolean()),
                (
                    "stride?",
                    json!({"type":"number","minimum":-1000000,"maximum":1000000}),
                ),
                (
                    "lift?",
                    json!({"type":"number","minimum":0,"maximum":1000000}),
                ),
                (
                    "bounce?",
                    json!({"type":"number","minimum":0,"maximum":1000000}),
                ),
                (
                    "samples?",
                    json!({"type":"integer","minimum":8,"maximum":128,"multipleOf":4}),
                ),
            ]),
        ),
    ]
}
fn viewport() -> Fields {
    let axis = json!({"type":"number","minimum":-10000000,"maximum":10000000});
    vec![
        (
            "overlays?",
            json!({"type":"array","items":{"type":"string","enum":crate::preview::LAYERS},"uniqueItems":true,"minItems":1,"maxItems":6}),
        ),
        ("checker?", boolean()),
        ("background?", string()),
        ("weight_bone?", id()),
        ("center_x?", axis.clone()),
        ("center_y?", axis),
        (
            "zoom?",
            json!({"type":"number","minimum":0.000001,"maximum":1000000}),
        ),
    ]
}
fn tool(name: &str, description: &str, fields: Fields, read_only: bool) -> Value {
    let mut schema = object(fields);
    if name == "apply_commands" {
        schema["$defs"] = definitions();
    }
    let mut output = json!({"type":"object","required":["status"],"properties":{
        "status":{"type":"string","enum":["ok","error"]},
        "document_id":id(),"revision":count(0,u64::MAX),
        "code":{"type":"string"},"message":{"type":"string"}
    }});
    let fields = &mut output["properties"];
    if matches!(
        name,
        "render_preview"
            | "render_contact_sheet"
            | "get_frame_artifact"
            | "get_asset_thumbnail"
            | "apply_commands"
            | "draft_motion"
            | "draft_rig"
            | "draft_animation"
            | "review_animation"
    ) {
        fields["artifact"] = json!({"type":"object","required":["artifact_id","uri","size","mimeType","sha256","revision","document_id","ttl_seconds","provisional"],"properties":{
            "artifact_id":id(),"uri":{"type":"string"},"size":count(1,16<<20),"mimeType":{"const":"image/png"},
            "sha256":{"type":"string"},"ttl_seconds":count(0,600),"provisional":boolean(),"document_id":id(),"revision":count(0,u64::MAX)
        }});
    }
    if matches!(name, "get_motion_metrics" | "validate_project") {
        fields["diagnostics"] = json!({"type":"array","items":{"type":"object","required":["severity","code","entity","remedy"]}});
    }
    if name == "import_audio" {
        schema["oneOf"] = json!([
            {"required":["name","tick"],"not":{"required":["event"]}},
            {"required":["event"],"not":{"anyOf":[{"required":["name"]},{"required":["tick"]}]}}
        ]);
        fields["dry_run"] = boolean();
        fields["rig"] = id();
        fields["clip"] = id();
        fields["event"] = object(vec![
            ("id", id()),
            ("name", string()),
            ("tick", count(0, i64::MAX as u64)),
            (
                "audio",
                object(vec![
                    (
                        "sha256",
                        json!({"type":"string","pattern":"^[a-f0-9]{64}$"}),
                    ),
                    ("frames", count(1, 60 * luma_io::audio::RATE as u64)),
                    ("gain", schema["properties"]["gain"].clone()),
                    ("balance", schema["properties"]["balance"].clone()),
                ]),
            ),
        ]);
    }
    if name == "get_history" {
        for property in ["undo", "redo"] {
            fields[property] = json!({"type":"array","items":{"type":"string"}});
        }
    }
    artist::output_schema(name, fields);
    results::describe(name, fields);
    if name == "draft_motion" {
        fields["metrics"] = json!({"type":"object","required":["keys","warnings","root_delta"]});
        fields["command"] = json!({"type":"object","required":["type","rig","clip"]});
    }
    if name == "validate_project" {
        fields["valid"] = boolean();
    }
    if name == "get_motion_metrics" {
        fields["samples"] = json!({"type":"array","items":{"type":"object","required":["tick","world","draws","collapsed_triangles"]}});
        fields["seam"] = json!({"type":"object"});
    }
    if name == "clean_texture" {
        for k in ["path", "destination", "source_sha256", "output_sha256"] {
            fields[k] = string();
        }
        fields["dry_run"] = boolean();
        fields["strength"] = count(0, 100);
        let side = u64::from(luma_runtime::MAX_SIDE);
        for k in ["width", "height"] {
            fields[k] = count(1, side);
        }
        for k in ["alpha_changed", "rgb_changed"] {
            fields[k] = count(0, side * side);
        }
        for key in ["changed", "isolated"] {
            fields[key] = json!({"type":"object","required":["count","rect","samples"]});
        }
        fields["removed"] = count(0, 1024);
    }
    if name == "import_cutout" {
        fields["dry_run"] = boolean();
        fields["source_sha256"] = string();
        fields["rig"] = id();
        fields["bone"] = id();
        for k in ["width", "height"] {
            fields[k] = count(1, u64::from(luma_runtime::MAX_SIDE));
        }
        fields["layer_count"] = count(1, 128);
        fields["repaired_pixels"] = count(0, luma_runtime::MAX_PIXELS);
        let side = u64::from(luma_runtime::MAX_SIDE);
        let rect = json!({"type":"array","items":count(0,side),"minItems":4,"maxItems":4});
        let sample = json!({"type":"array","items":count(0,side-1),"minItems":2,"maxItems":2});
        let outliers = object(vec![
            ("count", count(0, side * side)),
            ("rect", json!({"anyOf":[rect,{"type":"null"}]})),
            (
                "samples",
                json!({"type":"array","items":sample,"maxItems":8}),
            ),
        ]);
        let fragment = object(vec![
            ("name", string()),
            ("alpha_min", count(1, 255)),
            ("components", count(2, side * side)),
            ("secondary_pixels", count(1, side * side)),
            (
                "largest_secondary",
                json!({"type":"array","maxItems":4,"items":object(vec![("count",count(1,side*side)),("rect",rect.clone())])}),
            ),
        ]);
        fields["coverage"] = object(vec![
            (
                "fragmented_layers",
                json!({"type":"array","items":fragment,"maxItems":128}),
            ),
            ("unclaimed_faint", outliers.clone()),
            ("alpha_threshold", count(128, 128)),
            ("unclaimed", outliers.clone()),
            ("outside_repairs", outliers),
        ]);
        let layer = object(vec![
            ("name", string()),
            ("asset", id()),
            ("slot", id()),
            ("attachment", id()),
            ("rect", rect),
            ("repaired_pixels", count(0, luma_runtime::MAX_PIXELS)),
        ]);
        fields["layers"] = json!({"type":"array","items":layer,"minItems":1,"maxItems":128});
    }
    json!({"name":name,"description":description,"inputSchema":schema,"outputSchema":output,
        "annotations":{"readOnlyHint":read_only,"destructiveHint":!read_only,"openWorldHint":false}})
}

pub fn tools(live: bool) -> Vec<Value> {
    let mut batch = guard();
    batch.extend([
        (
            "commands",
            json!({"type":"array","items":{"$ref":"#/$defs/command"},"minItems":1,"maxItems":256}),
        ),
        ("dry_run?", boolean()),
        ("idempotency_key?", string()),
        ("include_project?", boolean()),
        ("include_changes?", boolean()),
        ("preview?", boolean()),
    ]);
    batch.extend(sampling());
    batch.extend(viewport());
    let mut frame = sampling();
    frame.push(("size?", count(16, 1024)));
    frame.push(("supersample?", supersample()));
    frame.extend(viewport());
    let mut sheet = selection();
    sheet.extend([("frames?", count(1, 16)), ("size?", count(16, 256))]);
    sheet.extend(viewport());
    sheet.extend([
        ("keyframes?", boolean()),
        (
            "ticks?",
            json!({"type":"array","minItems":1,"maxItems":16,"items":count(0,i64::MAX as u64)}),
        ),
    ]);
    let mut analysis = selection();
    analysis.extend([
        ("bone?", id()),
        ("samples?", count(2, 128)),
        ("start_tick?", count(0, i64::MAX as u64)),
        ("end_tick?", count(0, i64::MAX as u64)),
        ("looping?", boolean()),
    ]);
    let mut draft = recipe_fields();
    draft.extend([
        ("rig?", id()),
        ("name", string()),
        ("preview?", boolean()),
        ("skin?", id()),
    ]);
    let mut paint = guard();
    let coord = json!({"type":"number","minimum":-10000000,"maximum":10000000});
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    paint.extend([
        ("rig", id()),
        ("attachment", id()),
        ("bone", id()),
        (
            "mode",
            json!({"type":"string","enum":["add","subtract","replace","smooth"]}),
        ),
        ("x", coord.clone()),
        ("y", coord),
        (
            "radius",
            json!({"type":"number","minimum":0.000001,"maximum":10000000}),
        ),
        ("strength?", unit.clone()),
        ("hardness?", unit.clone()),
        ("value?", unit),
        (
            "locked?",
            json!({"type":"array","items":id(),"uniqueItems":true,"minItems":1,"maxItems":128}),
        ),
        ("dry_run", boolean()),
    ]);
    let mut event = guard();
    event.extend([
        ("rig", id()),
        ("clip", id()),
        ("event", id()),
        ("name?", string()),
        ("tick?", count(0, i64::MAX as u64)),
        ("gain?", json!({"type":"number","minimum":0,"maximum":4})),
        (
            "balance?",
            json!({"type":"number","minimum":-1,"maximum":1}),
        ),
        ("detach_audio?", boolean()),
        ("dry_run", boolean()),
    ]);
    let page = vec![
        ("offset?", count(0, 100_000_000)),
        ("limit?", count(1, 256)),
    ];
    let mut deps = page.clone();
    deps.extend([
        ("entity", id()),
        (
            "direction?",
            json!({"type":"string","enum":["incoming","outgoing","both"]}),
        ),
    ]);
    let mut tools = artist::tools();
    tools.extend([
        tool("get_revision_diff","Compare the current project with the last save or initial state. Returns paginated stable IDs for created, changed, removed or moved entities, including affected parents.",page,true),
        tool("get_dependencies","Inspect direct references and containment for an entity UUID. Includes bones, assets, skin mappings, mesh weights, constraints, tracks, keys and events. Page with offset and limit.",deps,true),
        tool("paint_weights","Apply one circular stroke to a mesh owner, path or polygon. Use attachment-local x, y and radius. Strength and hardness range from 0 to 1. Set value for replace only. Optional locked bone IDs retain their weights. Review dry_run first.",paint,false),
        tool("update_event","Rename, retime or adjust an existing cue without losing its embedded audio. Optional detach_audio removes the sound. Inspect dry_run before committing.",event,false),
        tool(
            "get_schema",
            "Read the input and output schemas for a single tool available in this session.",
            vec![("tool", string())],
            true,
        ),
        tool(
            "get_history",
            "Inspect undo and redo labels, next operation first. Each page starts at offset on both stacks.",
            vec![("limit?", count(1, 128)), ("offset?", count(0, 100000))],
            true,
        ),
        tool(
            "get_asset_thumbnail",
            "Render a bounded PNG of an embedded image by asset ID. Reports original dimensions and associated rig attachments.",
            vec![("asset", id()), ("size?", count(16, 512))],
            true,
        ),
        tool(
            "get_status",
            "Check active document, revision, dirty state and access mode.",
            vec![],
            true,
        ),
        tool(
            "get_frame_artifact",
            "Read a session preview by artifact ID. Use metadata_only to omit the PNG. Artifacts expire after 600 seconds or earlier on eviction.",
            vec![("artifact_id", id()), ("metadata_only?", boolean())],
            true,
        ),
        tool(
            "get_motion_metrics",
            "Measure inclusive clip samples. Reports bone travel in pixels, root displacement, loop seam, collapsed geometry and action hints. Use a foot bone and contact range for drift.",
            analysis,
            true,
        ),
        tool(
            "list_recipes",
            "List recipe requirements and phases. Include rig to check missing and ambiguous roles on that rig.",
            vec![("rig?", id())],
            true,
        ),
        tool(
            "draft_motion",
            "Prepare a validated, editable add_clip command and motion metrics. Preview returns a contact sheet. No edits are committed.",
            draft,
            true,
        ),
        tool(
            "get_capabilities",
            "Report permissions, motion recipes, limits and available skills. Pass skill to read its full guide and 12 animation principles checklist before working.",
            vec![("skill?",json!({"type":"string","enum":crate::protocol::skill_names()}))],
            true,
        ),
        tool(
            "new_ids",
            "Allocate UUIDs for use as stable IDs in an authoring batch. No changes to the project.",
            vec![("count?", count(1, 256))],
            true,
        ),
        tool(
            "find_entity",
            "Resolve display names or UUIDs to stable identifiers. Returns all matching candidates in source order, with optional rig and kind filters.",
            vec![
                ("query", string()),
                ("rig?", id()),
                ("exact?", boolean()),
                ("offset?", count(0, 10_000_000)),
                ("limit?", count(1, 256)),
                (
                    "kind?",
                    json!({"type":"string","enum":["rig","asset","bone","slot","attachment","skin","constraint","clip","event"]}),
                ),
            ],
            true,
        ),
        tool(
            "get_project",
            "Read current project summary or paginated data by section. For rig sections omit rig to inspect the first one. No embedded image bytes.",
            vec![
                (
                    "section?",
                    json!({"type":"string","enum":["summary","project","assets","bones","slots","attachments","skins","constraints","clips","tracks","events","keys","vertices"]}),
                ),
                ("rig?", id()),
                ("clip?", id()),
                ("track?", id()),
                ("attachment?", id()),
                ("offset?", count(0, 10_000_000)),
                ("limit?", count(1, 256)),
            ],
            true,
        ),
        tool(
            "validate_project",
            "Check rig, reference, curve, geometry and asset invariants without mutation.",
            vec![],
            true,
        ),
        tool(
            "apply_commands",
            "Apply one atomic edit or set dry_run to only validate. Get IDs with new_ids. Transforms use pixels and degrees. Keys are setup-relative, scale keys are factors. For dry_run previews set preview and optionally rig, clip, skin and tick. include_project returns draft data for dry runs only. include_changes reports the first 128 affected IDs.",
            batch,
            false,
        ),
        tool(
            "undo",
            "Revert the most recent transaction. Requires the current document ID and revision.",
            guard(),
            false,
        ),
        tool(
            "redo",
            "Reapply an undone transaction. Requires the current document ID and revision.",
            guard(),
            false,
        ),
        tool(
            "sample_pose",
            "Get local transforms, world matrices, resolved vertices, UVs, tints and draw order. Defaults to first rig and clip at tick 0. Set setup to omit animation.",
            sampling(),
            true,
        ),
        tool(
            "render_preview",
            "Return PNG and camera for one evaluated pose. Set center_x, center_y and zoom together. Optional supersample 1 (default), 2 or 4 smooths edges before overlays at the requested size. Optional checker or RRGGBBAA background. Defaults to first rig and clip, 384 pixels, tick zero. Set setup to omit animation.",
            frame,
            true,
        ),
        tool(
            "render_contact_sheet",
            "Render a shared-camera PNG grid. Choose frames, ticks or keyframes, up to 16 cells. Optional overlays as for render_preview.",
            sheet,
            true,
        ),
    ]);
    if live {
        let mut fields = guard();
        fields.extend([
            ("rig?", string()),
            ("clip", string()),
            ("play?", boolean()),
            (
                "at?",
                json!({"type":"number","minimum":0,"maximum":432000000}),
            ),
            ("fps?", count(1, 240)),
            (
                "unit?",
                json!({"type":"string","enum":["seconds","frames","ticks"]}),
            ),
        ]);
        let mut spec = tool(
            "show_animation",
            "Select a committed clip in the connected editor. Use its exact name or UUID, the current guard and optional at (seconds, or frames with fps). Pauses at that time unless play is true. Does not edit or save the project.",
            fields,
            false,
        );
        spec["annotations"]["destructiveHint"] = json!(false);
        spec["outputSchema"]["properties"]["view"] = object(vec![
            ("rig", id()),
            ("clip", id()),
            ("tick", count(0, i64::MAX as u64)),
            ("play", boolean()),
        ]);
        tools.push(spec);
    }
    if !live {
        let mut retarget = guard();
        retarget.extend([
            ("source_document_id", id()),
            ("source_revision", count(0, u64::MAX)),
            ("source_rig", id()),
            ("source_clip", id()),
            ("rig", id()),
            ("name", string()),
            ("dry_run", boolean()),
        ]);
        let mut reimport = guard();
        reimport.extend([
            ("asset", id()),
            ("path", string()),
            ("layer?", string()),
            ("allow_resize?", boolean()),
            ("source_sha256?", string()),
            ("dry_run", boolean()),
        ]);
        let mut switch = guard();
        switch.push(("target_document_id", id()));
        let mut duplicate = guard();
        duplicate.push(("name", string()));
        let mut close = guard();
        close.push(("discard?", boolean()));
        let mut import = guard();
        import.extend([
            ("path", string()),
            ("rig?", id()),
            ("bone?", id()),
            ("dry_run?", boolean()),
        ]);
        let mut save = guard();
        save.extend([("path", string()), ("overwrite?", boolean())]);
        let mut export = guard();
        export.push(("path", string()));
        let mut export_clip = export.clone();
        export_clip.extend([("rig?", id()), ("clip?", id())]);
        let mut export_pose = export_clip.clone();
        export_pose.extend([
            ("tick?", count(0, i64::MAX as u64)),
            ("setup?", boolean()),
            ("dry_run?", boolean()),
        ]);
        let mut import_pose = export_clip.clone();
        import_pose.extend([("tick", count(0, i64::MAX as u64)), ("dry_run", boolean())]);
        let mut audio = export_clip.clone();
        audio.extend([
            ("event?", id()),
            ("tick?", count(0, i64::MAX as u64)),
            ("name?", string()),
            ("gain?", json!({"type":"number","minimum":0,"maximum":4})),
            (
                "balance?",
                json!({"type":"number","minimum":-1,"maximum":1}),
            ),
            ("dry_run", boolean()),
        ]);
        let mut import_motion = export.clone();
        import_motion.extend([("rig?", id()), ("name", string()), ("dry_run?", boolean())]);
        let mut preset = export.clone();
        preset.extend(recipe_fields());
        let mut recover = guard();
        recover.extend([("job_id", id()), ("recovery_token", string())]);
        let mut images = export.clone();
        images.push(("recoverable?", boolean()));
        images.extend(selection());
        images.push(("supersample?", supersample()));
        images.extend([
            (
                "format",
                json!({"type":"string","enum":["png","jpeg","gif","sheet","apng","packed","psd","mov","avi"]}),
            ),
            ("frames?", count(1, 256)),
            ("size?", count(16, 1024)),
            ("preroll_cycles?", count(0,16)),
        ]);
        let mut save_profile = export.clone();
        save_profile.extend(selection());
        save_profile.extend([
            ("format",json!({"type":"string","enum":["runtime","png","jpeg","gif","sheet","apng","packed","psd","mov","avi"]})),
            ("name?",string()), ("frames?",count(1,256)), ("size?",count(16,1024)),
            ("start_tick?",count(0,i64::MAX as u64)), ("end_tick?",count(0,i64::MAX as u64)),
            ("include_last?",boolean()),("preroll_cycles?",count(0,16)),("audio?",boolean()),("jpeg_quality?",count(1,100)),
            ("loops?",count(0,65535)),("supersample?",supersample()),
            ("background?",string()),("page_size?",count(3,4096)),("padding?",count(0,32)),("extrusion?",count(0,32)),
            ("trim?",boolean()),("rotate?",boolean()),("aliases?",boolean())
        ]);
        let mut with_profile = export.clone();
        with_profile.extend([("profile", string()), ("recoverable?", boolean())]);
        tools.extend([
            tool("save_export_profile","Create a new .rigexport.json named preset without publishing. Optional background is RRGGBBAA. Use page_size and padding for runtime or packed frames. Optional audio includes embedded cues in runtime or MOV/AVI output.",save_profile,false),
            tool("read_export_profile","Inspect and validate a workspace .rigexport.json preset without publishing.",vec![("path",string())],true),
            tool("validate_export","Check an unused path and a saved .rigexport.json profile against this guarded revision. Validates selection, range and filtered runtime dependencies without writing or encoding.",with_profile.clone(),true),
            tool("export_with_profile","Publish one immutable revision using a workspace .rigexport.json profile and a fresh output directory. Set recoverable=true on a saved revision to allow restart. Poll job_get.",with_profile,false),
            tool("import_skeleton_json","Read the supported subset of 3.8.x, 4.1.x or 4.2.x exported skeleton JSON with sibling PNG textures or a text atlas. Inspect a dry run first. Commit creates a new project. If one is active pass keep_open=true and its guard.",new_document(vec![("path",string()),("atlas?",string()),("dry_run",boolean())]),false),
            tool("unpack_atlas","Inspect or unpack a text .atlas with sibling PNG pages into a fresh directory. Preview first with dry_run.",vec![("path",string()),("destination",string()),("dry_run",boolean())],false),
            tool("list_workspace","Discover import candidates at the approved workspace root before opening a project. Returns filename in path, kind, bytes and suggested tool. Filter by kind. For the next page reuse the filter and pass next_offset as offset. Default 64 entries. Images include PSD layers. Motion includes clips, poses and presets.",vec![
                ("kind?",json!({"type":"string","enum":crate::workspace::list::KINDS})),
                ("offset?",count(0,crate::workspace::list::SCAN_LIMIT as u64)),("limit?",count(1,128)),
            ],true),
            tool("list_projects","List project files at the approved workspace root.",vec![],true),
            tool("reimport_image","Replace asset pixels from a PNG, JPEG or single named PSD layer, retaining all references and geometry. Preview with dry_run, then pass source_sha256. Changed dimensions need allow_resize=true.",reimport,false),
            tool("retarget_clip","Transfer a bone animation plus events and audio from a second open project by ID or semantic bone roles. Use list_documents for source_revision and the active guard. Creates a new named clip. Inspect dry_run first.",retarget,false),
            tool("list_documents","Inspect all open documents, active first. Each has its own guard, undo history and save destination. A null path means unsaved.",vec![],true),
            tool("switch_document","Activate another open project by target_document_id. Supply the guard of the current document from list_documents. Returns the new summary.",switch,false),
            tool("duplicate_project","Activate an independent unsaved copy of the current revision with a new name and project ID. Keeps the source open and preserves entity IDs.",duplicate,false),
            tool("create_project","Create an unsaved blank project or sample rig. If one is active pass keep_open=true and its guard.",new_document(vec![("name?",string()),("demo?",boolean())]),false),
            tool("open_project","Load a .rigproj from the approved workspace root. If one is active pass keep_open=true and its guard.",new_document(vec![("path",string())]),false),
            tool("close_project","Close the current project. Dirty documents need explicit discard. Reactivates the most recent remaining project.",close,false),
            tool("save_project","Save to a root-level .rigproj. Replacing the current file requires overwrite and server permission.",save,false),
            tool("import_audio","Embed a workspace WAV, MP3 or OGG cue (32 MiB, 60 seconds, requires FFmpeg). Supply name and tick to create an event or event UUID alone to relink. Gain and balance default to existing settings or 1 and 0. Preview with dry_run first.",audio,false),
            tool("import_layered_art","Place the supported 8-bit RGB raster layers from a PSD relative to the selected bone. Inspect warnings and layers with dry_run first.",import.clone(),false),
            tool("clean_texture","Repair hard alpha steps on a workspace PNG before cutting. Keep registration and write only a new destination PNG. Optional polygons and holes use top-left source pixels. Strength 0..100 (default 65), 0 skips coverage correction. Optional RRGGBB matte removes a known matte from semi-transparent RGB. Inspect isolated samples before including explicit [x,y] points in remove_isolated. Preview with dry_run, then repeat with source_sha256. Does not edit any open project.",cleanup_fields(),false),
            tool("import_cutout","Split a workspace PNG into named parts in back-to-front order. Trace polygons and holes in source pixels from top left, with 16384 vertices total. Add fills under joints or occluders with optional RRGGBB color. Set alpha_min to discard faint pixels. Source center maps to the selected bone. Inspect dry_run coverage for fragmented_layers, unclaimed art, unclaimed_faint and repairs outside the silhouette, then pass source_sha256 to pin the PNG. One edit imports all parts.",cutout_fields(),false),
            tool("import_image","Import a root-level PNG or JPEG on the selected bone, defaulting to the first root. Creates asset, slot and region.",import,false),
            tool("export_pose","Capture all bone channels before constraints at tick in a fresh .rigpose file. Defaults to first clip. Select setup at tick zero to capture rest transforms. Set dry_run to validate without writing.",export_pose,false),
            tool("import_pose","Apply all seven transform keys per bone to a destination clip at tick. Existing keys at that tick are updated. Set dry_run explicitly to preview or commit.",import_pose,false),
            tool("export_clip","Save one motion clip to a new .rigclip file. Defaults to the first rig and clip.",export_clip,false),
            tool("import_clip","Retarget a .rigclip by bone ID or explicit semantic role, creating a new clip with an unused name.",import_motion.clone(),false),
            tool("save_motion_preset","Save a reusable .rigpreset.json recipe without altering the project. Default duration 120000 ticks and amplitude 1.",preset,false),
            tool("apply_motion_preset","Generate an editable clip from a .rigpreset.json recipe. Use dry_run to check role mapping and inspect keys.",import_motion,false),
            tool("export_runtime","Export a new verified runtime package directory in the workspace.",export,false),
            tool("export_images","Start a cancellable image export job to a new workspace directory from an immutable revision. Use recoverable=true on a saved revision to allow restart after disconnect.",images,false),
            tool("list_jobs","List the current or most recent export and unlocked interrupted jobs in the workspace. Review each source, output path and profile before requesting a restart.",vec![],true),
            tool("recover_job","Restart an interrupted export from frame zero. Reopen the exact saved source, then provide its guard and the job_id and recovery_token from list_jobs. Never replaces an output directory.",recover,false),
            tool("job_get","Inspect a running, finished or interrupted export job.",vec![("job_id",id())],true),
            tool("job_cancel","Request cancellation and check final state with job_get. For an interrupted job include recovery_token to retire its record without changing outputs.",vec![("job_id",id()),("recovery_token?",string())],false),
        ]);
    }
    tools
}

// Reject unknown, missing and out-of-range parameters at the protocol edge.
// The command union itself is decoded with deny_unknown_fields by the model.
pub fn check(tools: &[Value], name: &str, args: &Value) -> Result<()> {
    let tool = tools
        .iter()
        .find(|t| t["name"] == name)
        .ok_or("UNKNOWN_TOOL")?;
    let schema = &tool["inputSchema"];
    let fields = args.as_object().ok_or("Arguments must be an object")?;
    for key in schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !fields.contains_key(key) {
            return Err(format!("Missing argument {key}"));
        }
    }
    for (key, value) in fields {
        let spec = schema["properties"]
            .get(key)
            .ok_or_else(|| format!("Unknown argument {key}"))?;
        if matches!(
            name,
            "draft_animation"
                | "draft_rig"
                | "review_animation"
                | "import_cutout"
                | "clean_texture"
        ) {
            artist::validate(key, value, spec)?;
        }
        let ok = match spec["type"].as_str() {
            Some("integer") => value.as_u64().is_some_and(|v| {
                Some(v) >= spec["minimum"].as_u64() && Some(v) <= spec["maximum"].as_u64()
            }),
            Some("string") if spec["format"] == "uuid" => value
                .as_str()
                .is_some_and(|s| s.parse::<uuid::Uuid>().is_ok()),
            Some("string") => value
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 256),
            Some("boolean") => value.is_boolean(),
            Some("number") => value.as_f64().is_some_and(|v| {
                v.is_finite()
                    && Some(v) >= spec["minimum"].as_f64()
                    && Some(v) <= spec["maximum"].as_f64()
            }),
            Some("object") => value.is_object(),
            Some("array") => value.as_array().is_some_and(|a| {
                (1..=spec["maxItems"].as_u64().unwrap_or(256) as usize).contains(&a.len())
            }),
            _ => false,
        };
        if !ok
            || spec["enum"]
                .as_array()
                .is_some_and(|values| !values.contains(value))
        {
            return Err(format!("Invalid argument {key}"));
        }
    }
    Ok(())
}
