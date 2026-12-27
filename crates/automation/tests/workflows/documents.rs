use super::*;

fn guarded(summary: &Value, revision: u64, mut args: Value) -> Value {
    args["document_id"] = summary["document_id"].clone();
    args["expected_revision"] = json!(revision);
    args
}

fn edit(doc: &Value, name: &str) -> Value {
    guarded(
        doc,
        0,
        json!({"idempotency_key":"pose","commands":[{
            "type":"add_bone","rig":doc["rigs"][0]["id"],
            "bone":{"id":BoneId::new(),"name":name,"parent":doc["rigs"][0]["root"],"length":2.0}
        }]}),
    )
}

#[test]
fn guarded_switch_preserves_source_history_pending_drafts_and_retries() {
    let root = Scratch::new();
    let mut c = Client::start_with(&root.0, "--workspace", "2025-11-25", true);
    let a = c.call("create_project", json!({"name":"Primary"}));
    c.call(
        "save_project",
        guarded(&a, 0, json!({"path":"source.rigproj"})),
    );
    let tx = edit(&a, "Elbow");
    c.call("apply_commands", tx.clone());
    let draft = c.call("draft_animation",json!({"name":"Reach","duration":1,"preview":false,"keys":[{"bone":"Elbow","at":0,"rotation":10}]}));
    let art = c.call("render_preview", json!({"setup":true,"size":32}));
    let fetch = json!({"artifact_id":art["artifact"]["artifact_id"],"metadata_only":true});
    assert_eq!(
        c.rejected("create_project", guarded(&a, 0, json!({"keep_open":true})))["code"],
        "REVISION_CONFLICT"
    );
    assert_eq!(
        c.rejected(
            "open_project",
            guarded(&a, 1, json!({"keep_open":true,"path":"source.rigproj"}))
        )["code"],
        "DOCUMENT_LOCKED"
    );
    let b = c.call(
        "duplicate_project",
        guarded(&a, 1, json!({"name":"Variant"})),
    );
    assert_ne!(a["document_id"], b["document_id"]);
    assert_eq!(b["rigs"][0]["bones"], 2);
    assert_eq!(b["revision"], 0);
    assert_eq!(c.call("get_history", json!({}))["undo_total"], 0);
    assert_eq!(
        c.rejected("get_frame_artifact", fetch.clone())["code"],
        "ARTIFACT_UNAVAILABLE"
    );
    c.rejected("commit_draft", draft["commit"].clone());
    let tx_b = edit(&b, "Wrist");
    c.call("apply_commands", tx_b.clone());
    c.call(
        "save_project",
        guarded(&b, 1, json!({"path":"variant.rigproj"})),
    );
    let list = c.call("list_documents", json!({}));
    assert_eq!(list["documents"][0]["path"], "variant.rigproj");
    assert_eq!(list["documents"][1]["dirty"], true);
    assert_eq!(list["documents"][1]["path"], "source.rigproj");
    let to_a = json!({"target_document_id":a["document_id"]});
    assert_eq!(
        c.rejected("switch_document", guarded(&b, 0, to_a.clone()))["code"],
        "REVISION_CONFLICT"
    );
    c.call("switch_document", guarded(&b, 1, to_a));
    assert_eq!(c.call("apply_commands", tx)["revision"], 1);
    let third = c.call("create_project", guarded(&a, 1, json!({"keep_open":true})));
    let closed = c.call("close_project", guarded(&third, 0, json!({})));
    assert_eq!(closed["active_guard"], guarded(&a, 1, json!({})));
    assert_eq!(c.call("get_frame_artifact", fetch)["revision"], 1);
    assert_eq!(
        c.call("commit_draft", draft["commit"].clone())["revision"],
        2
    );
    assert_eq!(
        c.call("undo", guarded(&a, 2, json!({})))["rigs"][0]["clips"],
        0
    );
    c.call(
        "save_project",
        guarded(&a, 3, json!({"path":"source.rigproj","overwrite":true})),
    );
    c.call("close_project", guarded(&a, 3, json!({})));
    assert_eq!(c.call("apply_commands", tx_b)["revision"], 1);
    assert_eq!(c.call("get_status", json!({}))["rigs"][0]["bones"], 3);
    let reopened = c.call(
        "open_project",
        guarded(&b, 1, json!({"keep_open":true,"path":"source.rigproj"})),
    );
    assert_eq!(reopened["document_id"], a["document_id"]);
    assert_eq!(reopened["revision"], 3);
    assert_eq!(reopened["rigs"][0]["bones"], 2);
}

