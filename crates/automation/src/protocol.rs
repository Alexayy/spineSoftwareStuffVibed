//! Small, synchronous MCP stdio transport for the offline native build.
//! The tool service and editor bridge are independent of the wire adapter.
mod audit;
use crate::{
    MAX_REQUEST, MAX_RESPONSE, VERSION, catalog, err,
    service::{
        Host, Output,
        artist::{Drafts, GUIDE, GUIDE_URI},
    },
    workspace::Workspace,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use luma_core::Result;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env,
    io::{self, BufRead, Read, Write},
    path::Path,
    time::Instant,
};

const HELP: &str = "luma-mcp [--stdio] --workspace EXISTING_DIR [--allow-overwrite] [--audit-dir EXISTING_PRIVATE_DIR]\nluma-mcp [--stdio] --attach PRIVATE_EDITOR_SESSION_DIR";
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn run() -> Result<()> {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("{HELP}");
        return Ok(());
    }
    args.retain(|s| s != "--stdio");
    let overwrite = args.iter().any(|a| a == "--allow-overwrite");
    args.retain(|s| s != "--allow-overwrite");
    let audit = if let Some(i) = args.iter().position(|v| v == "--audit-dir") {
        args.remove(i);
        if i >= args.len() {
            return Err(HELP.into());
        }
        Some(std::path::PathBuf::from(args.remove(i)))
    } else {
        None
    };
    let [mode, path] = args.as_slice() else {
        return Err(HELP.into());
    };
    let path = Path::new(path);
    #[cfg(target_os = "linux")]
    if mode == "--attach" && !overwrite && audit.is_none() {
        return crate::live::attach(path);
    }
    if mode != "--workspace" {
        return Err(HELP.into());
    }
    let host = Host::Standalone(Box::new(Workspace::new(path, overwrite)?));
    serve_session(
        host,
        io::stdin().lock(),
        io::stdout().lock(),
        None,
        audit.as_deref(),
    )
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn classify(message: &str) -> &str {
    for code in [
        "REVISION_CONFLICT",
        "EDITOR_BUSY",
        "PATH_OUTSIDE_WORKSPACE",
        "PERMISSION_DENIED",
        "NO_PROJECT",
        "UNSAVED_CHANGES",
        "OUTPUT_EXISTS",
        "JOB_CANCELLED",
        "JOB_UNAVAILABLE",
        "RECOVERY_CONFLICT",
        "IDEMPOTENCY_CONFLICT",
        "UNKNOWN_TOOL",
        "DOCUMENT_LOCKED",
        "DOCUMENT_LIMIT",
        "ARTIFACT_UNAVAILABLE",
        "DRAFT_UNAVAILABLE",
        "INVALID_ARGUMENT",
        "INVALID_TIME",
        "NAME_AMBIGUOUS",
        "ENTITY_NOT_FOUND",
        "GRAPH_CYCLE",
        "UNSUPPORTED_FEATURE",
    ] {
        if message.starts_with(code) {
            return code;
        }
    }
    if message.starts_with("Unknown argument") {
        return "INVALID_ARGUMENT";
    }
    if message.contains("Unknown ") {
        return "ENTITY_NOT_FOUND";
    }
    if message.starts_with("Missing argument")
        || message.starts_with("Invalid argument")
        || message.starts_with("Invalid commands")
    {
        return "INVALID_ARGUMENT";
    }
    "VALIDATION_FAILED"
}

