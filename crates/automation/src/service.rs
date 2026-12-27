//! Shared operations run against a coherent snapshot. In live mode all context
//! checks and commits occur on the editor thread; rendering stays off it.
pub(crate) mod artist;
mod changes;
mod dependencies;
mod edits;
use crate::{Edit, Guard, Request, Selection, Snapshot, VERSION, err, workspace::Workspace};
use luma_core::{Result, TICKS_PER_SECOND};
use luma_document::{Command, Motion};
use luma_io::Media;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

pub enum Host {
    Standalone(Box<Workspace>),
    #[cfg(any(target_os = "linux", windows))]
    Live(crate::live::Bridge),
}

pub struct Output {
    pub data: Value,
    pub image: Option<Vec<u8>>,
}
impl From<Value> for Output {
    fn from(data: Value) -> Self {
        Self { data, image: None }
    }
}

pub fn background(value: &str) -> Result<[u8; 4]> {
    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected RRGGBBAA as eight hex digits".into());
    }
    Ok(u32::from_str_radix(value, 16).map_err(err)?.to_be_bytes())
}

pub fn media(name: &str) -> Result<Media> {
    serde_json::from_value(json!(name)).map_err(err)
}

fn field<T: DeserializeOwned>(a: &Value, k: &str) -> Result<T> {
    serde_json::from_value(a[k].clone()).map_err(|e| format!("Invalid {k}: {e}"))
}
pub fn guard(a: &Value) -> Result<Guard> {
    Ok(Guard {
        document_id: field(a, "document_id")?,
        expected_revision: field(a, "expected_revision")?,
    })
}
pub fn selection(a: &Value) -> Result<Selection> {
    let mut layers = Vec::new();
    if let Some(items) = a["layers"].as_array() {
        if items.is_empty()
            || items.len() > 8
            || ["clip", "tick", "setup"].iter().any(|k| a.get(k).is_some())
        {
            return Err("Specify 1 to 8 layers without clip, tick or setup".into());
        }
        for layer in items {
            if layer.as_object().is_none_or(|l| l.len() != 4) {
                return Err("Each layer requires clip, tick, alpha and additive".into());
            }
            let l: luma_core::Layer = serde_json::from_value(layer.clone()).map_err(err)?;
            if l.tick < 0 || !(0.0..=1.0).contains(&l.alpha) {
                return Err("Invalid layer time or alpha".into());
            }
            layers.push(l);
        }
    }
    Ok(Selection {
        layers,
        rig: field(a, "rig")?,
        clip: field(a, "clip")?,
        skin: field(a, "skin")?,
        tick: a["tick"].as_i64().unwrap_or_default(),
        setup: a["setup"] == true,
    })
}

