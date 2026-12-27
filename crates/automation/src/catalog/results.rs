//! Shared result shapes. Only status is required across both success and
//! recovery payloads. Paginated model details remain open to native fields.
use super::*;

fn array(item: Value) -> Value {
    json!({"type":"array","items":item})
}
fn record(required: &[&str]) -> Value {
    json!({"type":"object","required":required})
}
fn index() -> Value {
    json!({"type":"integer","minimum":0})
}
fn text() -> Value {
    json!({"type":"string"})
}

pub(super) fn describe(name: &str, f: &mut Value) {
    if matches!(
        name,
        "get_status"
            | "get_project"
            | "create_project"
            | "open_project"
            | "duplicate_project"
            | "switch_document"
            | "import_skeleton_json"
            | "apply_commands"
            | "undo"
            | "redo"
    ) {
        f["rigs"] = array(record(&[
            "id",
            "name",
            "root",
            "bones",
            "slots",
            "attachments",
            "clips",
        ]));
        f["dirty"] = boolean();
        f["assets"] = index();
        f["ticks_per_second"] = index();
        f["name"] = text();
    }
    if matches!(name, "draft_rig" | "draft_animation" | "commit_draft") {
        f["changes"] = json!({"type":"object"});
        f["rig"] = id();
        if name != "commit_draft" {
            f["validation"] = record(&["valid", "diagnostics", "diagnostic_count", "weights"]);
        } else {
            f["undo"] = object(guard());
            f["clip"] = id();
            f["dirty"] = boolean();
        }
    }
    if matches!(
        name,
        "draft_animation"
            | "review_animation"
            | "render_contact_sheet"
            | "render_preview"
            | "sample_pose"
    ) {
        f["rig"] = id();
        f["skin"] = json!({"anyOf":[id(),{"type":"null"}]});
        f["tick"] = index();
        f["ticks"] = array(index());
        if name != "sample_pose" {
            f["camera"] = record(&["width", "height", "center", "zoom"]);
            f["sample_events"] = array(record(&["tick", "events", "total"]));
        }
    }
    if matches!(name, "get_revision_diff" | "apply_commands") {
        f["changes"] = record(&["offset", "total", "items", "next_offset", "name_changed"]);
    }
    match name {
        "get_revision_diff" => f["dirty"] = boolean(),
        "get_dependencies" => {
            f["entity"] = id();
            f["items"] = array(record(&["from", "to", "relation", "direction"]));
            f["offset"] = index();
            f["total"] = index();
            f["next_offset"] = json!({"anyOf":[index(),{"type":"null"}]});
        }
        "paint_weights" => {
            f["attachment"] = id();
            f["bone"] = id();
            f["samples"] = array(record(&["index", "before", "after"]));
            f["changed_points"] = index();
            f["dry_run"] = boolean();
        }
        "update_event" => {
            f["clip"] = id();
            f["before"] = record(&["id", "tick", "name"]);
            f["event"] = f["before"].clone();
            f["dry_run"] = boolean();
        }

        "get_capabilities" => {
            f["actor"] = json!({"type":"string","enum":["headless","live"]});
            for field in ["overwrite", "file_tools", "system_ffmpeg", "audit_enabled"] {
                f[field] = boolean();
            }
            for field in [
                "animation_tools",
                "time_units",
                "media",
                "art_import",
                "audio_import",
                "motions",
                "preview_overlays",
            ] {
                f[field] = array(text());
            }
            for field in [
                "ticks_per_second",
                "request_bytes",
                "response_bytes",
                "batch_limit",
                "document_limit",
                "draft_limit",
                "draft_ttl_seconds",
            ] {
                f[field] = index();
            }
            f["animation_guide"] = text();
        }
        "get_schema" => f["tool"] = record(&["name", "description", "inputSchema", "outputSchema"]),
        "get_status" => {
            f["active"] = boolean();
            f["live"] = boolean();
        }
        "get_project" => {
            f["project"] = record(&["id", "name", "rigs", "assets"]);
            for section in [
                "bones",
                "slots",
                "attachments",
                "skins",
                "constraints",
                "clips",
                "tracks",
                "events",
                "keys",
                "vertices",
                "assets_page",
            ] {
                f[section] = json!({"type":"object","required":["offset","total","items"],"properties":{"total":index(),"offset":index(),"items":array(json!({"type":"object"}))}});
            }
        }
        "new_ids" => f["ids"] = array(id()),
        "find_entity" => {
            f["total"] = index();
            f["offset"] = index();
            f["matches"] = array(record(&["kind", "id", "name", "rig", "clip"]));
        }
        "list_workspace" => {
            f["files"] = array(object(vec![
                ("path", string()),
                (
                    "kind",
                    json!({"type":"string","enum":crate::workspace::list::KINDS}),
                ),
                ("tool", string()),
                ("bytes", index()),
            ]));
            for field in ["offset", "limit", "total", "scan_limit"] {
                f[field] = index();
            }
            f["next_offset"] = json!({"anyOf":[index(),{"type":"null"}]});
            f["truncated"] = boolean();
        }
        "list_projects" => {
            f["files"] = array(text());
            f["scan_limit"] = index();
        }
        "list_documents" => {
            f["documents"] = array(object(vec![
                ("document_id", id()),
                ("name", text()),
                ("revision", index()),
                ("active", boolean()),
                ("dirty", boolean()),
                ("guard", object(guard())),
                ("path", json!({"anyOf":[text(),{"type":"null"}]})),
                ("saved_revision", json!({"anyOf":[index(),{"type":"null"}]})),
            ]));
            f["limit"] = index();
        }
        "close_project" => {
            f["closed"] = boolean();
            f["active_guard"] = object(guard());
        }
        "save_project" => {
            f["path"] = text();
            f["dirty"] = boolean();
        }
        "list_recipes" => {
            f["recipes"] = array(record(&[
                "motion", "required", "optional", "looping", "phases",
            ]))
        }
        "apply_commands" => {
            f["base_revision"] = index();
            f["dry_run"] = boolean();
            f["command_count"] = index();
        }
        "sample_pose" => f["pose"] = record(&["locals", "world", "draws"]),
        "validate_project" => {
            f["weights"] = record(&["meshes", "vertices", "weighted_vertices"]);
            f["diagnostic_count"] = index();
        }
        "get_history" => {
            f["undo_total"] = index();
            f["redo_total"] = index();
        }
        "draft_animation" | "review_animation" => {
            f["probe"] = record(&["id", "name", "role"]);
            f["unit"] = json!({"type":"string","enum":["frames","seconds","ticks"]});
            f["duration"] = json!({"type":"number"});
            f["name"] = text();
            f["key_count"] = index();
            f["event_count"] = index();
        }
        "get_animation_context" => {
            f["totals"] = record(&["bones", "clips", "slots", "constraints", "skins"]);
            f["rig"] = id();
            f["guide"] = text();
        }
        "render_preview" | "render_contact_sheet" => {
            f["clip"] = json!({"anyOf":[id(),{"type":"null"}]})
        }
        "list_jobs" => {
            f["jobs"] = array(record(&["job_id", "state", "path"]));
            f["truncated"] = boolean();
            f["scan_limit"] = index();
        }
        "export_images" | "export_with_profile" | "recover_job" | "job_get" | "job_cancel" => {
            f["recoverable"] = boolean();
            f["recovered"] = boolean();
            f["recovery_token"] = text();
            f["output_exists"] = boolean();
            f["profile"] = json!({"type":"object"});
            f["source"] = text();
            f["source_sha256"] = text();
            f["job_id"] = id();
            f["state"] = json!({"type":"string","enum":["running","completed","failed","cancelling","cancelled","interrupted"]});
            f["frames"] = index();
            f["rendered_frames"] = index();
            f["path"] = text();
        }
        "validate_export" => {
            f["profile"] = json!({"type":"object"});
            f["path"] = text();
            f["valid"] = boolean();
        }
        "save_export_profile" | "read_export_profile" => {
            f["profile"] = json!({"type":"object"});
            f["path"] = text();
        }
        "export_runtime" => {
            f["verified"] = boolean();
            f["path"] = text();
        }
        "export_pose" | "import_pose" => {
            f["path"] = text();
            f["tick"] = index();
            f["dry_run"] = boolean();
        }
        "export_clip" | "save_motion_preset" => f["path"] = text(),
        "reimport_image" => {
            f["asset"] = id();
            f["source_sha256"] = text();
            f["dry_run"] = boolean();
            f["requires_resize"] = boolean();
            f["old_size"] = array(index());
            f["new_size"] = array(index());
            f["warnings"] = array(text());
        }
        "apply_motion_preset" | "import_clip" | "retarget_clip" => {
            f["clip"] = id();
            f["rig"] = id();
            f["dry_run"] = boolean();
            f["draft"] = record(&["id", "name", "duration"]);
        }
        "import_image" => {
            f["import"] = record(&["rig", "bone", "asset", "slot", "attachment"]);
            f["dry_run"] = boolean();
        }
        "import_layered_art" => {
            f["layer_count"] = index();
            f["layers"] = array(record(&["asset", "slot", "attachment"]));
            f["dry_run"] = boolean();
        }
        "import_skeleton_json" => {
            f["conversion"] = json!({"type":"object"});
            f["dry_run"] = boolean();
        }
        "unpack_atlas" => {
            f["atlas"] = json!({"type":"object"});
            f["dry_run"] = boolean();
        }
        _ => (),
    }
}