fn tool_result(result: Result<Output>, modern: bool, current: Option<&crate::Snapshot>) -> Value {
    let (mut data, image, failed) = match result {
        Ok(out) => (out.data, out.image, false),
        Err(e) => {
            let code = classify(&e);
            let next = match code {
                "REVISION_CONFLICT" | "IDEMPOTENCY_CONFLICT" => {
                    "Read get_status. Review the new state and prepare a fresh draft before retrying."
                }
                "DOCUMENT_LIMIT" | "DOCUMENT_LOCKED" => {
                    "Use list_documents to choose a document to activate or close."
                }
                "DRAFT_UNAVAILABLE" => {
                    "Request another draft in this session. Use only the commit object returned by that draft."
                }
                "NAME_AMBIGUOUS" | "ENTITY_NOT_FOUND" => {
                    "Use get_animation_context or find_entity to identify the exact entity and pass its UUID."
                }
                "NO_PROJECT" => {
                    "Call get_status. Open or create a project in headless mode, or select one in the editor."
                }
                "RECOVERY_CONFLICT" | "JOB_UNAVAILABLE" => {
                    "Inspect list_jobs and use the token of the reviewed interrupted export."
                }
                "UNSAVED_CHANGES" => {
                    "Save the current revision before proceeding. Only discard changes with explicit approval."
                }
                "INVALID_TIME" => {
                    "Use seconds without fps, or set fps for frame numbers. Keep all times inside the clip."
                }
                "EDITOR_BUSY" => "Finish any uncommitted editor changes before retrying.",
                "PATH_OUTSIDE_WORKSPACE" => {
                    "Use one non-hidden filename directly in the approved workspace."
                }
                "OUTPUT_EXISTS" => "Choose an unused output name.",
                "PERMISSION_DENIED" => {
                    "Check get_capabilities for the current session permissions."
                }
                _ => {
                    "Check the indicated field and call get_schema with this tool name for the accepted arguments."
                }
            };
            let mut data = json!({"code":code,"message":e,"next_step":next});
            if let Some(s) = current {
                data["document_id"] = json!(s.project.id);
                data["revision"] = json!(s.revision);
            }
            (data, None, true)
        }
    };
    data["status"] = json!(if failed { "error" } else { "ok" });
    let mut content = vec![json!({"type":"text","text":data.to_string()})];
    if let Some(image) = image {
        content.push(json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(image)}))
    }
    let mut result = json!({"isError":failed,"content":content});
    if modern {
        result["structuredContent"] = data;
    }
    result
}

// Only these build-time documents are addressable outside a project.
type Guide = (&'static str, &'static str, &'static str, &'static str);
const SKILLS: [Guide; 4] = [
    (
        "luma://skills/luma-rigging",
        "luma-rigging",
        "Inspect artwork, bind bones and check the setup pose and weights.",
        include_str!("../../../skills/luma-rigging/SKILL.md"),
    ),
    (
        "luma://skills/luma-animator",
        "luma-animator",
        "Author editable motion, inspect poses and refine a reviewed clip.",
        include_str!("../../../skills/luma-animator/SKILL.md"),
    ),
    (
        "luma://skills/luma-publish",
        "luma-publish",
        "Check an approved revision, export in headless mode and verify delivery.",
        include_str!("../../../skills/luma-publish/SKILL.md"),
    ),
    (
        "luma://skills/luma-texture-cleanup",
        "luma-texture-cleanup",
        "Assess alpha, recover damaged outlines and check masks before cutting or reimporting art.",
        include_str!("../../../skills/luma-texture-cleanup/SKILL.md"),
    ),
];

pub(crate) fn skill_names() -> [&'static str; SKILLS.len()] {
    SKILLS.map(|(_, name, _, _)| name)
}

fn guides() -> impl Iterator<Item = Guide> {
    std::iter::once((
        GUIDE_URI,
        "Animating with Luma MCP",
        "Start here for named bone keys, timing, draft previews and guarded commits.",
        GUIDE,
    ))
    .chain(SKILLS)
}