fn find(s: &Snapshot, a: &Value) -> Result<Value> {
    let q = a["query"].as_str().ok_or("Missing query")?.to_lowercase();
    let kind = a["kind"].as_str();
    let exact = a["exact"] == true;
    let scope: Option<luma_core::RigId> = field(a, "rig")?;
    if let Some(id) = scope {
        s.project.rig(id)?;
    }
    let offset = a["offset"].as_u64().unwrap_or(0) as usize;
    let limit = a["limit"].as_u64().unwrap_or(64) as usize;
    let mut total = 0;
    let mut matches = Vec::new();
    let mut consider = |entity: &str,
                        id: Uuid,
                        name: &str,
                        rig: Option<luma_core::RigId>,
                        clip: Option<luma_core::ClipId>| {
        if kind.is_some_and(|k| k != entity) {
            return;
        }
        let lower = name.to_lowercase();
        if id.to_string() != q
            && (if exact {
                lower != q
            } else {
                !lower.contains(&q)
            })
        {
            return;
        }
        if total >= offset && matches.len() < limit {
            matches.push(json!({"kind":entity,"id":id,"name":name,"rig":rig,"clip":clip}));
        }
        total += 1;
    };
    if scope.is_none() {
        for asset in &s.project.assets {
            consider("asset", asset.id.0, &asset.name, None, None)
        }
    }
    for rig in &s.project.rigs {
        if scope.is_some_and(|id| id != rig.id) {
            continue;
        }
        let scope = Some(rig.id);
        consider("rig", rig.id.0, &rig.name, scope, None);
        for bone in &rig.bones {
            consider("bone", bone.id.0, &bone.name, scope, None)
        }
        for slot in &rig.slots {
            consider("slot", slot.id.0, &slot.name, scope, None)
        }
        for attachment in &rig.attachments {
            consider("attachment", attachment.id.0, &attachment.name, scope, None)
        }
        for skin in &rig.skins {
            consider("skin", skin.id.0, &skin.name, scope, None)
        }
        for constraint in &rig.constraints {
            consider("constraint", constraint.id.0, &constraint.name, scope, None)
        }
        for clip in &rig.clips {
            consider("clip", clip.id.0, &clip.name, scope, None);
            for event in &clip.events {
                consider("event", event.id.0, &event.name, scope, Some(clip.id))
            }
        }
    }
    Ok(
        json!({"document_id":s.project.id,"revision":s.revision,"offset":offset,"total":total,"matches":matches}),
    )
}

fn inspect(s: &Snapshot, a: &Value) -> Result<Value> {
    let section = a["section"].as_str().unwrap_or("summary");
    let p = &s.project;
    let mut data = s.summary();
    let start = a["offset"].as_u64().unwrap_or(0) as usize;
    let limit = a["limit"].as_u64().unwrap_or(64) as usize;
    fn page<T: Serialize>(data: &[T], start: usize, limit: usize) -> Value {
        let begin = start.min(data.len());
        let stop = (begin + limit).min(data.len());
        json!({"offset":begin,"total":data.len(),"items":&data[begin..stop]})
    }
    match section {
        "summary" => (),
        "project" => data["project"] = json!(p),
        "assets" => data["assets_page"] = page(&p.assets, start, limit),
        _ => {
            let sel = selection(a)?;
            let r = sel.rig(p)?;
            data["rig"] = json!(r.id);
            data[section] = match section {
                "bones" => page(&r.bones, start, limit),
                "slots" => page(&r.slots, start, limit),
                "attachments" => page(&r.attachments, start, limit),
                "skins" => page(&r.skins, start, limit),
                "constraints" => page(&r.constraints, start, limit),
                "clips" => page(&r.clips, start, limit),
                "keys" => {
                    let c = r.clip(sel.animation(r)?)?;
                    let id: luma_core::TrackId = field(a, "track")?;
                    let track = c
                        .tracks
                        .iter()
                        .find(|t| t.id == id)
                        .ok_or("Unknown track")?;
                    page(&track.keys, start, limit)
                }
                "vertices" => {
                    let id: luma_core::AttachmentId = field(a, "attachment")?;
                    let art = r
                        .attachments
                        .iter()
                        .find(|t| t.id == id)
                        .ok_or("Unknown attachment")?;
                    let luma_core::Shape::Mesh { vertices, .. } = &art.shape else {
                        return Err("Select a mesh owner".into());
                    };
                    page(vertices, start, limit)
                }
                "tracks" | "events" => {
                    let c = r.clip(sel.animation(r)?)?;
                    if section == "tracks" {
                        page(&c.tracks, start, limit)
                    } else {
                        page(&c.events, start, limit)
                    }
                }
                _ => return Err("Unknown section".into()),
            };
        }
    }
    Ok(data)
}

impl Host {
    pub fn live(&self) -> bool {
        !matches!(self, Self::Standalone(_))
    }

    fn dispatch(&mut self, request: Request) -> Result<Snapshot> {
        match self {
            Self::Standalone(workspace) => {
                request.execute(workspace.doc.as_mut().ok_or("NO_PROJECT")?)
            }
            #[cfg(any(target_os = "linux", windows))]
            Self::Live(bridge) => bridge.dispatch(request),
        }
    }

