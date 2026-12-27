//! End-to-end client. Exercises actual executable boundaries, never the router.
use base64::{Engine, engine::general_purpose::STANDARD};
use luma_core::{BoneId, ClipId};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use uuid::Uuid;

const BUILT_IN_SKILLS: [&str; 4] = [
    "luma-rigging",
    "luma-animator",
    "luma-publish",
    "luma-texture-cleanup",
];

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("luma-{}", Uuid::new_v4()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    replies: Receiver<String>,
    next: u64,
}
impl Client {
    fn start(dir: &Path, mode: &str, version: &str) -> Self {
        Self::start_with(dir, mode, version, false)
    }
    fn start_with(dir: &Path, mode: &str, version: &str, allow_overwrite: bool) -> Self {
        Self::start_configured(dir, mode, version, allow_overwrite, None)
    }
    fn start_configured(
        dir: &Path,
        mode: &str,
        version: &str,
        allow_overwrite: bool,
        audit: Option<&Path>,
    ) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_luma-mcp"));
        cmd.env_remove("LUMA_MCP_AUDIT_DIR");
        if let Some(dir) = audit {
            cmd.arg("--audit-dir").arg(dir);
        }
        let mut child = cmd
            .args(if allow_overwrite {
                vec!["--allow-overwrite"]
            } else {
                vec![]
            })
            .arg("--stdio")
            .arg(mode)
            .arg(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let out = child.stdout.take().unwrap();
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut c = Self {
            child,
            input,
            replies,
            next: 0,
        };
        let init=c.rpc("initialize",json!({"protocolVersion":version,"capabilities":{},"clientInfo":{"name":"Luma test","version":"1"}}));
        assert_eq!(init["protocolVersion"], version);
        let instructions = init["instructions"].as_str().unwrap();
        assert_eq!(
            instructions.contains("list_workspace"),
            mode == "--workspace"
        );
        assert_eq!(instructions.contains("show_animation"), mode == "--attach");
        for name in BUILT_IN_SKILLS {
            assert!(instructions.contains(&format!("luma://skills/{name}")));
        }
        c.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string());
        c
    }
    fn write(&mut self, data: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{data}").unwrap();
        input.flush().unwrap();
    }
    fn read(&mut self) -> Value {
        let line = self
            .replies
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|error| panic!("MCP response {}: {error}", self.next));
        serde_json::from_str(&line).unwrap()
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        self.write(
            &json!({"jsonrpc":"2.0","id":self.next,"method":method,"params":params}).to_string(),
        );
        let r = self.read();
        assert_eq!(r["id"], self.next, "{r}");
        assert!(r.get("error").is_none(), "{r}");
        r["result"].clone()
    }
    fn invoke(&mut self, tool: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":tool,"arguments":args}))
    }
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let result = self.invoke(tool, args);
        assert_eq!(result["isError"], false, "{tool}: {result}");
        result["structuredContent"].clone()
    }
    fn rejected(&mut self, tool: &str, args: Value) -> Value {
        let result = self.invoke(tool, args);
        assert_eq!(result["isError"], true, "expected rejection: {result}");
        result["structuredContent"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.input.take();
        if std::thread::panicking() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

#[test]
fn skills_are_discoverable_before_opening_a_project() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let list = c.rpc("resources/list", json!({}));
    let resources = list["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 1 + BUILT_IN_SKILLS.len());
    assert_eq!(resources[0]["uri"], "luma://guide/animation");
    let caps = c.call("get_capabilities", json!({}));
    assert!(caps.get("skill").is_none());
    assert_eq!(
        caps["skills"].as_array().unwrap().len(),
        BUILT_IN_SKILLS.len()
    );
    for name in BUILT_IN_SKILLS {
        let uri = format!("luma://skills/{name}");
        let meta = resources.iter().find(|r| r["uri"] == uri).unwrap();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../skills")
            .join(name)
            .join("SKILL.md");
        let expected = fs::read_to_string(path).unwrap();
        assert_eq!(meta["name"], name);
        assert_eq!(meta["mimeType"], "text/markdown");
        assert_eq!(meta["size"], expected.len());
        let read = c.rpc("resources/read", json!({"uri":uri}));
        assert_eq!(read["contents"][0]["uri"], uri);
        assert_eq!(read["contents"][0]["mimeType"], "text/markdown");
        assert_eq!(read["contents"][0]["text"], expected);
        assert!(caps["skills"].as_array().unwrap().contains(&json!(name)));
        let guide = c.call("get_capabilities", json!({"skill":name}));
        assert_eq!(guide["skill"]["uri"], uri);
        assert_eq!(guide["skill"]["text"], expected);
    }
    assert_eq!(
        c.invoke("get_capabilities", json!({"skill":"../README.md"}))["isError"],
        true
    );
    assert_eq!(c.call("get_status", json!({}))["active"], false);
    assert!(fs::read_dir(&tmp.0).unwrap().next().is_none());
}

#[test]
fn headless_authoring_preview_and_runtime_parity() {
    let tmp = Scratch::new();
    image::RgbaImage::from_pixel(16, 8, image::Rgba([39, 120, 208, 255]))
        .save(tmp.0.join("tile.png"))
        .unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let catalog = c.rpc("tools/list", json!({}));
    assert!(
        catalog["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "apply_commands"
                && t["inputSchema"]["$defs"]["command"]["oneOf"].is_array())
    );
    let info = c.call("create_project", json!({"name":"Study"}));
    let doc = &info["document_id"];
    let rig = &info["rigs"][0]["id"];
    let root = &info["rigs"][0]["root"];
    let list = c.rpc("resources/list", json!({}));
    let res = c.rpc("resources/read", json!({"uri":list["resources"][0]["uri"]}));
    let summary: Value =
        serde_json::from_str(res["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(summary["document_id"], *doc);
    let child = BoneId::new();
    let bone = json!({"type":"add_bone","rig":rig,"bone":{"id":child,"name":"Hand","parent":root,"length":20.0}});
    let mut tx = json!({"document_id":doc,"expected_revision":0,"commands":[bone],"dry_run":true});
    assert_eq!(c.call("apply_commands", tx.clone())["revision"], 0);
    tx["dry_run"] = json!(false);
    tx["idempotency_key"] = json!("hand");
    assert_eq!(c.call("apply_commands", tx.clone())["revision"], 1);
    assert_eq!(c.call("apply_commands", tx.clone())["revision"], 1);
    tx["commands"][0]["bone"]["name"] = json!("Changed");
    assert_eq!(
        c.rejected("apply_commands", tx.clone())["code"],
        "IDEMPOTENCY_CONFLICT"
    );
    tx.as_object_mut().unwrap().remove("idempotency_key");
    assert_eq!(
        c.rejected("apply_commands", tx)["code"],
        "REVISION_CONFLICT"
    );
    let import = c.call(
        "import_image",
        json!({"document_id":doc,"expected_revision":1,"path":"tile.png","bone":child}),
    );
    let attachment = &import["import"]["attachment"];
    let clip = ClipId::new();
    let mut batch = json!({"document_id":doc,"expected_revision":2,"dry_run":true,"preview":true,"clip":clip,"tick":60000,"commands":[
        {"type":"mesh_grid","rig":rig,"attachment":attachment,"columns":2,"rows":1},
        {"type":"bind","rig":rig,"attachment":attachment,"bones":[root,child]},
        {"type":"add_clip","rig":rig,"clip":{"id":clip,"name":"Reach","duration":120000}},
        {"type":"set_key","rig":rig,"bone":child,"clip":clip,"channel":"rotation","tick":0,"value":0},
        {"type":"set_key","rig":rig,"bone":child,"clip":clip,"channel":"rotation","tick":120000,"value":90}
    ]});
    let preview = c.invoke("apply_commands", batch.clone());
    assert_eq!(preview["structuredContent"]["revision"], 2, "{preview}");
    let png = STANDARD
        .decode(preview["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert!(
        image::load_from_memory(&png)
            .unwrap()
            .to_rgba8()
            .pixels()
            .any(|p| p[3] != 0)
    );
    assert_eq!(
        fs::read_dir(&tmp.0).unwrap().count(),
        1,
        "Dry preview must not write files"
    );
    let unexpected_save = json!({"document_id":doc,"expected_revision":2,"commands":batch["commands"],"preview":true});
    c.rejected("apply_commands", unexpected_save);
    batch.as_object_mut().unwrap().remove("clip");
    batch.as_object_mut().unwrap().remove("tick");
    batch["dry_run"] = json!(false);
    batch["preview"] = json!(false);
    let mut bad = batch.clone();
    bad["commands"][4]["bone"] = json!(BoneId::new());
    c.rejected("apply_commands", bad);
    let current = c.call("get_project", json!({}));
    assert_eq!(current["revision"], 2);
    assert_eq!(current["rigs"][0]["clips"], 0);
    assert_eq!(c.call("apply_commands", batch)["revision"], 3);
    assert_eq!(
        c.call("undo", json!({"document_id":doc,"expected_revision":3}))["rigs"][0]["clips"],
        0
    );
    assert_eq!(
        c.call("redo", json!({"document_id":doc,"expected_revision":4}))["rigs"][0]["clips"],
        1
    );
    let sheet = c.invoke("render_contact_sheet", json!({"frames":4,"size":48}));
    assert_eq!(
        sheet["structuredContent"]["ticks"],
        json!([0, 30000, 60000, 90000])
    );
    assert_eq!(sheet["content"][1]["type"], "image");
    let pose = c.call("sample_pose", json!({"tick":60000}));
    assert_eq!(pose["pose"]["locals"][child.to_string()]["rotation"], 45.0);
    let found = c.call(
        "find_entity",
        json!({"kind":"bone","rig":rig,"query":"hANd","exact":true}),
    );
    assert_eq!(found["total"], 1);
    assert_eq!(found["matches"][0]["id"], json!(child));
    let links = c.call("find_entity", json!({"query":clip}));
    assert_eq!(links["matches"][0]["name"], "Reach");
    let layers = json!([{"clip":clip,"tick":60000,"alpha":1.0,"additive":false},{"clip":clip,"tick":120000,"alpha":0.5,"additive":true}]);
    let mixed = c.call("sample_pose", json!({"layers":layers}));
    assert_eq!(mixed["pose"]["locals"][child.to_string()]["rotation"], 90.0);
    assert_eq!(mixed["revision"], 5);
    assert_eq!(
        c.invoke("render_preview", json!({"layers":layers}))["content"][1]["type"],
        "image"
    );
    c.rejected("sample_pose", json!({"layers":layers,"clip":clip}));
    let tracks = c.call("get_project", json!({"section":"tracks","clip":clip}));
    let track = &tracks["tracks"]["items"][0]["id"];
    let page = c.call(
        "get_project",
        json!({"section":"keys","track":track,"clip":clip,"limit":1,"offset":1}),
    );
    assert_eq!(page["keys"]["total"], 2);
    assert_eq!(page["keys"]["items"][0]["tick"], 120000);
    let vertices = c.call(
        "get_project",
        json!({"section":"vertices","attachment":attachment,"limit":1}),
    );
    assert_eq!(vertices["vertices"]["total"], 6);
    assert_eq!(vertices["vertices"]["items"].as_array().unwrap().len(), 1);
    let guard = json!({"document_id":doc,"expected_revision":5});
    c.rejected("close_project", guard.clone());
    let save = json!({"document_id":doc,"expected_revision":5,"path":"arm.rigproj"});
    assert_eq!(c.call("save_project", save.clone())["dirty"], false);
    c.rejected("save_project", save);
    c.call("close_project", guard);
    assert_eq!(
        c.call("open_project", json!({"path":"arm.rigproj"}))["revision"],
        5
    );
    assert_eq!(c.call("sample_pose", json!({"tick":60000})), pose);
    let export = c.call(
        "export_runtime",
        json!({"document_id":doc,"expected_revision":5,"path":"bundle"}),
    );
    assert_eq!(export["verified"], true);
    let runtime = luma_runtime::load_binary(&tmp.0.join("bundle")).unwrap();
    assert_eq!(
        pose["pose"],
        json!(runtime.rigs[0].sample(Some(clip), 60000, None).unwrap())
    );
}

#[test]
fn strict_protocol_paths_and_job_cancellation() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-06-18");
    c.write("{");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.write(&" ".repeat(2 * 1024 * 1024));
    assert_eq!(c.read()["error"]["code"], -32600);
    let info = c.call("create_project", json!({"demo":true}));
    let doc = &info["document_id"];
    #[cfg(unix)]
    std::os::unix::fs::symlink(tmp.0.join("missing"), tmp.0.join("escape.png")).unwrap();
    for path in [
        "../outside.png",
        "/absolute.png",
        "sub/child.png",
        "..\\out.png",
        ".hidden.png",
    ] {
        assert_eq!(
            c.rejected(
                "import_image",
                json!({"document_id":doc,"expected_revision":0,"path":path})
            )["code"],
            "PATH_OUTSIDE_WORKSPACE"
        )
    }
    #[cfg(unix)]
    assert_eq!(
        c.rejected(
            "import_image",
            json!({"document_id":doc,"expected_revision":0,"path":"escape.png"})
        )["code"],
        "PATH_OUTSIDE_WORKSPACE"
    );
    c.rejected("render_preview", json!({"size":1000000}));
    c.rejected("sample_pose", json!({"tick":-1}));
    c.rejected("get_project", json!({"arbitrary":true}));
    let job=c.call("export_images",json!({"document_id":doc,"expected_revision":0,"format":"png","frames":256,"size":512,"path":"cancelled"}));
    let job_id = json!({"job_id":job["job_id"]});
    c.call("job_cancel", job_id.clone());
    for _ in 0..200 {
        if c.call("job_get", job_id.clone())["state"] == "cancelled" {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(c.call("job_get", job_id)["state"], "cancelled");
    assert!(!tmp.0.join("cancelled").exists());
    let job=c.call("export_images",json!({"document_id":doc,"expected_revision":0,"format":"sheet","frames":4,"size":48,"supersample":2,"path":"ready"}));
    let job_id = json!({"job_id":job["job_id"]});
    for _ in 0..200 {
        if c.call("job_get", job_id.clone())["state"] != "running" {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(c.call("job_cancel", job_id)["state"], "completed");
    assert_eq!(
        image::open(tmp.0.join("ready/sheet.png")).unwrap().width(),
        96
    );
    let profile: Value =
        serde_json::from_slice(&fs::read(tmp.0.join("ready/profile.rigexport.json")).unwrap())
            .unwrap();
    assert_eq!(profile["supersample"], 2);
    let frames: Value =
        serde_json::from_slice(&fs::read(tmp.0.join("ready/frames.json")).unwrap()).unwrap();
    assert_eq!(frames["frames"].as_array().unwrap().len(), 4);
    assert_eq!(c.call("validate_project", json!({}))["revision"], 0);
}

#[test]
fn legacy_text_negotiation() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2024-11-05");
    let result = c.invoke("get_capabilities", json!({}));
    assert!(result.get("structuredContent").is_none());
    let body: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["ticks_per_second"], 120000)
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires permission to bind a private named Unix socket. Run explicitly on desktop"]
fn live_bridge_checks_the_current_editor_revision_and_history() {
    use luma_document::{Document, blank};
    let tmp = Scratch::new();
    let dir = tmp.0.join("live");
    let mut doc = Document::new(blank("Live"), 0).unwrap();
    let bridge = luma_automation::LiveSession::start(&dir).unwrap();
    assert!(luma_automation::LiveSession::start(&dir).is_err());
    let (tx, rx) = mpsc::channel();
    let (edited, ready) = mpsc::channel();
    let run = thread::spawn(move || {
        let mut c = Client::start(&dir, "--attach", "2025-11-25");
        c.rejected("list_workspace", json!({}));
        let info = c.call("get_project", json!({}));
        let doc = &info["document_id"];
        tx.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut batch = json!({"document_id":doc,"expected_revision":0,"commands":[
            {"type":"add_clip","rig":info["rigs"][0]["id"],"clip":{"id":ClipId::new(),"name":"From MCP","duration":200}}
        ]});
        assert_eq!(
            c.rejected("apply_commands", batch.clone())["code"],
            "REVISION_CONFLICT"
        );
        batch["expected_revision"] = json!(1);
        assert_eq!(c.call("apply_commands", batch)["revision"], 2);
        c.rejected("save_project", json!({}));
    });
    let end = std::time::Instant::now() + Duration::from_secs(15);
    let mut commits = 0;
    while !run.is_finished() {
        assert!(std::time::Instant::now() < end, "Live client timed out");
        if rx.try_recv().is_ok() {
            doc.apply(
                0,
                &[luma_document::Command::AddClip {
                    rig: doc.project().rigs[0].id,
                    clip: luma_core::Clip::new("From UI", 300),
                }],
                false,
            )
            .unwrap();
            edited.send(()).unwrap();
        }
        if bridge.poll(&mut doc) {
            commits += 1
        }
        thread::sleep(Duration::from_millis(2));
    }
    run.join().unwrap();
    assert_eq!(commits, 1);
    assert_eq!(doc.project().rigs[0].clips[1].name, "From MCP");
    doc.undo(2).unwrap();
    assert_eq!(doc.project().rigs[0].clips[0].name, "From UI");
    doc.undo(3).unwrap();
    assert!(doc.project().rigs[0].clips.is_empty());
}

#[test]
fn cli_applies_dry_run_without_writes_and_builds_verified_package() {
    let tmp = Scratch::new();
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    cli(&["new", "new.rigproj", "--name", "Check"]);
    let rig = cli(&["inspect", "new.rigproj", "--summary"])["rigs"][0]["id"].clone();
    let commands = json!([{"type":"add_clip","rig":rig,"clip":{"id":ClipId::new(),"name":"Clip","duration":120000}}]);
    fs::write(tmp.0.join("batch.json"), commands.to_string()).unwrap();
    let initial = fs::read(tmp.0.join("new.rigproj")).unwrap();
    cli(&["apply", "new.rigproj", "batch.json", "--dry-run"]);
    assert_eq!(initial, fs::read(tmp.0.join("new.rigproj")).unwrap());
    cli(&[
        "apply",
        "new.rigproj",
        "batch.json",
        "--overwrite",
        "--expected-revision",
        "0",
    ]);
    assert_eq!(cli(&["validate", "new.rigproj"])["revision"], 1);
    cli(&["demo", "fixture.rigproj"]);
    cli(&["render", "fixture.rigproj", "frame.png", "--size", "100"]);
    assert_eq!(image::open(tmp.0.join("frame.png")).unwrap().width(), 100);
    cli(&["export", "fixture.rigproj", "runtime"]);
    assert_eq!(cli(&["verify", "runtime"])["valid"], true);
}

#[test]
fn stale_headless_save_preserves_newer_file_and_backup() {
    let tmp = Scratch::new();
    let mut writer = Client::start_with(&tmp.0, "--workspace", "2025-11-25", true);
    let info = writer.call("create_project", json!({}));
    let doc = &info["document_id"];
    let rig = &info["rigs"][0]["id"];
    let path = "shared.rigproj";
    writer.call(
        "save_project",
        json!({"document_id":doc,"expected_revision":0,"path":path}),
    );
    let mut stale = Client::start_with(&tmp.0, "--workspace", "2025-11-25", true);
    stale.call("open_project", json!({"path":path}));
    for (client, name) in [(&mut writer, "Current"), (&mut stale, "Stale")] {
        client.call(
            "apply_commands",
            json!({"document_id":doc,"expected_revision":0,"commands":[
                {"type":"add_clip","rig":rig,"clip":{"id":ClipId::new(),"name":name,"duration":500}}
            ]}),
        );
    }
    let args = json!({"document_id":doc,"expected_revision":1,"overwrite":true,"path":path});
    writer.call("save_project", args.clone());
    assert_eq!(
        stale.rejected("save_project", args)["code"],
        "REVISION_CONFLICT"
    );
    let (saved, rev) = luma_io::load(&tmp.0.join(path)).unwrap();
    assert_eq!(rev, 1);
    assert_eq!(saved.rigs[0].clips[0].name, "Current");
    let (old, rev) = luma_io::load(&tmp.0.join(format!("{path}.bak"))).unwrap();
    assert_eq!(rev, 0);
    assert!(old.rigs[0].clips.is_empty());
}

#[test]
fn psd_import_preserves_local_registration_and_hidden_state() {
    fn block(to: &mut Vec<u8>, source: &[u8]) {
        to.extend((source.len() as u32).to_be_bytes());
        to.extend(source)
    }
    // One hidden 2x2 raster at (1,2) in a 10x10 canvas.
    let mut file = b"8BPS\0\x01".to_vec();
    file.extend([0; 6]);
    file.extend(3_u16.to_be_bytes());
    file.extend(10_u32.to_be_bytes());
    file.extend(10_u32.to_be_bytes());
    file.extend([0, 8, 0, 3]);
    file.extend([0; 8]);
    let mut record = 1_u16.to_be_bytes().to_vec();
    for bound in [2i32, 1, 4, 3] {
        record.extend(bound.to_be_bytes());
    }
    record.extend(3_u16.to_be_bytes());
    for channel in 0..3u16 {
        record.extend(channel.to_be_bytes());
        record.extend(6u32.to_be_bytes());
    }
    record.extend(b"8BIMmul ");
    record.extend([128, 0, 2, 0]);
    let mut extra = vec![0; 8];
    extra.extend(b"\x03Arm");
    block(&mut record, &extra);
    for value in [100, 120, 200] {
        record.extend([0, 0]);
        record.extend([value; 4]);
    }
    let mut layers = vec![];
    block(&mut layers, &record);
    layers.extend([0; 4]);
    block(&mut file, &layers);
    file.extend([0; 302]);
    let tmp = Scratch::new();
    fs::write(tmp.0.join("layer.psd"), file).unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let info = c.call("create_project", json!({}));
    let mut args = json!({"document_id":info["document_id"],"expected_revision":0,"path":"layer.psd","dry_run":true});
    let draft = c.call("import_layered_art", args.clone());
    assert_eq!(draft["layer_count"], 1);
    assert_eq!(draft["revision"], 0);
    args["dry_run"] = json!(false);
    let result = c.call("import_layered_art", args);
    assert_eq!(result["revision"], 1);
    let data = c.call("get_project", json!({"section":"project"}));
    let rig = &data["project"]["rigs"][0];
    assert_eq!(rig["slots"][0]["attachment"], Value::Null);
    assert_eq!(rig["slots"][0]["blend"], "multiply");
    assert_eq!(rig["attachments"][0]["transform"]["x"], -3.);
    assert_eq!(rig["attachments"][0]["transform"]["y"], 2.);
    let undone = c.call(
        "undo",
        json!({"document_id":info["document_id"],"expected_revision":1}),
    );
    assert_eq!(undone["assets"], 0);
    assert_eq!(undone["rigs"][0]["slots"], 0);
}

#[test]
fn reusable_motion_roundtrips_between_cli_and_mcp_on_a_fresh_rig() {
    let tmp = Scratch::new();
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    cli(&[
        "export-preset",
        "float.rigpreset.json",
        "--motion",
        "hover",
        "--duration",
        "120000",
        "--amplitude",
        "2",
    ]);
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let project = c.call("create_project", json!({}));
    let id = &project["document_id"];
    let root = &project["rigs"][0]["root"];
    let mut args = json!({"document_id":id,"expected_revision":0,"path":"float.rigpreset.json","name":"Float","dry_run":true});
    let draft = c.call("apply_motion_preset", args.clone());
    assert_eq!(draft["revision"], 0);
    assert_eq!(draft["draft"]["tracks"][0]["target"]["bone"], *root);
    args["dry_run"] = json!(false);
    let result = c.call("apply_motion_preset", args);
    assert_eq!(result["revision"], 1);
    let sample = c.call("sample_pose", json!({"tick":60000}));
    assert_eq!(sample["pose"]["locals"][root.as_str().unwrap()]["y"], 42.);
    let export = json!({"document_id":id,"expected_revision":1,"clip":result["clip"],"path":"float.rigclip"});
    c.call("export_clip", export.clone());
    assert_eq!(c.rejected("export_clip", export)["code"], "OUTPUT_EXISTS");
    c.call("save_motion_preset",json!({"document_id":id,"expected_revision":1,"motion":"hover","path":"smaller.rigpreset.json"}));
    c.rejected(
        "save_motion_preset",
        json!({"document_id":id,"expected_revision":1,"motion":"hover","path":"bad.json"}),
    );
    c.rejected(
        "import_clip",
        json!({"document_id":id,"expected_revision":1,"name":"Other","path":"../float.rigclip"}),
    );
    assert_eq!(c.call("validate_project", json!({}))["revision"], 1);
    cli(&["new", "target.rigproj"]);
    let imported = cli(&[
        "import",
        "target.rigproj",
        "float.rigclip",
        "--name",
        "Transfer",
        "--overwrite",
    ]);
    let new_root = &imported["project"]["rigs"][0]["bones"][0]["id"];
    assert_ne!(new_root, root);
    let sampled = cli(&["sample", "target.rigproj", "--ticks", "60000"]);
    assert_eq!(
        sampled["pose"]["locals"][new_root.as_str().unwrap()]["y"],
        42.
    );
    cli(&[
        "import",
        "target.rigproj",
        "smaller.rigpreset.json",
        "--name",
        "Smaller",
        "--overwrite",
    ]);
    cli(&["export-clip", "target.rigproj", "return.rigclip"]);
    let mut import =
        json!({"document_id":id,"expected_revision":1,"name":"Return","path":"return.rigclip"});
    let returned = c.call("import_clip", import.clone());
    assert_ne!(returned["clip"], result["clip"]);
    assert_eq!(returned["revision"], 2);
    import["expected_revision"] = json!(2);
    c.rejected("import_clip", import);
    assert_eq!(
        c.call("undo", json!({"document_id":id,"expected_revision":2}))["rigs"][0]["clips"],
        1
    );
    let large = vec![b'x'; luma_io::MAX_MOTION_BYTES + 1];
    let name = tmp.0.join("large.rigclip");
    assert!(luma_io::save_motion(&name, &large).is_err());
    assert!(!name.exists());
    fs::write(&name, large).unwrap();
    assert!(luma_io::read_motion(&name).is_err());
}

#[test]
fn pose_interchange_requires_a_guard_and_keeps_the_setup_pose() {
    let tmp = Scratch::new();
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    cli(&["new", "source.rigproj"]);
    cli(&["export-preset", "hover.rigpreset.json", "--motion", "hover"]);
    cli(&[
        "import",
        "source.rigproj",
        "hover.rigpreset.json",
        "--name",
        "Hover",
        "--overwrite",
    ]);
    cli(&[
        "export-pose",
        "source.rigproj",
        "apex.rigpose",
        "--ticks",
        "60000",
        "--dry-run",
    ]);
    assert!(!tmp.0.join("apex.rigpose").exists());
    cli(&[
        "export-pose",
        "source.rigproj",
        "apex.rigpose",
        "--ticks",
        "60000",
    ]);
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let info = c.call("create_project", json!({}));
    let root = info["rigs"][0]["root"].as_str().unwrap();
    let doc = &info["document_id"];
    c.call("apply_motion_preset",json!({"path":"hover.rigpreset.json","name":"Target","expected_revision":0,"document_id":doc}));
    let mut tx = json!({"path":"apex.rigpose","document_id":doc,"expected_revision":1,"tick":0,"dry_run":true});
    let draft = c.call("import_pose", tx.clone());
    assert_eq!(draft["revision"], 1);
    assert_eq!(draft["command_count"], 7);
    assert_eq!(
        c.call("sample_pose", json!({}))["pose"]["locals"][root]["y"],
        0.
    );
    tx["dry_run"] = json!(false);
    assert_eq!(c.call("import_pose", tx.clone())["revision"], 2);
    assert_eq!(c.rejected("import_pose", tx)["code"], "REVISION_CONFLICT");
    assert_eq!(
        c.call("sample_pose", json!({}))["pose"]["locals"][root]["y"],
        21.
    );
    assert_eq!(
        c.call("sample_pose", json!({"setup":true}))["pose"]["locals"][root]["y"],
        0.
    );
    let mut save = json!({"document_id":doc,"expected_revision":2,"path":"rest.rigpose","setup":true,"dry_run":true});
    c.call("export_pose", save.clone());
    assert!(!tmp.0.join("rest.rigpose").exists());
    save["dry_run"] = json!(false);
    c.call("export_pose", save.clone());
    assert_eq!(c.rejected("export_pose", save)["code"], "OUTPUT_EXISTS");
    c.call("undo", json!({"document_id":doc,"expected_revision":2}));
    assert_eq!(
        c.call("sample_pose", json!({}))["pose"]["locals"][root]["y"],
        0.
    );
    cli(&[
        "import",
        "source.rigproj",
        "rest.rigpose",
        "--ticks",
        "60000",
        "--dry-run",
    ]);
    let source = cli(&["inspect", "source.rigproj", "--summary"]);
    let root = source["rigs"][0]["root"].as_str().unwrap();
    assert_eq!(
        cli(&["sample", "source.rigproj", "--ticks", "60000"])["pose"]["locals"][root]["y"],
        21.
    );
    cli(&[
        "import",
        "source.rigproj",
        "rest.rigpose",
        "--ticks",
        "60000",
        "--expected-revision",
        "1",
        "--overwrite",
    ]);
    assert_eq!(
        cli(&["sample", "source.rigproj", "--ticks", "60000"])["pose"]["locals"][root]["y"],
        0.
    );
}

#[test]
fn profile_jobs_match_cli_and_use_the_original_workspace_only() {
    let tmp = Scratch::new();
    let mut client = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let doc = client.call("create_project", json!({"demo":true}))["document_id"].clone();
    let guard = json!({"document_id":doc,"expected_revision":0,"path":"source.rigproj"});
    client.call("save_project", guard);
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let profile=client.call("save_export_profile",json!({"document_id":doc,"expected_revision":0,"path":"anim.rigexport.json",
        "format":"apng","frames":5,"size":48,"include_last":true,"supersample":2,"background":"AABBCCFF"}))["profile"].clone();
    let read = client.call("read_export_profile", json!({"path":"anim.rigexport.json"}));
    assert_eq!(profile, read["profile"]);
    client.rejected(
        "read_export_profile",
        json!({"path":"../anim.rigexport.json"}),
    );
    client.rejected("export_with_profile",json!({"document_id":doc,"expected_revision":1,"path":"stale","profile":"anim.rigexport.json"}));
    let run = |client: &mut Client, name: &str, preset: &str| {
        let job = client.call(
            "export_with_profile",
            json!({"document_id":doc,"expected_revision":0,"path":name,"profile":preset}),
        );
        for _ in 0..200 {
            let status = client.call("job_get", json!({"job_id":job["job_id"]}));
            if status["state"] != "running" {
                assert_eq!(status["state"], "completed", "{status}");
                assert_eq!(status["rendered_frames"], job["frames"]);
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Profile job timeout");
    };
    run(&mut client, "agent", "anim.rigexport.json");
    cli(&[
        "export",
        "source.rigproj",
        "local",
        "--profile",
        "anim.rigexport.json",
    ]);
    for file in ["animation.png", "frames.json", "profile.rigexport.json"] {
        assert_eq!(
            fs::read(tmp.0.join("agent").join(file)).unwrap(),
            fs::read(tmp.0.join("local").join(file)).unwrap()
        );
    }
    cli(&[
        "profile",
        "bundle.rigexport.json",
        "--format",
        "runtime",
        "--page-size",
        "512",
        "--no-rotate",
    ]);
    run(&mut client, "bundle", "bundle.rigexport.json");
    cli(&["verify", "bundle"]);
    cli(&[
        "batch",
        "anim.rigexport.json",
        "series",
        "source.rigproj",
        "source.rigproj",
    ]);
    assert!(tmp.0.join("series/project-0001/animation.png").is_file());
    assert!(!tmp.0.join("stale").exists());
}

#[test]
fn skeleton_conversion_mcp_and_cli_use_explicit_new_documents() {
    let tmp = Scratch::new();
    let input = json!({"skeleton":{"spine":"3.8.24"},"bones":[{"name":"root"}],"slots":[{"name":"slot","bone":"root","attachment":"art"}],
        "skins":[{"name":"default","attachments":{"slot":{"art":{"width":12,"height":12}}}}]});
    fs::write(tmp.0.join("rig.json"), input.to_string()).unwrap();
    let mut client = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let dry = json!({"path":"rig.json","dry_run":true});
    client.rejected("import_skeleton_json", dry.clone());
    image::RgbaImage::from_pixel(12, 12, image::Rgba([57, 78, 121, 255]))
        .save(tmp.0.join("art.png"))
        .unwrap();
    let report = client.call("import_skeleton_json", dry)["conversion"].clone();
    let imported = client.call(
        "import_skeleton_json",
        json!({"path":"rig.json","dry_run":false}),
    );
    assert_eq!(imported["conversion"], report);
    assert_eq!(imported["assets"], 1);
    client.rejected(
        "import_skeleton_json",
        json!({"path":"rig.json","dry_run":false}),
    );
    assert!(!tmp.0.join("new.rigproj").exists());
    for flag in ["--dry-run", "--create"] {
        let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(["convert", "rig.json", "new.rigproj", flag])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["conversion"],
            report
        );
        assert_eq!(tmp.0.join("new.rigproj").exists(), flag == "--create");
    }
}

#[test]
fn atlas_texture_resolution_uses_named_regions_and_confined_sibling_pages() {
    let tmp = Scratch::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 55, 118, 255]))
        .save(tmp.0.join("page.png"))
        .unwrap();
    fs::write(
        tmp.0.join("parts.atlas"),
        "page.png\nsize: 4,4\nplate\nbounds: 1,0,2,3\noffsets: 1,1,4,5\n",
    )
    .unwrap();
    let source = json!({"skeleton":{"spine":"3.8.24"},"bones":[{"name":"origin"}],"slots":[{"name":"base","bone":"origin","attachment":"plate"}],
        "skins":[{"name":"default","attachments":{"base":{"plate":{"width":4,"height":5}}}}]});
    fs::write(tmp.0.join("actor.json"), source.to_string()).unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    for dry in [true, false] {
        let result = c.call(
            "unpack_atlas",
            json!({"path":"parts.atlas","dry_run":dry,"destination":"unpacked"}),
        );
        assert_eq!(result["atlas"]["regions"][0]["name"], "plate");
        assert_eq!(tmp.0.join("unpacked/region-0000.png").exists(), !dry);
    }
    let result = c.call(
        "import_skeleton_json",
        json!({"path":"actor.json","atlas":"parts.atlas","dry_run":false}),
    );
    assert_eq!(result["assets"], 1);
    for args in [
        vec![
            "convert",
            "actor.json",
            "actor.rigproj",
            "--atlas",
            "parts.atlas",
            "--create",
        ],
        vec!["unpack", "parts.atlas", "other", "--create"],
    ] {
        let status = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    assert_eq!(
        fs::read(tmp.0.join("unpacked/region-0000.png")).unwrap(),
        fs::read(tmp.0.join("other/region-0000.png")).unwrap()
    );
    let (p, _) = luma_io::load(&tmp.0.join("actor.rigproj")).unwrap();
    assert_eq!((p.assets[0].width, p.assets[0].height), (4, 5));
}

#[test]
fn preview_supersampling_preserves_camera_and_overlay_grid() {
    let tmp = Scratch::new();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([67, 161, 217, 255]))
        .save(tmp.0.join("tile.png"))
        .unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let schema = c.call("get_schema", json!({"tool":"render_preview"}));
    let option = &schema["tool"]["inputSchema"]["properties"]["supersample"];
    assert_eq!(option["enum"], json!([1, 2, 4]));
    assert_eq!(option["default"], 1);
    for name in ["render_contact_sheet", "apply_commands", "sample_pose"] {
        let schema = c.call("get_schema", json!({"tool":name}));
        assert!(
            schema["tool"]["inputSchema"]["properties"]
                .get("supersample")
                .is_none()
        );
    }
    let p = c.call("create_project", json!({"name":"Edges"}));
    c.call(
        "import_image",
        json!({"document_id":p["document_id"],"expected_revision":0,"path":"tile.png","bone":p["rigs"][0]["root"]}),
    );
    let mut args = json!({"setup":true,"size":32,"center_x":0.5,"center_y":0.25,"zoom":1.});
    let default = c.invoke("render_preview", args.clone());
    assert_eq!(default["isError"], false, "{default}");
    let decode = |r: &Value| {
        assert_eq!(r["isError"], false, "{r}");
        let bytes = STANDARD
            .decode(r["content"][1]["data"].as_str().unwrap())
            .unwrap();
        image::load_from_memory(&bytes).unwrap().into_rgba8()
    };
    for factor in [1, 2, 4] {
        args["supersample"] = json!(factor);
        let preview = c.invoke("render_preview", args.clone());
        let img = decode(&preview);
        assert_eq!(img.dimensions(), (32, 32));
        assert_eq!(
            preview["structuredContent"]["camera"],
            default["structuredContent"]["camera"]
        );
        if factor == 1 {
            assert_eq!(preview["content"][1]["data"], default["content"][1]["data"]);
        }
        // The half- and quarter-pixel offsets distinguish each sampling grid.
        assert_eq!(img.pixels().any(|p| p.0 == [67, 161, 217, 128]), factor > 1);
        assert_eq!(
            img.pixels().any(|p| p.0 == [67, 161, 217, 191]),
            factor == 4
        );

        let mut overlay = args.clone();
        overlay["overlays"] = json!(["bones"]);
        overlay["checker"] = json!(true);
        let grid = decode(&c.invoke("render_preview", overlay));
        assert_eq!(grid.get_pixel(11, 0).0, [180, 180, 180, 255]);
        assert_eq!(grid.get_pixel(12, 0).0, [120, 120, 120, 255]);
        assert_eq!(grid.get_pixel(16, 16).0, [255, 226, 67, 255]);
        assert_eq!(
            grid.pixels().filter(|p| p.0 == [255, 226, 67, 255]).count(),
            25
        );
    }
    for invalid in [json!(0), json!(3), json!(5), json!(2.5), json!("2")] {
        c.rejected("render_preview", json!({"supersample":invalid}));
    }
}

#[test]
fn preview_resources_are_revision_bound_session_scoped_and_bounded() {
    let tmp = Scratch::new();
    let mut client = Client::start(&tmp.0, "--workspace", "2025-11-25");
    assert_eq!(client.call("get_status", json!({}))["active"], false);
    let schema = client.call("get_schema", json!({"tool":"render_preview"}));
    assert!(schema["tool"]["outputSchema"]["properties"]["artifact"].is_object());
    let prompts = client.rpc("prompts/list", json!({}));
    for prompt in prompts["prompts"].as_array().unwrap() {
        assert!(client.rpc("prompts/get",json!({"name":prompt["name"]}))["messages"][0]["content"]["text"].is_string());
    }
    let p = client.call("create_project", json!({"demo":true}));
    let clean = client.invoke(
        "render_preview",
        json!({"size":64,"tick":0,"background":"103040ff","center_x":0.,"center_y":0.,"zoom":0.2}),
    );
    let rendered=client.invoke("render_preview",json!({"size":64,"tick":0,"background":"103040ff","center_x":0.,"center_y":0.,"zoom":0.2,
        "overlays":["bones","mesh","weights","clips","constraints","events"],"weight_bone":p["rigs"][0]["root"]}));
    let data = &rendered["structuredContent"];
    let id = &data["artifact"]["artifact_id"];
    assert_eq!(rendered["isError"], false, "{rendered}");
    assert_eq!(data["camera"]["zoom"], 0.2);
    assert_ne!(clean["content"][1]["data"], rendered["content"][1]["data"]);
    let bytes = STANDARD
        .decode(rendered["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(data["artifact"]["sha256"], luma_runtime::digest(&bytes));
    assert_eq!(data["artifact"]["size"], bytes.len());
    let fetched = client.invoke("get_frame_artifact", json!({"artifact_id":id}));
    assert_eq!(
        rendered["content"][1]["data"],
        fetched["content"][1]["data"]
    );
    let meta = client.invoke(
        "get_frame_artifact",
        json!({"artifact_id":id,"metadata_only":true}),
    );
    assert_eq!(meta["content"].as_array().unwrap().len(), 1);
    let resource = client.rpc("resources/read", json!({"uri":data["artifact"]["uri"]}));
    assert_eq!(
        resource["contents"][0]["blob"],
        rendered["content"][1]["data"]
    );
    let list = client.rpc("resources/list", json!({}));
    let images = list["resources"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["mimeType"] == "image/png");
    assert_eq!(images.count(), 2);
    let diagnostics = client.rpc("resources/read", json!({"uri":list["resources"][1]["uri"]}));
    let report: Value =
        serde_json::from_str(diagnostics["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["valid"], true);
    assert!(report["weights"]["meshes"].is_number());
    for args in [
        json!({"overlays":["oops"]}),
        json!({"checker":true,"background":"00000000"}),
        json!({"center_x":1.}),
        json!({"weight_bone":p["rigs"][0]["root"]}),
    ] {
        client.rejected("render_preview", args);
    }
    for _ in 0..8 {
        client.call("render_preview", json!({"size":24}));
    }
    assert_eq!(
        client.rejected("get_frame_artifact", json!({"artifact_id":id}))["code"],
        "ARTIFACT_UNAVAILABLE"
    );
    let fresh = client.call("render_preview", json!({"size":16}));
    client.call(
        "close_project",
        json!({"document_id":p["document_id"],"expected_revision":0,"discard":true}),
    );
    client.call("create_project", json!({"demo":true}));
    client.rejected(
        "get_frame_artifact",
        json!({"artifact_id":fresh["artifact"]["artifact_id"]}),
    );
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 0);
}

#[test]
fn motion_draft_preview_guard_metrics_and_reusable_gait_options() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({"demo":true}));
    let rig = &p["rigs"][0]["id"];
    let doc = &p["document_id"];
    let recipes = c.call("list_recipes", json!({"rig":rig}));
    let recipes = recipes["recipes"].as_array().unwrap();
    assert_eq!(recipes.len(), luma_document::Motion::ALL.len());
    assert!(
        recipes
            .iter()
            .any(|r| r["motion"] == "walk" && r["roles_ready"] == true)
    );
    assert!(
        recipes
            .iter()
            .any(|r| r["motion"] == "trot" && r["roles_ready"] == false)
    );
    let options = json!({"root_motion":true,"stride":32.,"samples":16,"blink":true});
    let draft = c.call(
        "draft_motion",
        json!({"motion":"walk","name":"Baked","options":options,"preview":true}),
    );
    let id = &draft["clip"];
    assert_eq!(draft["artifact"]["provisional"], true);
    assert_eq!(draft["command"]["type"], "add_clip");
    assert_eq!(draft["metrics"]["root_delta"][0], 32.);
    assert!(draft["metrics"]["max_slip"].is_number());
    assert_eq!(c.call("get_status", json!({}))["revision"], 0);
    c.rejected("get_motion_metrics", json!({"clip":id}));
    c.rejected(
        "draft_motion",
        json!({"motion":"walk","name":"Bad","options":{"stride":99.,"samples":9}}),
    );
    c.rejected(
        "draft_motion",
        json!({"motion":"walk","name":"Bad","options":{"unknown":false}}),
    );
    c.call("save_motion_preset",json!({"document_id":doc,"expected_revision":0,"motion":"walk","options":options,"path":"gait.rigpreset.json"}));
    let restored=c.call("apply_motion_preset",json!({"document_id":doc,"expected_revision":0,"path":"gait.rigpreset.json","name":"Restored","dry_run":true}));
    assert_eq!(
        restored["draft"]["tracks"].as_array().unwrap().len(),
        draft["command"]["clip"]["tracks"].as_array().unwrap().len()
    );
    c.call(
        "apply_commands",
        json!({"document_id":doc,"expected_revision":0,"commands":[draft["command"]]}),
    );
    let review = c.call(
        "get_motion_metrics",
        json!({"clip":id,"looping":true,"samples":9}),
    );
    assert_eq!(review["samples"].as_array().unwrap().len(), 9);
    assert_eq!(review["root_delta"][0], 32.);
    assert_eq!(review["path_pixels"], 32.);
    assert_eq!(review["max_pixels_per_second"], 32.);
    assert_eq!(review["seam"]["local_degrees"], 0.);
    let image = c.call(
        "render_contact_sheet",
        json!({"clip":id,"ticks":[120000,0,90000],"overlays":["events"],"size":64,"checker":true}),
    );
    assert_eq!(image["ticks"], json!([120000, 0, 90000]));
    assert_eq!(image["columns"], 2);
    assert!(
        image["sample_events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["index"] == 2)
    );
    c.rejected(
        "render_contact_sheet",
        json!({"clip":id,"ticks":[1],"frames":3}),
    );
    c.rejected("render_contact_sheet", json!({"clip":id,"ticks":[120001]}));
    c.rejected(
        "get_motion_metrics",
        json!({"clip":id,"start_tick":80000,"end_tick":79999}),
    );
    let before = c.call(
        "get_frame_artifact",
        json!({"artifact_id":draft["artifact"]["artifact_id"],"metadata_only":true}),
    );
    assert_eq!(before["active_revision"], 1);
    assert_eq!(before["revision"], 0);
    c.call("undo", json!({"document_id":doc,"expected_revision":1}));
    c.rejected("get_motion_metrics", json!({"clip":id}));
}

#[test]
fn history_loop_diagnostics_and_thumbnail_are_read_only() {
    let tmp = Scratch::new();
    image::RgbaImage::from_pixel(64, 32, image::Rgba([14, 32, 99, 255]))
        .save(tmp.0.join("shape.png"))
        .unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({"name":"Study"}));
    let doc = &p["document_id"];
    let rig = &p["rigs"][0]["id"];
    let root = &p["rigs"][0]["root"];
    let report = c.call("validate_project", json!({}));
    assert_eq!(report["valid"], true);
    assert_eq!(report["diagnostics"][0]["code"], "NO_CLIP");
    assert_eq!(report["diagnostics"][0]["entity"], *rig);
    let clip = ClipId::new();
    let arm = BoneId::new();
    let commands = json!([
        {"type":"add_bone","rig":rig,"bone":{"id":arm,"name":"Lever","parent":root,"length":10.}},
        {"type":"add_clip","rig":rig,"clip":{"id":clip,"name":"Lean","duration":120000}},
        {"type":"set_key","rig":rig,"bone":arm,"clip":clip,"channel":"rotation","tick":0,"value":0.},
        {"type":"set_key","rig":rig,"bone":arm,"clip":clip,"channel":"rotation","tick":120000,"value":90.}
    ]);
    let dry = c.call(
        "apply_commands",
        json!({"document_id":doc,"expected_revision":0,"commands":commands,"dry_run":true,
        "preview":true,"overlays":["bones"],"clip":clip,"tick":30000}),
    );
    assert_eq!(dry["artifact"]["tick"], 30000);
    assert_eq!(dry["artifact"]["provisional"], true);
    assert_eq!(c.call("get_history", json!({}))["undo_total"], 0);
    c.call(
        "apply_commands",
        json!({"document_id":doc,"expected_revision":0,"commands":commands}),
    );
    let m = c.call("get_motion_metrics", json!({"clip":clip,"looping":true}));
    assert_eq!(m["seam"]["local_degrees"], 90.);
    assert_eq!(m["seam"]["worst_bone"], json!(arm));
    assert_eq!(m["diagnostics"][0]["code"], "LOOP_DISCONTINUITY");
    let grid = c.call(
        "render_contact_sheet",
        json!({"clip":clip,"keyframes":true,"overlays":["bones"]}),
    );
    assert_eq!(grid["ticks"], json!([0, 120000]));
    let imp = c.call(
        "import_image",
        json!({"document_id":doc,"expected_revision":1,"path":"shape.png","bone":arm}),
    );
    let asset =
        c.call("get_project", json!({"section":"assets"}))["assets_page"]["items"][0]["id"].clone();
    let thumb = c.invoke("get_asset_thumbnail", json!({"asset":asset,"size":16}));
    assert_eq!(
        thumb["structuredContent"]["attachments"][0]["attachment"],
        imp["import"]["attachment"]
    );
    let pixels = image::load_from_memory(
        &STANDARD
            .decode(thumb["content"][1]["data"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap()
    .into_rgba8();
    assert_eq!(pixels.dimensions(), (16, 8));
    assert_eq!(pixels.get_pixel(0, 0).0, [14, 32, 99, 255]);
    let history = c.call("get_history", json!({"limit":1}));
    assert_eq!(history["undo_total"], 2);
    assert_eq!(history["undo"].as_array().unwrap().len(), 1);
    assert_eq!(history["revision"], 2);
    c.call("undo", json!({"document_id":doc,"expected_revision":2}));
    assert_eq!(c.call("get_history", json!({}))["redo_total"], 1);
    c.rejected("get_asset_thumbnail", json!({"asset":asset}));
}

#[test]
fn video_audio_flag_is_opt_in_and_rejected_for_static_output() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({"demo":true}));
    let doc = &p["document_id"];
    c.rejected(
        "save_export_profile",
        json!({"document_id":doc,"expected_revision":0,
        "path":"bad.rigexport.json","format":"png","audio":true}),
    );
    assert!(!tmp.0.join("bad.rigexport.json").exists());
    let mov = c.call(
        "save_export_profile",
        json!({"document_id":doc,"expected_revision":0,
        "path":"good.rigexport.json","format":"mov","audio":true}),
    );
    assert_eq!(mov["profile"]["audio"], true);
    let out = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
        .current_dir(&tmp.0)
        .args([
            "profile",
            "audio.rigexport.json",
            "--format",
            "avi",
            "--audio",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let read = c.call(
        "read_export_profile",
        json!({"path":"audio.rigexport.json"}),
    );
    assert_eq!(read["profile"]["audio"], true);
    assert_eq!(read["profile"]["media"], "avi");
    let runtime = Command::new(env!("CARGO_BIN_EXE_luma-cli"))
        .current_dir(&tmp.0)
        .args([
            "profile",
            "sound.rigexport.json",
            "--format",
            "runtime",
            "--audio",
        ])
        .output()
        .unwrap();
    assert!(
        runtime.status.success(),
        "{}",
        String::from_utf8_lossy(&runtime.stderr)
    );
    let read = c.call(
        "read_export_profile",
        json!({"path":"sound.rigexport.json"}),
    );
    assert_eq!(read["profile"]["audio"], true);
    assert!(read["profile"]["media"].is_null());
    let event = json!({"id":Uuid::new_v4(),"tick":0,"name":"hit","audio":{"sha256":"a".repeat(64),"frames":12,"gain":1.0,"balance":0.0}});
    let command = json!({"type":"add_clip","rig":p["rigs"][0]["id"],"clip":{"id":ClipId::new(),"name":"Empty audio","duration":500,"events":[event]}});
    let rejection = c.rejected(
        "apply_commands",
        json!({"document_id":doc,"expected_revision":0,"commands":[command]}),
    );
    assert!(rejection["message"].as_str().unwrap().contains("audio"));
    assert_eq!(c.call("get_status", json!({}))["revision"], 0);
}

#[test]
fn headless_audio_uses_workspace_paths_and_revision_guards() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let caps = c.call("get_capabilities", json!({}));
    assert_eq!(caps["audio_import"], json!(["wav", "mp3", "ogg"]));
    let tools = c.rpc("tools/list", json!({}));
    let schema = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "import_audio")
        .unwrap();
    assert!(
        schema["inputSchema"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("dry_run"))
    );
    let p = c.call("create_project", json!({"demo":true}));
    let args = json!({"document_id":p["document_id"],"expected_revision":0,"path":"bad.wav","dry_run":false,"name":"hit","tick":0});
    fs::write(tmp.0.join("bad.wav"), b"invalid").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("bad.wav", tmp.0.join("link.wav")).unwrap();
    fs::File::create(tmp.0.join("large.mp3"))
        .unwrap()
        .set_len(luma_io::audio::MAX_INPUT_BYTES as u64 + 1)
        .unwrap();
    for (key, val) in [
        ("path", json!("../hit.wav")),
        ("path", json!("link.wav")),
        ("path", json!("bad.wav")),
        ("path", json!("large.mp3")),
        ("path", json!("hit.flac")),
        ("tick", json!(i64::MAX)),
        ("gain", json!(4.1)),
        ("balance", json!(-1.1)),
        ("event", json!(Uuid::new_v4())),
    ] {
        let mut invalid = args.clone();
        invalid[key] = val;
        c.rejected("import_audio", invalid);
    }
    let mut stale = args;
    stale["expected_revision"] = json!(1);
    assert_eq!(
        c.rejected("import_audio", stale)["code"],
        "REVISION_CONFLICT"
    );
    assert_eq!(c.call("get_project", json!({}))["revision"], 0);
}

#[test]
fn audio_draft_relink_undo_and_project_round_trip() {
    if !Path::new("/usr/bin/ffmpeg").is_file() {
        return;
    }
    let tmp = Scratch::new();
    let mut wav = impulse();
    fs::write(tmp.0.join("hit.WAV"), &wav).unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({"demo":true}));
    let doc = &p["document_id"];
    let inspect = json!({"section":"events"});
    let original = c.call("get_project", inspect.clone());
    let mut args = json!({"document_id":doc,"expected_revision":0,"path":"hit.WAV","dry_run":true,"name":"hit","tick":5,"gain":0.5,"balance":-0.25});
    let draft = c.call("import_audio", args.clone());
    assert_eq!(draft["revision"], 0);
    let audio = &draft["event"]["audio"];
    assert_eq!(audio["sha256"], luma_runtime::digest(&wav[44..]));
    assert_eq!(audio["frames"], 480);
    assert!(audio.get("pcm").is_none() && audio.get("peaks").is_none());
    assert_eq!(c.call("get_project", inspect.clone()), original);
    args["dry_run"] = json!(false);
    let created = c.call("import_audio", args);
    assert_eq!(created["revision"], 1);
    let id = &created["event"]["id"];
    wav[45] = 32;
    fs::write(tmp.0.join("hit.WAV"), &wav).unwrap();
    let linked = c.call("import_audio",json!({"document_id":doc,"expected_revision":1,"path":"hit.WAV","event":id,"dry_run":false}));
    assert_eq!(linked["revision"], 2);
    let event = &linked["event"];
    assert_eq!(event["id"], *id);
    assert_eq!(event["tick"], 5);
    assert_eq!(event["name"], "hit");
    assert_eq!(event["audio"]["gain"], 0.5);
    assert_eq!(event["audio"]["balance"], -0.25);
    assert_eq!(event["audio"]["sha256"], luma_runtime::digest(&wav[44..]));
    c.call("undo", json!({"document_id":doc,"expected_revision":2}));
    assert!(
        c.call("get_project", inspect.clone())["events"]["items"]
            .as_array()
            .unwrap()
            .contains(&created["event"])
    );
    c.call("redo", json!({"document_id":doc,"expected_revision":3}));
    fs::remove_file(tmp.0.join("hit.WAV")).unwrap();
    c.call(
        "save_project",
        json!({"document_id":doc,"expected_revision":4,"path":"audio.rigproj"}),
    );
    c.call(
        "close_project",
        json!({"document_id":doc,"expected_revision":4}),
    );
    c.call("open_project", json!({"path":"audio.rigproj"}));
    assert!(
        c.call("get_project", inspect)["events"]["items"]
            .as_array()
            .unwrap()
            .contains(event)
    );
    let (project, _) = luma_io::load(&tmp.0.join("audio.rigproj")).unwrap();
    let cue = project.rigs[0].clips[0]
        .events
        .iter()
        .find(|e| json!(e.id) == *id)
        .unwrap()
        .audio
        .as_ref()
        .unwrap();
    assert_eq!(cue.pcm.as_slice(), &wav[44..]);
}

fn impulse() -> Vec<u8> {
    // 480 stereo frames containing one isolated impulse.
    let mut wav = b"RIFF\xa4\x07\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\x00\xee\x02\0\x04\0\x10\0data\x80\x07\0\0".to_vec();
    wav.resize(44 + 480 * 4, 0);
    wav[45] = 64;
    wav
}

#[test]
fn cli_import_audio_create_replace_and_preview_are_guarded() {
    if !Path::new("/usr/bin/ffmpeg").is_file() {
        return;
    }
    let tmp = Scratch::new();
    let path = tmp.0.join("source.rigproj");
    luma_io::save(&path, &luma_document::demo(), 0, false).unwrap();
    let original = fs::read(&path).unwrap();
    fs::write(tmp.0.join("hit.wav"), impulse()).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_luma-cli"))
            .current_dir(&tmp.0)
            .args(["import", "source.rigproj", "hit.wav"])
            .args(args)
            .output()
            .unwrap()
    };
    for (extra, ok) in [
        (
            vec![
                "--name",
                "Hit",
                "--ticks",
                "1",
                "--gain",
                "NaN",
                "--overwrite",
            ],
            false,
        ),
        (
            vec![
                "--name",
                "Hit",
                "--ticks",
                "1",
                "--expected-revision",
                "1",
                "--overwrite",
            ],
            false,
        ),
        (
            vec![
                "--name",
                "Hit",
                "--ticks",
                "1",
                "--gain",
                "0.3",
                "--dry-run",
            ],
            true,
        ),
    ] {
        assert_eq!(run(&extra).status.success(), ok);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    assert!(
        run(&[
            "--name",
            "Hit",
            "--ticks",
            "1",
            "--gain",
            "0.3",
            "--overwrite"
        ])
        .status
        .success()
    );
    let (p, rev) = luma_io::load(&path).unwrap();
    assert_eq!(rev, 1);
    let e = p.rigs[0].clips[0]
        .events
        .iter()
        .find(|e| e.name == "Hit")
        .unwrap();
    assert_eq!(e.tick, 1);
    let mut data = impulse();
    data[45] = 17;
    fs::write(tmp.0.join("hit.wav"), &data).unwrap();
    assert!(
        run(&[
            "--event",
            &e.id.to_string(),
            "--expected-revision",
            "1",
            "--balance",
            "-0.75",
            "--overwrite"
        ])
        .status
        .success()
    );
    let (after, rev) = luma_io::load(&path).unwrap();
    assert_eq!(rev, 2);
    let updated = after.rigs[0].clips[0]
        .events
        .iter()
        .find(|v| v.id == e.id)
        .unwrap();
    assert_eq!(updated.tick, 1);
    let cue = updated.audio.as_ref().unwrap();
    assert_eq!((cue.gain, cue.balance), (0.3, -0.75));
    assert_eq!(cue.pcm.as_slice(), &data[44..]);
    assert_eq!(
        luma_io::load(&path.with_extension("rigproj.bak"))
            .unwrap()
            .0,
        p
    );
}

#[test]
fn artist_tools_build_bind_and_animate_by_name_then_render_a_saved_project() {
    let tmp = Scratch::new();
    image::RgbaImage::from_pixel(32, 8, image::Rgba([222, 112, 53, 255]))
        .save(tmp.0.join("arm.png"))
        .unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let guide = c.rpc("resources/list", json!({}));
    assert_eq!(guide["resources"][0]["uri"], "luma://guide/animation");
    let guide = c.rpc("resources/read", json!({"uri":"luma://guide/animation"}));
    assert!(
        guide["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("draft_animation")
    );
    let p = c.call("create_project", json!({"name":"Arm study"}));
    let doc = &p["document_id"];
    c.call(
        "import_image",
        json!({"document_id":doc,"expected_revision":0,"path":"arm.png"}),
    );
    let ctx = c.call("get_animation_context", json!({}));
    assert_eq!(ctx["bones"][0]["role"], "root");
    let mut rig = ctx["guard"].clone();
    rig["bones"] = json!([{"name":"Arm","parent":"role:root","x":-16,"length":32,"role":"arm"},{"name":"Tip","parent":"Arm","x":32,"length":4}]);
    rig["bindings"] = json!([{"slot":ctx["slots"][0]["name"],"bone":"Arm","grid":[2,1],"influences":["role:arm"]}]);
    let draft = c.call("draft_rig", rig);
    assert_eq!(draft["artifact"]["provisional"], true);
    assert_eq!(draft["validation"]["weights"]["weighted_vertices"], 6);
    assert_eq!(
        c.call("get_animation_context", json!({}))["totals"]["bones"],
        1
    );
    let committed = c.call("commit_draft", draft["commit"].clone());
    assert_eq!(committed["revision"], 2);
    assert_eq!(c.call("commit_draft", draft["commit"].clone()), committed);
    let ctx = c.call("get_animation_context", json!({"limit":2,"offset":1}));
    assert_eq!(ctx["bones"][0]["id"], draft["changes"]["bones"][0]["id"]);
    assert_eq!(ctx["bones"][1]["parent"], "Arm");
    assert_eq!(ctx["bones"][1]["origin"], json!([16.0, 0.0]));
    let initial = c.call("sample_pose", json!({"setup":true}));
    assert_eq!(
        initial["pose"]["draws"][0]["vertices"][0],
        json!([-16.0, 4.0])
    );
    let draft=c.call("draft_animation",json!({"name":"Swing","fps":24,"duration":24,"probe":"Tip","times":[0,6,12,18,24],"looping":true,
        "keys":[{"bone":"Arm","at":0,"rotation":0,"ease":"smooth"},{"bone":"role:arm","at":12,"rotation":90,"bezier":[0.42,0,0.58,1]},{"bone":"Arm","at":24,"rotation":0}],
        "events":[{"at":12,"name":"peak"}],"size":64}));
    assert_eq!(draft["ticks"], json!([0, 30000, 60000, 90000, 120000]));
    assert_eq!(draft["samples"][2]["origin"][1], 32.);
    assert_eq!(draft["metrics"]["seam"]["local_degrees"], 0.);
    assert_eq!(draft["sample_events"][0]["events"][0]["name"], "peak");
    assert_eq!(draft["validation"]["valid"], true);
    assert_eq!(c.call("get_history", json!({}))["undo_total"], 2);
    let accepted = c.call("commit_draft", draft["commit"].clone());
    assert_eq!(accepted["revision"], 3);
    let review = json!({"clip":"Swing","probe":"Tip","times":[0,0.25,0.5,0.75,1],"size":64});
    let rendered = c.call("review_animation", review.clone());
    assert_eq!(rendered["artifact"]["sha256"], draft["artifact"]["sha256"]);
    assert_eq!(rendered["artifact"]["provisional"], false);
    assert_eq!(c.call("undo", accepted["undo"].clone())["revision"], 4);
    assert_eq!(
        c.rejected("review_animation", review.clone())["code"],
        "ENTITY_NOT_FOUND"
    );
    c.call("redo", json!({"document_id":doc,"expected_revision":4}));
    c.call(
        "save_project",
        json!({"document_id":doc,"expected_revision":5,"path":"study.rigproj"}),
    );
    c.call(
        "close_project",
        json!({"document_id":doc,"expected_revision":5}),
    );
    c.call("open_project", json!({"path":"study.rigproj"}));
    assert_eq!(
        c.call("review_animation", review)["artifact"]["sha256"],
        rendered["artifact"]["sha256"]
    );
    let job=c.call("export_images",json!({"document_id":doc,"expected_revision":5,"clip":accepted["clip"],"path":"swing","size":64,"frames":4,"format":"sheet"}));
    for _ in 0..200 {
        let status = c.call("job_get", json!({"job_id":job["job_id"]}));
        if status["state"] != "running" {
            assert_eq!(status["state"], "completed", "{status}");
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let mut sheet = image::open(tmp.0.join("swing/sheet.png")).unwrap();
    assert_eq!((sheet.width(), sheet.height()), (128, 128));
    assert_ne!(sheet.crop(0, 0, 64, 64), sheet.crop(0, 64, 64, 64));
}

#[test]
fn named_animation_drafts_are_bounded_revision_checked_and_repairable() {
    let tmp = Scratch::new();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let p = c.call("create_project", json!({"demo":true}));
    let ctx = c.call("get_animation_context", json!({}));
    assert!(
        ctx["ready_recipes"]
            .as_array()
            .unwrap()
            .contains(&json!("walk"))
    );
    for (key, value, expected) in [
        (
            "keys",
            json!([{"bone":"role:missing","rotation":0,"at":0}]),
            "ENTITY_NOT_FOUND",
        ),
        (
            "keys",
            json!([{"bone":"role:root","rotation":0,"at":0},{"bone":"role:root","rotation":1,"at":0.0000001}]),
            "INVALID_TIME",
        ),
        (
            "keys",
            json!([{"bone":"role:root","rotation":0,"at":0,"raw":true}]),
            "INVALID_ARGUMENT",
        ),
        ("unit", json!("frames"), "INVALID_TIME"),
        ("times", json!([0, 1.2]), "INVALID_TIME"),
    ] {
        let mut args =
            json!({"name":"Bad","duration":1,"keys":[{"bone":"role:root","rotation":0,"at":0}]});
        args[key] = value;
        let failure = c.rejected("draft_animation", args);
        assert_eq!(failure["code"], expected, "{failure}");
        assert!(failure["next_step"].is_string());
    }
    assert_eq!(c.call("get_status", json!({}))["revision"], 0);
    let first = c.call(
        "draft_motion",
        json!({"motion":"walk","name":"Existing recipe"}),
    );
    let d = c.call(
        "draft_animation",
        json!({"name":"Test","duration":1,"motion":"walk","options":{"samples":16},"preview":false,
        "keys":[{"bone":"role:root","at":0.5,"x":6.0,"ease":"ease_out"}],
        "slot_keys":[{"slot":ctx["slots"][0]["name"],"at":0.25,"color":[1,1,1,0.5],"visible":true}],
        "mix_keys":[{"constraint":ctx["constraints"][0]["name"],"at":0.5,"mix":0.25}]}),
    );
    assert_eq!(d["changes"]["explicit_keys"], 4);
    assert!(d["changes"]["recipe_metrics"]["max_slip"].is_number());
    let accepted = c.call("commit_draft", d["commit"].clone());
    let stale = c.rejected("commit_draft", first["commit"].clone());
    assert_eq!(stale["code"], "REVISION_CONFLICT");
    assert_eq!(stale["revision"], 1);
    assert_eq!(stale["document_id"], p["document_id"]);
    let mut forged = first["commit"].clone();
    forged["expected_revision"] = json!(1);
    assert_eq!(
        c.rejected("commit_draft", forged)["code"],
        "REVISION_CONFLICT"
    );
    let fix=c.call("draft_animation",json!({"name":"Test","edit":true,"keys":[{"bone":"role:root","at":0.5,"x":10}],"preview":false}));
    assert_eq!(fix["clip"], accepted["clip"]);
    assert_eq!(fix["changes"]["updated_existing_keys"], 1);
    c.call("commit_draft", fix["commit"].clone());
    let copy = c.call(
        "draft_animation",
        json!({"name":"Copy","source":"Test","preview":false}),
    );
    assert_eq!(copy["key_count"], fix["key_count"]);
    for i in 0..8 {
        c.call("draft_animation",json!({"name":format!("Test {i}"),"duration":1,"events":[{"at":0.1,"name":"Cue"}],"preview":false}));
    }
    assert_eq!(
        c.rejected("commit_draft", copy["commit"].clone())["code"],
        "DRAFT_UNAVAILABLE"
    );
    assert_eq!(c.call("get_status", json!({}))["revision"], 2);
}

#[test]
fn audit_is_operator_enabled_private_and_redacts_untrusted_values() {
    let root = Scratch::new();
    let logs = Scratch::new();
    let mut plain = Client::start(&root.0, "--workspace", "2025-11-25");
    assert_eq!(
        plain.call("get_capabilities", json!({}))["audit_enabled"],
        false
    );
    drop(plain);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    let mut c =
        Client::start_configured(&root.0, "--workspace", "2025-11-25", false, Some(&logs.0));
    assert_eq!(c.call("get_capabilities", json!({}))["audit_enabled"], true);
    let p = c.call("create_project", json!({"name":"PrivateName"}));
    let cmd = json!({"type":"add_clip","rig":p["rigs"][0]["id"],"clip":{"id":ClipId::new(),"name":"PrivateClip","duration":120000}});
    let args = json!({"document_id":p["document_id"],"expected_revision":0,"commands":[cmd]});
    c.call("apply_commands", args.clone());
    c.rejected("apply_commands", args);
    c.rejected("PrivateTool", json!({"secret":"PrivateToken"}));
    c.call("render_preview", json!({"size":64}));
    c.call(
        "save_project",
        json!({"document_id":p["document_id"],"expected_revision":1,"path":"PrivateFile.rigproj"}),
    );
    c.write(r#"{"jsonrpc":"2.0","method":"PrivateRPC","id":"PrivateId"}"#);
    assert_eq!(c.read()["error"]["code"], -32601);
    drop(c);
    let entries = fs::read_dir(&logs.0)
        .unwrap()
        .map(|d| d.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            entries[0].metadata().unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let log = fs::read_to_string(&entries[0]).unwrap();
    for forbidden in [
        "Private",
        "iVBOR",
        "project_id_secret",
        "/tmp/",
        "access_token",
        r#"commands":[{"#,
    ] {
        assert!(!log.contains(forbidden), "{log}");
    }
    let records = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    for (index, row) in records.iter().enumerate() {
        assert_eq!(row["sequence"], index + 1);
        assert_eq!(row["actor"], "headless");
        assert_eq!(row["session"], records[0]["session"]);
        assert!(row["unix_ms"].is_number());
    }
    let edit = records
        .iter()
        .find(|v| v["tool"] == "apply_commands" && v["success"] == true)
        .unwrap();
    assert_eq!(edit["commands"], json!(["add_clip"]));
    assert_eq!(edit["document_id"], p["document_id"]);
    assert_eq!(edit["revision"], 1);
    assert_eq!(edit["expected_revision"], 0);
    assert!(
        edit["entity_ids"]
            .as_array()
            .unwrap()
            .contains(&cmd["clip"]["id"])
    );
    assert!(
        records
            .iter()
            .any(|v| v["success"] == false && v["code"] == "REVISION_CONFLICT")
    );
    let save = records
        .iter()
        .find(|v| v["tool"] == "save_project")
        .unwrap();
    assert_eq!(
        save["path_sha256"],
        luma_runtime::digest(b"PrivateFile.rigproj")
    );
    let refused = Command::new(env!("CARGO_BIN_EXE_luma-mcp"))
        .arg("--workspace")
        .arg(&root.0)
        .arg("--audit-dir")
        .arg(logs.0.join("absent"))
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
}

#[test]
fn png_cutout_registration_repairs_and_atomic_import() {
    let tmp = Scratch::new();
    let png = tmp.0.join("flat.png");
    let mut image = image::RgbaImage::from_fn(8, 6, |x, _| {
        if x < 3 {
            image::Rgba([255, 5, 35, 255])
        } else {
            image::Rgba([25, 40, 255, 255])
        }
    });
    image.get_pixel_mut(3, 1)[3] = 127;
    image.save(&png).unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let info = c.call("create_project", json!({}));
    let guard = json!({"document_id":info["document_id"],"expected_revision":0});
    let mut args = guard.clone();
    args["path"] = json!("flat.png");
    args["dry_run"] = json!(true);
    args["parts"] = json!([
        {"name":"Back","polygons":[[[0,0],[3,0],[3,3],[0,3]]],
         "fills":[{"polygon":[[3,1],[4,1],[4,3],[3,3]],"color":"ff0523"}]},
        {"name":"Front","polygons":[[[3,1],[8,1],[8,5],[3,5]]],"alpha_min":1}
    ]);
    let draft = c.call("import_cutout", args.clone());
    assert_eq!(draft["revision"], 0);
    assert_eq!(draft["width"], 8);
    assert_eq!(draft["height"], 6);
    assert_eq!(draft["layer_count"], 2);
    assert_eq!(draft["repaired_pixels"], 2);
    let missing = &draft["coverage"]["unclaimed"];
    assert_eq!(missing["count"], 19);
    assert_eq!(missing["rect"], json!([0, 0, 8, 6]));
    assert_eq!(missing["samples"].as_array().unwrap().len(), 8);
    assert_eq!(missing["samples"][0], json!([3, 0]));
    assert_eq!(missing["samples"][7], json!([7, 5]));
    assert_eq!(
        draft["coverage"]["outside_repairs"],
        json!({"count":1,"rect":[3,1,1,1],"samples":[[3,1]]})
    );
    assert_eq!(draft["layers"][0]["rect"], json!([0, 0, 4, 3]));
    assert_eq!(draft["layers"][1]["rect"], json!([3, 1, 5, 4]));
    args["dry_run"] = json!(false);
    args["source_sha256"] = draft["source_sha256"].clone();
    for (field, invalid) in [
        ("name", json!("Back")),
        ("polygons", json!([[[0, 0], [4, 0]]])),
        ("alpha_min", json!(256)),
        ("unknown", json!(true)),
    ] {
        let mut bad = args.clone();
        bad["parts"][1][field] = invalid;
        c.rejected("import_cutout", bad);
    }
    let mut escaped = args.clone();
    escaped["path"] = json!("../flat.png");
    assert_eq!(
        c.rejected("import_cutout", escaped)["code"],
        "PATH_OUTSIDE_WORKSPACE"
    );
    image.get_pixel_mut(0, 0)[0] = 128;
    image.save(&png).unwrap();
    assert_eq!(
        c.rejected("import_cutout", args.clone())["code"],
        "REVISION_CONFLICT"
    );
    assert_eq!(c.call("get_project", json!({}))["assets"], 0);
    image.get_pixel_mut(0, 0)[0] = 255;
    image.save(&png).unwrap();
    let result = c.call("import_cutout", args.clone());
    assert_eq!(result["coverage"], draft["coverage"]);
    assert_eq!(result["revision"], 1);
    assert_eq!(result["layers"][0]["repaired_pixels"], 2);
    let data = c.call("get_project", json!({"section":"project"}));
    let rig = &data["project"]["rigs"][0];
    for i in 0..2 {
        let layer = &result["layers"][i];
        assert_eq!(rig["slots"][i]["name"], layer["name"]);
        assert_eq!(rig["slots"][i]["id"], layer["slot"]);
        assert_eq!(rig["attachments"][i]["id"], layer["attachment"]);
        assert_eq!(data["project"]["assets"][i]["id"], layer["asset"]);
    }
    assert_eq!(rig["attachments"][0]["transform"]["x"], -2.);
    assert_eq!(rig["attachments"][0]["transform"]["y"], 1.5);
    assert_eq!(rig["attachments"][1]["transform"]["x"], 1.5);
    assert_eq!(rig["attachments"][1]["transform"]["y"], 0.);
    assert_eq!(
        c.rejected("import_cutout", args.clone())["code"],
        "REVISION_CONFLICT"
    );
    args["expected_revision"] = json!(1);
    assert_eq!(c.rejected("import_cutout", args)["code"], "NAME_AMBIGUOUS");
    let undone = c.call(
        "undo",
        json!({"document_id":info["document_id"],"expected_revision":1}),
    );
    assert_eq!(undone["assets"], 0);
    assert_eq!(undone["rigs"][0]["slots"], 0);
}

#[test]
fn workspace_discovery_is_filtered_paginated_and_importable() {
    let tmp = Scratch::new();
    let dir = &tmp.0;
    let mut c = Client::start(dir, "--workspace", "2025-11-25");
    let catalog = c.rpc("tools/list", json!({}));
    let tools = catalog["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 62);
    assert!(!tools.iter().any(|t| t["name"] == "show_animation"));
    let schema = tools
        .iter()
        .find(|t| t["name"] == "list_workspace")
        .unwrap();
    assert_eq!(schema["annotations"]["readOnlyHint"], true);
    assert_eq!(
        schema["outputSchema"]["properties"]["files"]["items"]["properties"]["bytes"]["type"],
        "integer"
    );
    assert_eq!(c.call("list_workspace", json!({}))["total"], 0);
    let valid = [
        ("A ticket.atlas", "atlas", "unpack_atlas"),
        ("Character.json", "skeleton", "import_skeleton_json"),
        ("Hero.rigproj", "project", "open_project"),
        ("Layers.PSD", "image", "import_layered_art"),
        ("Motion.rigclip", "motion", "import_clip"),
        ("Pose.rigpose", "motion", "import_pose"),
        ("Recipe.rigpreset.json", "motion", "apply_motion_preset"),
        (
            "Render.rigexport.json",
            "export_profile",
            "read_export_profile",
        ),
        ("actor.png", "image", "import_image"),
        ("ambient.OGG", "audio", "import_audio"),
        ("blink.jpeg", "image", "import_image"),
        ("fade.WAV", "audio", "import_audio"),
        ("portrait.JPG", "image", "import_image"),
        ("silence.mp3", "audio", "import_audio"),
    ];
    let project = c.call("create_project", json!({"name":"Hero"}));
    c.call(
        "save_project",
        json!({"document_id":project["document_id"],"expected_revision":0,"path":"Hero.rigproj"}),
    );
    c.call(
        "close_project",
        json!({"document_id":project["document_id"],"expected_revision":0}),
    );
    image::RgbaImage::new(2, 2)
        .save(dir.join("actor.png"))
        .unwrap();
    let mut expected = vec![];
    for (name, kind, tool) in valid {
        let path = dir.join(name);
        if !path.exists() {
            let data = if kind == "skeleton" {
                json!({"bones":[{"name":"root"}],"skeleton":{"spine":"3.8.24"}})
            } else {
                json!({})
            };
            fs::write(&path, data.to_string()).unwrap();
        }
        expected.push(
            json!({"path":name,"kind":kind,"tool":tool,"bytes":path.metadata().unwrap().len()}),
        );
    }
    for name in [
        ".private.rigproj",
        "passwords.json",
        "private.md",
        "job.jsonl",
        "broken.json",
        "wrong-version.json",
    ] {
        fs::write(
            dir.join(name),
            r#"{"skeleton":{"spine":"4.0"},"bones":[{"name":"private"}]}"#,
        )
        .unwrap();
    }
    fs::create_dir(dir.join("folder.png")).unwrap();
    fs::write(dir.join("folder.png/inside.png"), "private").unwrap();
    fs::File::create(dir.join("oversize.mp3"))
        .unwrap()
        .set_len(luma_io::audio::MAX_INPUT_BYTES as u64 + 1)
        .unwrap();
    #[cfg(unix)]
    {
        for name in [
            "CON.png",
            "AUX.foo.mp3",
            "COM¹.wav",
            "LPT2.RIGPROJ",
            "a:b.ogg",
            " x.png",
            "x\nz.png",
        ] {
            fs::write(dir.join(name), "private").unwrap();
        }
        let other = Scratch::new();
        fs::write(other.0.join("outside.png"), "private").unwrap();
        std::os::unix::fs::symlink(other.0.join("outside.png"), dir.join("outside.png")).unwrap();
        std::os::unix::fs::symlink("Character.json", dir.join("alias.json")).unwrap();
        let full = c.call("list_workspace", json!({}));
        assert_eq!(full["files"], json!(expected));
    }
    let mut offset = 0;
    let mut collected = vec![];
    loop {
        let page = c.call("list_workspace", json!({"offset":offset,"limit":3}));
        assert_eq!(page["offset"], offset);
        assert_eq!(page["total"], valid.len());
        assert_eq!(page["truncated"], false);
        assert_eq!(page["scan_limit"], 4096);
        let entries = page["files"].as_array().unwrap();
        assert!(entries.len() <= 3);
        collected.extend_from_slice(entries);
        let Some(next) = page["next_offset"].as_u64() else {
            break;
        };
        assert_eq!(next, offset + 3);
        offset = next;
    }
    assert_eq!(collected, expected);
    for kind in [
        "image",
        "project",
        "motion",
        "skeleton",
        "audio",
        "atlas",
        "export_profile",
    ] {
        let matching = expected
            .iter()
            .filter(|entry| entry["kind"] == kind)
            .collect::<Vec<_>>();
        let page = c.call("list_workspace", json!({"kind":kind}));
        assert_eq!(page["files"], json!(matching));
        assert!(page["next_offset"].is_null());
    }
    assert_eq!(
        c.call("list_projects", json!({}))["files"],
        json!(["Hero.rigproj"])
    );
    let beyond = c.call("list_workspace", json!({"offset":100,"kind":"motion"}));
    assert!(beyond["next_offset"].is_null());
    assert_eq!(beyond["files"], json!([]));
    for args in [
        json!({"path":".."}),
        json!({"kind":"json"}),
        json!({"limit":129}),
        json!({"limit":0}),
        json!({"offset":-1}),
    ] {
        c.rejected("list_workspace", args);
    }
    let opened = c.call("open_project", json!({"path":collected[2]["path"]}));
    assert_eq!(opened["document_id"], project["document_id"]);
    let image = &collected[8];
    let imported = c.call(
        image["tool"].as_str().unwrap(),
        json!({"path":image["path"],"document_id":opened["document_id"],"expected_revision":0}),
    );
    assert_eq!(imported["revision"], 1);
}

#[test]
fn workspace_discovery_reports_bounded_json_checks() {
    let tmp = Scratch::new();
    for i in 0..4 {
        fs::File::create(tmp.0.join(format!("private-{i}.json")))
            .unwrap()
            .set_len(luma_io::MAX_SKELETON_JSON as u64)
            .unwrap();
    }
    fs::write(
        tmp.0.join("z.json"),
        r#"{"skeleton":{"spine":"3.8.24"},"bones":[{"name":"root"}]}"#,
    )
    .unwrap();
    fs::write(tmp.0.join("z.jpg"), "sample").unwrap();
    let mut c = Client::start(&tmp.0, "--workspace", "2025-11-25");
    let all = c.call("list_workspace", json!({}));
    assert_eq!(all["truncated"], true);
    assert_eq!(all["total"], 1);
    assert_eq!(all["files"][0]["path"], "z.jpg");
    let filtered = c.call("list_workspace", json!({"kind":"image"}));
    assert_eq!(filtered["truncated"], false);
    assert_eq!(all["files"], filtered["files"]);
}

#[path = "workflows/documents.rs"]
mod documents;

#[test]
fn cleanup_previews_and_writes_a_registered_sibling_without_touching_a_project() {
    let root = Scratch::new();
    let art = root.0.join("ink.png");
    let mut image = image::RgbaImage::from_fn(15, 15, |x, y| {
        if x >= y {
            image::Rgba([19u8, 31, 42, 255])
        } else {
            image::Rgba([249u8, 10, 202, 0])
        }
    });
    image.save(&art).unwrap();
    let mut c = Client::start(&root.0, "--workspace", "2025-11-25");
    let mut args = json!({"path":"ink.png","destination":"soft.png","dry_run":true,"strength":90,
        "polygons":[[[2,2],[13,2],[13,13],[2,13]]],
        "holes":[[[5,5],[8,5],[8,8],[5,8]]]});
    let preview = c.call("clean_texture", args.clone());
    assert!(!root.0.join("soft.png").exists());
    assert!(preview["alpha_changed"].as_u64().unwrap() > 0);
    for (k, v) in [
        ("matte", json!("FFF")),
        ("strength", json!(101)),
        ("remove_isolated", json!([[4, 4]])),
        ("remove_isolated", json!([[4, 4, 4]])),
        ("destination", json!("ink.png")),
        ("destination", json!("../ink.png")),
        ("path", json!("../ink.png")),
        ("destination", json!("soft.jpg")),
        ("polygons", json!([[[1, 1], [2, 3]]])),
        ("polygons", json!([])),
        ("dry_run", json!(false)),
    ] {
        let mut invalid = args.clone();
        invalid[k] = v;
        c.rejected("clean_texture", invalid);
    }
    args["dry_run"] = json!(false);
    args["source_sha256"] = preview["source_sha256"].clone();
    image[(0, 0)][0] = 20;
    image.save(&art).unwrap();
    assert_eq!(
        c.rejected("clean_texture", args.clone())["code"],
        "REVISION_CONFLICT"
    );
    image[(0, 0)][0] = 19;
    image.save(&art).unwrap();
    let project = c.call("create_project", json!({}));
    let report = c.call("clean_texture", args.clone());
    assert_eq!(report["output_sha256"], preview["output_sha256"]);
    let bytes = fs::read(root.0.join("soft.png")).unwrap();
    assert_eq!(report["output_sha256"], luma_runtime::digest(&bytes));
    let result = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), result.dimensions());
    assert_eq!(image::open(&art).unwrap().to_rgba8(), image);
    for (x, y, pixel) in result.enumerate_pixels() {
        let original = image[(x, y)];
        if !(2..13).contains(&x)
            || !(2..13).contains(&y)
            || ((5..8).contains(&x) && (5..8).contains(&y))
        {
            assert_eq!(*pixel, original);
        }
        assert_eq!(original[3] >= 128, pixel[3] >= 128);
        if pixel[3] > 0 {
            assert_eq!(&pixel.0[..3], &[19, 31, 42]);
        }
    }
    assert!((1..128).contains(&result[(3, 4)][3]));
    assert!((128..255).contains(&result[(3, 3)][3]));
    c.rejected("clean_texture", args);
    let s = c.call("get_status", json!({}));
    assert_eq!(s["document_id"], project["document_id"]);
    assert_eq!(s["revision"], 0);
}