const PROMPTS: [(&str, &str, &str); 6] = [
    (
        "rig_layered_character",
        "Build an editable skeleton for registered artwork.",
        "Inspect get_status and get_animation_context. In headless mode preview an authorized PSD with import_layered_art and dry_run, then import and inspect the new slots. Draft parent-first bones and semantic roles with draft_rig. Use bindings to attach the exact slots, preserving world placement. Review the setup PNG, weights and diagnostics, revise and use commit_draft for the chosen draft. Validate the result. Keep saving and exporting separate.",
    ),
    (
        "repair_rig",
        "Identify a rig problem and preview a focused repair.",
        "Use validate_project and get_animation_context. Reproduce the issue with a frame or contact sheet. For rough outlines or stray pixels, read luma://skills/luma-texture-cleanup and compare the source, masks and render before changing weights. Identify affected IDs through find_entity. Draft an isolated correction with draft_rig or apply_commands in dry_run mode. Explain any data loss and confirm destructive action before committing. Compare the same pose afterwards and report any remaining issues.",
    ),
    (
        "prepare_runtime_export",
        "Check motion and prepare a runtime package.",
        "Check get_capabilities, get_status and validate_project. Inspect the intended clip with review_animation and check the desired looping behavior, skins and audio. Only publish when requested, in headless mode to an unused workspace directory. Use export_runtime for defaults or export_with_profile for settings such as embedded audio. Poll job_get for a profile job. Report the actual path, revision and result.",
    ),
    (
        "author_motion",
        "Draft and check editable motion keys.",
        "Read get_status and get_animation_context. Match the requested action to the actual bones or roles. Use draft_animation with named keys or a ready recipe. Enter seconds or specify fps for frames. Compare anticipation, peak action, follow-through and end poses on the PNG. Check seam metrics for a loop. Revise the draft, then pass its commit object unchanged to commit_draft when authorized. Verify with review_animation and validate_project. Save and export only as requested.",
    ),
    (
        "inspect_motion",
        "Inspect loop continuity, pose timing and geometry without editing.",
        "Use get_project to identify the rig and clip. Check validate_project and get_motion_metrics. Compare the first, last and most displaced poses with render_contact_sheet at explicit ticks. Overlay bones and mesh edges. Report any seam in world pixels, explain intentional root motion and cite the preview URI. Leave the project unchanged.",
    ),
    (
        "review_skinning",
        "Inspect mesh influence and clipping without editing.",
        "Inspect bone and mesh IDs using get_project. Check validate_project. Render the same pose twice using render_preview, first clean and then with mesh, weights and clips overlays. Select a weight_bone for a focused inspection. Report entity IDs, affected vertices and actionable changes. Do not modify the document.",
    ),
];

struct Receipt {
    key: String,
    hash: String,
    data: Value,
}

struct Session {
    host: Host,
    version: Option<&'static str>,
    tools: Vec<Value>,
    receipts: VecDeque<Receipt>,
    artifacts: crate::artifacts::Artifacts,
    drafts: Drafts,
    auditing: bool,
}

impl Session {
    fn modern(&self) -> bool {
        self.version.is_some_and(|v| v >= "2025-06-18")
    }

    fn invoke(&mut self, name: &str, args: &Value) -> Result<Output> {
        catalog::check(&self.tools, name, args)?;
        if name == "get_frame_artifact" {
            return self.artifacts.fetch(&self.host.read()?, args);
        }
        if name == "get_schema" {
            let tool = self
                .tools
                .iter()
                .find(|t| t["name"] == args["tool"])
                .ok_or("UNKNOWN_TOOL")?;
            return Ok(json!({"tool":tool}).into());
        }
        if matches!(name, "apply_commands" | "commit_draft")
            && let Some(key) = args["idempotency_key"].as_str().or_else(|| {
                (name == "commit_draft")
                    .then(|| args["draft_id"].as_str())
                    .flatten()
            })
        {
            if args["dry_run"] == true {
                return Err("Use idempotency_key only for commits".into());
            }
            let hash = luma_runtime::digest(&serde_json::to_vec(&(name, args)).map_err(err)?);
            let document = json!(crate::service::guard(args)?.document_id);
            if let Some(receipt) = self
                .receipts
                .iter()
                .find(|r| r.key == key && r.data["document_id"] == document)
            {
                let snapshot = self.host.read()?;
                if receipt.hash != hash
                    || receipt.data["document_id"] != json!(snapshot.project.id)
                    || receipt.data["revision"] != snapshot.revision
                {
                    return Err("IDEMPOTENCY_CONFLICT: request or revision changed".into());
                }
                return Ok(receipt.data.clone().into());
            }
            let result = if name == "commit_draft" {
                self.drafts.commit(&mut self.host, args)?
            } else {
                self.host.call(name, args)?
            };
            if self.receipts.len() >= 16 {
                self.receipts.pop_front();
            }
            self.receipts.push_back(Receipt {
                key: key.to_owned(),
                hash,
                data: result.data.clone(),
            });
            Ok(result)
        } else {
            let mut out = match name {
                "draft_rig" | "draft_animation" => {
                    self.drafts.prepare(&mut self.host, name, args)?
                }
                "draft_motion" => {
                    let mut out = self.host.call(name, args)?;
                    self.drafts.recipe(&mut out)?;
                    out
                }
                _ => self.host.call(name, args)?,
            };
            if name == "get_capabilities" {
                out.data["audit_enabled"] = json!(self.auditing);
                out.data["skills"] = json!(skill_names());
                if let Some(requested) = args["skill"].as_str() {
                    let (uri, _, _, text) = SKILLS
                        .iter()
                        .find(|s| s.1 == requested)
                        .ok_or("INVALID_ARGUMENT: Unknown skill")?;
                    out.data["skill"] = json!({"name":requested,"uri":uri,"text":text});
                }
            }
            if name == "close_project" {
                let closed = &out.data["document_id"];
                self.receipts.retain(|r| r.data["document_id"] != *closed);
                self.artifacts.forget(closed);
                self.drafts.forget(closed);
            }
            self.artifacts.capture(name, &mut out)?;
            Ok(out)
        }
    }