#[test]
fn session_limit_never_evicts_dirty_documents() {
    let root = Scratch::new();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let mut active = c.call("create_project", json!({}));
    let limit = c.call("get_capabilities", json!({}))["document_limit"]
        .as_u64()
        .unwrap();
    for _ in 1..limit {
        active = c.call(
            "create_project",
            guarded(&active, 0, json!({"keep_open":true})),
        );
    }
    c.call("apply_commands", edit(&active, "Tip"));
    assert_eq!(
        c.rejected(
            "duplicate_project",
            guarded(&active, 1, json!({"name":"Too many"}))
        )["code"],
        "DOCUMENT_LIMIT"
    );
    assert_eq!(
        c.rejected("close_project", guarded(&active, 1, json!({})))["code"],
        "UNSAVED_CHANGES"
    );
    assert_eq!(
        c.call("list_documents", json!({}))["documents"]
            .as_array()
            .unwrap()
            .len() as u64,
        limit
    );
}

#[test]
fn interrupted_job_requires_exact_source_review_and_free_output() {
    let root = Scratch::new();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let project = c.call("create_project", json!({"demo":true}));
    let export = guarded(
        &project,
        0,
        json!({"path":"frames","format":"png","size":128,"frames":32,"recoverable":true}),
    );
    assert_eq!(
        c.rejected("export_images", export.clone())["code"],
        "UNSAVED_CHANGES"
    );
    c.call(
        "save_project",
        guarded(&project, 0, json!({"path":"hero.rigproj"})),
    );
    let job = c.call("export_images", export);
    c.child.kill().unwrap();
    c.child.wait().unwrap();
    drop(c);
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let list = c.call("list_jobs", json!({}));
    let record = &list["jobs"][0];
    assert_eq!(record["job_id"], job["job_id"]);
    assert_eq!(record["source"], "hero.rigproj");
    assert_eq!(record["state"], "interrupted");
    assert_eq!(record["output_exists"], false);
    let job_id = json!({"job_id":job["job_id"]});
    assert_eq!(
        c.call("job_get", job_id.clone())["recovery_token"],
        record["recovery_token"]
    );
    c.rejected("job_cancel", job_id.clone());
    let input = json!({"path":"hero.rigproj"});
    c.call("open_project", input.clone());
    let resume = guarded(
        &project,
        0,
        json!({"job_id":job["job_id"],"recovery_token":record["recovery_token"]}),
    );
    let mut wrong = resume.clone();
    wrong["recovery_token"] = json!("stale");
    assert_eq!(
        c.rejected("recover_job", wrong)["code"],
        "RECOVERY_CONFLICT"
    );
    let src = root.0.join("hero.rigproj");
    let old = fs::read(&src).unwrap();
    fs::write(&src, b"externally altered").unwrap();
    assert_eq!(
        c.rejected("recover_job", resume.clone())["code"],
        "REVISION_CONFLICT"
    );
    fs::write(&src, old).unwrap();
    let output = root.0.join("frames");
    fs::write(&output, b"preserve me").unwrap();
    assert_eq!(
        c.rejected("recover_job", resume.clone())["code"],
        "OUTPUT_EXISTS"
    );
    assert_eq!(fs::read(&output).unwrap(), b"preserve me");
    fs::remove_file(&output).unwrap();
    fs::create_dir(&output).unwrap();
    assert_eq!(c.call("job_get", job_id.clone())["output_exists"], true);
    assert_eq!(
        c.rejected("recover_job", resume.clone())["code"],
        "OUTPUT_EXISTS"
    );
    fs::remove_dir(&output).unwrap();
    assert_eq!(c.call("recover_job", resume)["recovered"], true);
    for _ in 0..400 {
        if c.call("job_get", job_id.clone())["state"] != "running" {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(c.call("job_get", job_id)["state"], "completed");
    assert!(output.join("frames.json").is_file());
    assert!(output.join("frame-0031.png").is_file());
    drop(c);
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    assert_eq!(c.call("list_jobs", json!({}))["jobs"], json!([]));
}

#[test]
fn disconnect_preserves_profile_job_and_explicit_cancel_retires_it() {
    let root = Scratch::new();
    let mut a = Client::start(&root.0, "--workspace", "2025-11-25");
    let mut b = Client::start(&root.0, "--workspace", "2025-11-25");
    let project = a.call("create_project", json!({"demo":true}));
    a.call(
        "save_project",
        guarded(&project, 0, json!({"path":"input.rigproj"})),
    );
    a.call(
        "save_export_profile",
        guarded(
            &project,
            0,
            json!({"path":"job.rigexport.json","format":"png","size":512,"frames":256}),
        ),
    );
    let job = a.call(
        "export_with_profile",
        guarded(
            &project,
            0,
            json!({"path":"out","profile":"job.rigexport.json","recoverable":true}),
        ),
    );
    assert_eq!(b.call("list_jobs", json!({}))["jobs"], json!([]));
    drop(a);
    let record = b.call("job_get", json!({"job_id":job["job_id"]}));
    assert_eq!(record["state"], "interrupted");
    let token = &record["recovery_token"];
    assert_eq!(
        b.call(
            "job_cancel",
            json!({"job_id":job["job_id"],"recovery_token":token})
        )["state"],
        "cancelled"
    );
    assert_eq!(b.call("list_jobs", json!({}))["jobs"], json!([]));
    assert!(!root.0.join("out").exists());
}

#[test]
fn artwork_reimport_brush_dependencies_and_diff_are_guarded() {
    let root = Scratch::new();
    let image = root.0.join("image.png");
    image::RgbaImage::from_pixel(16, 8, image::Rgba([115, 25, 90, 255]))
        .save(&image)
        .unwrap();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({}));
    let rig = &p["rigs"][0]["id"];
    let imported = c.call("import_image", guarded(&p, 0, json!({"path":"image.png"})));
    let asset = &imported["import"]["asset"]["id"];
    let attachment = &imported["import"]["attachment"];
    image::RgbaImage::from_pixel(32, 8, image::Rgba([90, 115, 25, 255]))
        .save(&image)
        .unwrap();
    let mut update = guarded(
        &p,
        1,
        json!({"asset":asset,"path":"image.png","dry_run":true}),
    );
    let proposal = c.call("reimport_image", update.clone());
    assert_eq!(proposal["requires_resize"], true);
    update["dry_run"] = json!(false);
    assert_eq!(
        c.rejected("reimport_image", update.clone())["code"],
        "REVISION_CONFLICT"
    );
    update["source_sha256"] = proposal["source_sha256"].clone();
    c.rejected("reimport_image", update.clone());
    update["allow_resize"] = json!(true);
    assert_eq!(c.call("reimport_image", update)["revision"], 2);
    let target = BoneId::new();
    let edits = guarded(
        &p,
        2,
        json!({"include_changes":true,"commands":[
            {"type":"add_bone","rig":rig,"bone":{"id":target,"name":"Tip","length":12,"parent":p["rigs"][0]["root"]}},
            {"type":"mesh_grid","rig":rig,"attachment":attachment,"columns":2,"rows":1}
        ]}),
    );
    let changed = c.call("apply_commands", edits);
    assert!(
        changed["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "vertex" && r["change"] == "created")
    );
    let mut paint = guarded(
        &p,
        3,
        json!({"rig":rig,"attachment":attachment,"mode":"replace","bone":target,"x":0,"y":0,"radius":20,"value":0.4,"hardness":1,"dry_run":true}),
    );
    assert_eq!(c.call("paint_weights", paint.clone())["changed_points"], 6);
    paint["dry_run"] = json!(false);
    paint["locked"] = json!([target]);
    c.rejected("paint_weights", paint.clone());
    paint.as_object_mut().unwrap().remove("locked");
    let done = c.call("paint_weights", paint);
    assert_eq!(done["samples"][0]["after"], 0.4);
    let refs = c.call(
        "get_dependencies",
        json!({"entity":target,"direction":"incoming","limit":2}),
    );
    assert_eq!(refs["total"], 7);
    assert_eq!(refs["next_offset"], 2);
    let tex = c.call(
        "get_dependencies",
        json!({"entity":asset,"direction":"incoming"}),
    );
    assert!(
        tex["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["from"] == *attachment && i["relation"] == "texture")
    );
    assert_eq!(
        c.call("get_revision_diff", json!({"limit":1}))["changes"]["next_offset"],
        1
    );
    c.call(
        "save_project",
        guarded(&p, 4, json!({"path":"rig.rigproj"})),
    );
    assert_eq!(
        c.call("get_revision_diff", json!({}))["changes"]["total"],
        0
    );
    c.call("undo", guarded(&p, 4, json!({})));
    let diff = c.call("get_revision_diff", json!({}));
    assert_eq!(
        diff["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] == "vertex" && r["change"] == "changed")
            .count(),
        6
    );
}

#[test]
fn retarget_and_event_edits_preserve_source_and_preflight_profiles() {
    let root = Scratch::new();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let a = c.call("create_project", json!({"name":"Source"}));
    let motion = c.call(
        "draft_animation",
        json!({"name":"Hop","duration":1,"preview":false,
        "keys":[{"at":0,"bone":"role:root","y":0},{"at":0.5,"bone":"role:root","y":10}],
        "events":[{"at":0.5,"name":"Peak"}]}),
    );
    let saved = c.call("commit_draft", motion["commit"].clone());
    let b = c.call(
        "create_project",
        guarded(&a, 1, json!({"name":"Destination","keep_open":true})),
    );
    let rig = &b["rigs"][0]["id"];
    let mut args = guarded(
        &b,
        0,
        json!({"source_document_id":a["document_id"],"source_revision":0,"source_rig":a["rigs"][0]["id"],
        "source_clip":saved["clip"],"rig":rig,"name":"Jump","dry_run":true}),
    );
    assert_eq!(
        c.rejected("retarget_clip", args.clone())["code"],
        "REVISION_CONFLICT"
    );
    args["source_revision"] = json!(1);
    assert_eq!(c.call("retarget_clip", args.clone())["events"], 1);
    args["dry_run"] = json!(false);
    let clip = c.call("retarget_clip", args)["clip"].clone();
    let events = c.call("get_project", json!({"section":"events","clip":clip}));
    let mut change = guarded(
        &b,
        1,
        json!({"rig":rig,"clip":clip,"event":events["events"]["items"][0]["id"],
        "name":"Takeoff","tick":1000,"dry_run":true}),
    );
    assert_eq!(
        c.call("update_event", change.clone())["before"]["name"],
        "Peak"
    );
    change["dry_run"] = json!(false);
    assert_eq!(c.call("update_event", change)["event"]["tick"], 1000);
    let cfg = guarded(
        &b,
        2,
        json!({"format":"gif","path":"p.rigexport.json","preroll_cycles":2,"rig":rig,"clip":clip}),
    );
    c.call("save_export_profile", cfg);
    let validate = guarded(&b, 2, json!({"profile":"p.rigexport.json","path":"render"}));
    let ready = c.call("validate_export", validate);
    assert_eq!(ready["profile"]["preroll_cycles"], 2);
    assert_eq!(ready["clip"], clip);
    assert!(!root.0.join("render").exists());
    c.call(
        "switch_document",
        guarded(&b, 2, json!({"target_document_id":a["document_id"]})),
    );
    let original = c.call(
        "get_project",
        json!({"section":"events","clip":saved["clip"]}),
    );
    assert_eq!(original["events"]["items"][0]["name"], "Peak");
}

#[test]
fn parameter_and_component_edits_use_the_public_tool_contract() {
    let root = Scratch::new();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({}));
    let rig = &p["rigs"][0]["id"];
    let bone = &p["rigs"][0]["root"];
    let constraint = Uuid::new_v4();
    let slot = Uuid::new_v4();
    let setup = guarded(
        &p,
        0,
        json!({"commands":[
            {"type":"put_constraint","rig":rig,"constraint":{"id":constraint,"name":"Bounce","mix":0.9,
                "solver":{"kind":"dynamics","bone":bone,"channel":"y","hz":120,"mass":1.0,"inertia":0.6,"limit":10.0,"stiffness":25.0,"damping":6.0,"force":0.0}}},
            {"type":"put_slot","rig":rig,"slot":{"id":slot,"name":"Badge","bone":bone,"attachment":null}}
        ]}),
    );
    c.call("apply_commands", setup);
    let ctx = c.call("get_animation_context", json!({}));
    assert!(
        ctx["constraints"][0]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["parameter"] == "stiffness" && p["setup"] == 25.0)
    );
    let motion=c.call("draft_animation",json!({"name":"Settle","duration":1,"preview":false,
        "slot_keys":[{"at":0,"slot":"Badge","color":[1,0.6,0.5,0.4]},{"at":1,"slot":"Badge","color":[0.1,0.2,0.7,1]}],
        "parameter_keys":[{"at":0,"constraint":"Bounce","parameter":"stiffness","value":22},
            {"at":1,"constraint":"Bounce","parameter":"stiffness","value":18}]}));
    let clip = c.call("commit_draft", motion["commit"].clone())["clip"].clone();
    let tracks = json!({"section":"tracks","clip":clip});
    let first = c.call("get_project", tracks.clone());
    assert_eq!(
        first["tracks"]["items"][1]["target"]["parameter"],
        "stiffness"
    );
    let key = &first["tracks"]["items"][0]["keys"][0]["id"];
    let edit = guarded(
        &p,
        2,
        json!({"commands":[
            {"type":"edit_timeline","rig":rig,"clip":clip,"keys":[key],"edit":{"kind":"curve_component","index":1,"curve":{"kind":"step"}}}
        ]}),
    );
    c.call("apply_commands", edit);
    let second = c.call("get_project", tracks);
    assert_eq!(
        second["tracks"]["items"][0]["keys"][0]["components"]["1"]["kind"],
        "step"
    );
}

#[test]
fn discovery_uses_the_importers_supported_version_filter() {
    let root = Scratch::new();
    for version in ["3.8.99", "4.1.2", "4.2.0", "4.3.0", "3.8.beta"] {
        let s = json!({"skeleton":{"spine":version},"bones":[{"name":"root"}]});
        fs::write(root.0.join(format!("{version}.json")), s.to_string()).unwrap();
    }
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let files = c.call("list_workspace", json!({"kind":"skeleton"}));
    assert_eq!(files["total"], 3);
    let p = c.call("create_project", json!({}));
    c.call(
        "import_skeleton_json",
        guarded(
            &p,
            0,
            json!({"path":"4.2.0.json","dry_run":false,"keep_open":true}),
        ),
    );
    assert_eq!(
        c.call("list_documents", json!({}))["documents"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
