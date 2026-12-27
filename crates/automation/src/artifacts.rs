//! PNG previews are short-lived session data. IDs never resolve to disk paths.
use crate::{Snapshot, service::Output};
use base64::{Engine, engine::general_purpose::STANDARD};
use luma_core::Result;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use uuid::Uuid;

const TTL: Duration = Duration::from_secs(600);
const LIMIT: usize = 16 << 20;

struct Artifact {
    created: Instant,
    meta: Value,
    bytes: Vec<u8>,
}
#[derive(Default)]
pub struct Artifacts(VecDeque<Artifact>);
impl Artifacts {
    pub(crate) fn forget(&mut self, closed: &Value) {
        self.0.retain(|a| a.meta["document_id"] != *closed);
    }
    fn prune(&mut self) {
        self.0.retain(|a| a.created.elapsed() < TTL);
    }
    pub fn capture(&mut self, tool: &str, out: &mut Output) -> Result<()> {
        let Some(bytes) = out.image.as_ref() else {
            return Ok(());
        };
        if bytes.len() > LIMIT {
            return Err("Preview exceeds artifact byte limit".into());
        }
        self.prune();
        while self.0.len() >= 8
            || self.0.iter().map(|a| a.bytes.len()).sum::<usize>() + bytes.len() > LIMIT
        {
            self.0.pop_front();
        }
        let id = Uuid::new_v4();
        let doc = out.data["document_id"]
            .as_str()
            .ok_or("Missing artifact document")?;
        let uri = format!("luma://project/{doc}/artifact/{id}");
        let mut meta = json!({"artifact_id":id,"uri":uri,"name":tool,"document_id":doc,
            "revision":out.data["revision"],"provisional":out.data["dry_run"]==true,
            "mimeType":"image/png","size":bytes.len(),"sha256":luma_runtime::digest(bytes),
            "ttl_seconds":TTL.as_secs()});
        for key in [
            "asset",
            "width",
            "height",
            "camera",
            "tick",
            "ticks",
            "clip",
            "rig",
            "skin",
            "layers",
            "columns",
            "cell_size",
            "overlays",
        ] {
            if let Some(item) = out.data.get(key) {
                meta[key] = item.clone();
            }
        }
        out.data["artifact"] = meta.clone();
        self.0.push_back(Artifact {
            created: Instant::now(),
            meta,
            bytes: bytes.clone(),
        });
        Ok(())
    }
    fn active<'a>(&'a mut self, s: &Snapshot) -> impl Iterator<Item = &'a Artifact> {
        self.prune();
        let doc = json!(s.project.id);
        self.0.iter().filter(move |a| a.meta["document_id"] == doc)
    }
    pub fn fetch(&mut self, s: &Snapshot, args: &Value) -> Result<Output> {
        let a = self
            .active(s)
            .find(|a| a.meta["artifact_id"] == args["artifact_id"])
            .ok_or("ARTIFACT_UNAVAILABLE: request a fresh preview")?;
        Ok(Output {
            data: json!({"document_id":s.project.id,"revision":a.meta["revision"],"active_revision":s.revision,
            "artifact":a.meta}),
            image: (args["metadata_only"] != true).then(|| a.bytes.clone()),
        })
    }
    pub fn list(&mut self, s: &Snapshot) -> Value {
        let mut resources = vec![
            json!({"uri":format!("luma://project/{}/summary",s.project.id),"name":"Active project summary","mimeType":"application/json"}),
            json!({"uri":format!("luma://project/{}/revision/{}/diagnostics",s.project.id,s.revision),"name":"Validation diagnostics","mimeType":"application/json"}),
        ];
        resources.extend(self.active(s).map(|a|json!({"uri":a.meta["uri"],"name":a.meta["name"],"mimeType":"image/png","size":a.bytes.len()})));
        json!({"resources":resources})
    }
    pub fn read(&mut self, s: &Snapshot, uri: &Value) -> Option<Value> {
        let summary = format!("luma://project/{}/summary", s.project.id);
        let validation = format!(
            "luma://project/{}/revision/{}/diagnostics",
            s.project.id, s.revision
        );
        let item = if *uri == summary || *uri == validation {
            let data = if *uri == summary {
                s.summary()
            } else {
                crate::review::validate(s)
            };
            json!({"uri":uri,"mimeType":"application/json","text":data.to_string()})
        } else {
            let a = self.active(s).find(|a| a.meta["uri"] == *uri)?;
            json!({"uri":uri,"mimeType":"image/png","blob":STANDARD.encode(&a.bytes)})
        };
        Some(json!({"contents":[item]}))
    }
}