    fn handle(&mut self, request: &Value) -> Option<Value> {
        let id = request["id"].clone();
        let Some(method) = request["method"].as_str() else {
            return Some(error(id, -32600, "Invalid request"));
        };
        if request["jsonrpc"] != "2.0" {
            return Some(error(id, -32600, "Expected JSON-RPC 2.0"));
        }
        request.get("id")?;
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(error(Value::Null, -32600, "Invalid id"));
        }
        if self.version.is_none() && !matches!(method, "initialize" | "ping") {
            return Some(error(id, -32002, "Send initialize first"));
        }
        let params = &request["params"];
        let result = match method {
            "initialize" => {
                if self.version.is_some() {
                    return Some(error(id, -32600, "Already initialized"));
                }
                let Some(version) = params["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "Missing protocolVersion"));
                };
                self.version = Some(
                    PROTOCOLS
                        .into_iter()
                        .find(|&v| v == version)
                        .unwrap_or(PROTOCOLS[0]),
                );
                let mode = if self.host.live() {
                    "Live editor. Work on the open document. Use show_animation to cue a committed clip in the editor. Leave file operations to the user."
                } else {
                    "Headless workspace. Discover approved projects and art with list_workspace before open_project or import. Use create_project for new work. Use list_documents and switch_document for multiple open projects. To keep the current project open pass keep_open=true and its guard when opening another. Save or export only when requested."
                };
                let skill_uris = SKILLS.map(|guide| guide.0).join(", ");
                let instructions = format!(
                    "Start with get_status. {mode} Read luma://guide/animation or use get_animation_context to find names, roles and clips. \
                     Apply all 12 principles of animation. Use resources/read to choose the relevant checklist from {skill_uris}. Tools-only clients can pass the skill name to get_capabilities. \
                     Preview with draft_rig or draft_animation. Use seconds or frames with fps. \
                     Pass the reviewed commit object unchanged to commit_draft and verify with review_animation. \
                     Edits stay in memory until saved. For guarded operations use the current document_id and expected_revision. \
                     Advanced apply_commands uses 120000 ticks per second."
                );
                json!({"protocolVersion":self.version,
                    "capabilities":{"tools":{},"resources":{},"prompts":{}},
                    "serverInfo":{"name":"luma-mcp","version":VERSION},
                    "instructions":instructions})
            }
            "ping" => json!({}),
            "tools/list" => {
                let mut tools = self.tools.clone();
                if !self.modern() {
                    for t in &mut tools {
                        if let Some(map) = t.as_object_mut() {
                            map.remove("outputSchema");
                            if self.version == Some("2024-11-05") {
                                map.remove("annotations");
                            }
                        }
                    }
                }
                json!({"tools":tools})
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return Some(error(id, -32602, "Missing tool name"));
                };
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = self.invoke(name, &args);
                let current = if result.as_ref().is_err_and(|e| {
                    matches!(classify(e), "REVISION_CONFLICT" | "IDEMPOTENCY_CONFLICT")
                }) {
                    self.host.read().ok()
                } else {
                    None
                };
                tool_result(result, self.modern(), current.as_ref())
            }
            "resources/list" => {
                let mut list = match self.host.read() {
                    Ok(s) => self.artifacts.list(&s),
                    Err(_) => json!({"resources":[]}),
                };
                if let Some(resources) = list["resources"].as_array_mut() {
                    resources.extend(guides().map(|(uri, name, description, text)| {
                        json!({"uri":uri,"name":name,"description":description,
                            "mimeType":"text/markdown","size":text.len()})
                    }));
                }
                list
            }
            "resources/templates/list" => json!({"resourceTemplates":[
                {"uriTemplate":"luma://project/{document_id}/summary","name":"Active project summary","mimeType":"application/json"},
                {"uriTemplate":"luma://project/{document_id}/revision/{revision}/diagnostics","name":"Active revision diagnostics","mimeType":"application/json"},
                {"uriTemplate":"luma://project/{document_id}/artifact/{artifact_id}","name":"Session preview","mimeType":"image/png"}
            ]}),
            "resources/read" => {
                let uri = &params["uri"];
                if let Some((_, _, _, text)) = guides().find(|g| uri == g.0) {
                    json!({"contents":[{"uri":uri,"mimeType":"text/markdown","text":text}]})
                } else {
                    let Ok(s) = self.host.read() else {
                        return Some(error(id, -32002, "No project open"));
                    };
                    let Some(data) = self.artifacts.read(&s, uri) else {
                        return Some(error(id, -32002, "Unknown or expired resource"));
                    };
                    data
                }
            }
            "prompts/list" => {
                json!({"prompts":PROMPTS.map(|(name,description,_)|json!({"name":name,"description":description}))})
            }
            "prompts/get" => {
                let Some((_, _, text)) =
                    PROMPTS.iter().find(|(name, _, _)| params["name"] == *name)
                else {
                    return Some(error(id, -32602, "Unknown prompt"));
                };
                let skill = match params["name"].as_str() {
                    Some("rig_layered_character" | "repair_rig" | "review_skinning") => {
                        "luma-rigging"
                    }
                    Some("prepare_runtime_export") => "luma-publish",
                    _ => "luma-animator",
                };
                let prompt = format!(
                    "Use the 12 principles of animation checklist in luma://skills/{skill} or the bundled skills/{skill}/SKILL.md. {text}"
                );
                json!({"messages":[{"role":"user","content":{"type":"text","text":prompt}}]})
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

#[cfg(any(target_os = "linux", windows))]
pub fn serve(
    host: Host,
    input: impl BufRead,
    output: impl Write,
    deadline: Option<Instant>,
) -> Result<()> {
    serve_session(host, input, output, deadline, None)
}
fn serve_session(
    host: Host,
    mut input: impl BufRead,
    mut output: impl Write,
    deadline: Option<Instant>,
    directory: Option<&Path>,
) -> Result<()> {
    let mut audit = audit::Audit::open(directory, host.live())?;
    let tools = catalog::tools(host.live());
    let mut session = Session {
        host,
        tools,
        version: None,
        receipts: VecDeque::new(),
        artifacts: Default::default(),
        drafts: Default::default(),
        auditing: audit.is_some(),
    };
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let size = input
            .by_ref()
            .take(MAX_REQUEST + 1)
            .read_until(b'\n', &mut buffer)
            .map_err(err)?;
        if size == 0 || deadline.is_some_and(|d| Instant::now() >= d) {
            break;
        }
        let started = Instant::now();
        let mut request = Value::Null;
        let response = if size as u64 > MAX_REQUEST {
            if !buffer.ends_with(b"\n") {
                input.skip_until(b'\n').map_err(err)?;
            }
            error(Value::Null, -32600, "Request exceeds 2 MiB")
        } else {
            match serde_json::from_slice::<Value>(&buffer) {
                Ok(msg) => {
                    request = msg;
                    match session.handle(&request) {
                        Some(response) => response,
                        None => continue,
                    }
                }
                Err(_) => error(Value::Null, -32700, "Invalid JSON"),
            }
        };
        let mut response = response;
        let mut bytes = serde_json::to_vec(&response).map_err(err)?;
        if bytes.len() > MAX_RESPONSE {
            response = error(
                response["id"].clone(),
                -32001,
                "Response exceeds 8 MiB. Request a smaller section or resolution.",
            );
            bytes = serde_json::to_vec(&response).map_err(err)?;
        }
        let logged = audit
            .as_mut()
            .map(|log| log.record(&session, started, &request, &response))
            .transpose();
        bytes.push(b'\n');
        output
            .write_all(&bytes)
            .and_then(|()| output.flush())
            .map_err(err)?;
        logged?;
    }
    Ok(())
}