    pub fn read(&mut self) -> Result<Snapshot> {
        self.dispatch(Request::Read)
    }

    pub fn call(&mut self, name: &str, a: &Value) -> Result<Output> {
        let mut image = None;
        let data = match name {
            "get_capabilities" => json!({
                "animation_guide":artist::GUIDE_URI,"animation_tools":["get_animation_context","draft_rig","draft_animation","commit_draft","review_animation"],
                "document_limit":if self.live(){1}else{crate::workspace::MAX_DOCUMENTS},
                "draft_limit":8,"draft_ttl_seconds":600,"time_units":["seconds","frames","ticks"],
                "app_version":VERSION,"mcp_transport":"stdio","runtime_schema":luma_runtime::VERSION,"project_schema":luma_io::PROJECT_SCHEMA,"readable_project_schemas":[1,luma_io::PROJECT_SCHEMA],
                "ticks_per_second":TICKS_PER_SECOND,"actor":if self.live(){"live"}else{"headless"},
                "file_tools":!self.live(),"overwrite":matches!(self,Self::Standalone(w) if w.allow_overwrite),
                "export_profile_version":1,"recoverable_exports":!self.live(),"skeleton_json_versions":["3.8.x","4.1.x","4.2.x"],"skeleton_json_partial":true,"media":["png","jpeg","gif","sheet","apng","packed","psd","mov","avi"],
                "audio_import":if self.live(){vec![]}else{vec!["wav","mp3","ogg"]},
                "system_ffmpeg":std::path::Path::new("/usr/bin/ffmpeg").is_file(),
                "preview_overlays":crate::preview::LAYERS,"artifact_ttl_seconds":600,"artifact_limit":8,"motions":Motion::ALL,"batch_limit":256,"request_bytes":crate::MAX_REQUEST,
                "response_bytes":crate::MAX_RESPONSE,"art_import":if self.live(){vec![]}else{vec!["png","jpeg","psd"]}
            }),
            "get_animation_context" => artist::context(&self.read()?, a)?,
            #[cfg(any(target_os = "linux", windows))]
            "show_animation" if self.live() => {
                let view = artist::show(&self.read()?, a)?;
                let s = self.dispatch(Request::Show(guard(a)?, view))?;
                json!({"document_id":s.project.id,"revision":s.revision,"view":view})
            }
            "review_animation" => return artist::review(&self.read()?, a),
            "new_ids" => {
                json!({"ids":(0..a["count"].as_u64().unwrap_or(1)).map(|_|Uuid::new_v4()).collect::<Vec<_>>()})
            }
            "find_entity" => find(&self.read()?, a)?,
            "get_project" => inspect(&self.read()?, a)?,
            "get_dependencies" => dependencies::inspect(&self.read()?, a)?,
            "get_revision_diff" => {
                let s = self.dispatch(Request::Compare)?;
                let before = s.baseline.as_ref().ok_or("Missing saved baseline")?;
                json!({"document_id":s.project.id,"revision":s.revision,"dirty":s.dirty,
                    "changes":changes::compare(before,&s.project,a)})
            }
            "paint_weights" | "update_event" => edits::edit(self, name, a)?,

            "validate_project" => crate::review::validate(&self.read()?),
            "get_motion_metrics" => crate::review::metrics(&self.read()?, a)?,
            "get_asset_thumbnail" => {
                return crate::preview::thumbnail(
                    &self.read()?,
                    field(a, "asset")?,
                    a["size"].as_u64().unwrap_or(192) as u32,
                );
            }
            "get_history" => {
                let s = self.read()?;
                let offset = a["offset"].as_u64().unwrap_or(0) as usize;
                let limit = a["limit"].as_u64().unwrap_or(32) as usize;
                let labels = |source: &[String]| {
                    json!(source.iter().skip(offset).take(limit).collect::<Vec<_>>())
                };
                json!({"document_id":s.project.id,"revision":s.revision,"dirty":s.dirty,"offset":offset,
                    "undo_total":s.undo.len(),"redo_total":s.redo.len(),"undo":labels(&s.undo),"redo":labels(&s.redo)})
            }
            "get_status" => {
                let mut data = match self.read() {
                    Ok(s) => s.summary(),
                    Err(e) if e == "NO_PROJECT" => json!({"active":false}),
                    Err(e) => return Err(e),
                };
                data["active"] = json!(data.get("document_id").is_some());
                data["live"] = json!(self.live());
                data
            }
            "list_recipes" => {
                let s = if a.get("rig").is_some() {
                    Some(self.read()?)
                } else {
                    None
                };
                crate::review::recipes(s.as_ref(), a)?
            }
            "draft_motion" => return crate::review::draft(self.read()?, a),
            "undo" | "redo" => {
                let action = if name == "undo" {
                    Edit::Undo
                } else {
                    Edit::Redo
                };
                self.dispatch(Request::Edit(guard(a)?, action))?.summary()
            }
            "apply_commands" => {
                let commands: Vec<Command> = field(a, "commands")?;
                crate::check_embedded_audio(&commands)?;
                if commands.iter().any(|c| matches!(c, Command::Import { .. })) {
                    return Err("Use import_image to load artwork".into());
                }
                let dry_run = a["dry_run"] == true;
                let preview = a["preview"] == true;
                if !preview
                    && [
                        "layers",
                        "tick",
                        "clip",
                        "setup",
                        "rig",
                        "skin",
                        "overlays",
                        "weight_bone",
                        "background",
                        "checker",
                        "center_x",
                        "center_y",
                        "zoom",
                    ]
                    .iter()
                    .any(|key| a.get(key).is_some())
                {
                    return Err("Sampling arguments require preview".into());
                }
                if !dry_run && (preview || a["include_project"] == true) {
                    return Err("preview and include_project require dry_run".into());
                }
                let guard = guard(a)?;
                let base_revision = guard.expected_revision;
                let before = (a["include_changes"] == true)
                    .then(|| self.read())
                    .transpose()?;
                let s = self.dispatch(Request::Edit(guard, Edit::Apply { commands, dry_run }))?;
                let mut data = s.summary();
                data["base_revision"] = json!(base_revision);
                if let Some(before) = before {
                    data["changes"] = changes::compare(&before.project, &s.project, a);
                }
                data["dry_run"] = json!(dry_run);
                data["command_count"] = json!(a["commands"].as_array().map(Vec::len));
                if a["include_project"] == true {
                    data["project"] = json!(s.project)
                }
                if preview {
                    let review = crate::preview::preview(&s, a, selection(a)?, false)?;
                    image = review.image;
                    if let (Some(out), Value::Object(extra)) = (data.as_object_mut(), review.data) {
                        out.extend(extra);
                    }
                }
                data
            }
            "render_preview" | "render_contact_sheet" => {
                return crate::preview::preview(
                    &self.read()?,
                    a,
                    selection(a)?,
                    name == "render_contact_sheet",
                );
            }
            "sample_pose" => {
                let s = self.read()?;
                let sel = selection(a)?;
                let r = sel.rig(&s.project)?;
                let mut data = json!({"document_id":s.project.id,"revision":s.revision,"rig":r.id,"clip":sel.clip(r)?,"skin":sel.skin,"pose":sel.pose(r)?});
                if sel.layers.is_empty() {
                    data["tick"] = json!(sel.tick);
                } else {
                    data["layers"] = json!(sel.layers);
                }
                data
            }
            _ => match self {
                Self::Standalone(w) => w.call(name, a)?,
                #[cfg(any(target_os = "linux", windows))]
                Self::Live(_) => return Err("PERMISSION_DENIED".into()),
            },
        };
        Ok(Output { data, image })
    }
}
