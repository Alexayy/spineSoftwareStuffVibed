//! Operator opt-in only. Build records from known protocol tokens, typed IDs,
//! counters and hashes. Never serialize caller-provided names or error text.
use super::{Session, err};
use luma_core::Result;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub(super) struct Audit {
    file: File,
    session: Uuid,
    actor: &'static str,
    sequence: u64,
}

fn hash(text: &str) -> String {
    luma_runtime::digest(text.as_bytes())
}
fn uuid(v: &Value) -> Option<Uuid> {
    v.as_str()?.parse().ok()
}

impl Audit {
    pub fn open(directory: Option<&Path>, live: bool) -> Result<Option<Self>> {
        let env = std::env::var_os("LUMA_MCP_AUDIT_DIR");
        let Some(dir) = directory.or_else(|| env.as_deref().map(Path::new)) else {
            return Ok(None);
        };
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("Choose an existing audit directory without a symlink".into());
        }
        let session = Uuid::new_v4();
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(dir.join(format!("luma-{session}.jsonl")))
            .map_err(|e| format!("Cannot open MCP audit log: {e}"))?;
        let mut log = Self {
            file,
            session,
            actor: if live { "live" } else { "headless" },
            sequence: 0,
        };
        log.write(json!({"event":"start","version":crate::VERSION}))?;
        Ok(Some(log))
    }
    fn write(&mut self, mut record: Value) -> Result<()> {
        self.sequence += 1;
        record["sequence"] = json!(self.sequence);
        record["session"] = json!(self.session);
        record["actor"] = json!(self.actor);
        record["unix_ms"] = json!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64
        );
        let mut line = serde_json::to_vec(&record).map_err(err)?;
        line.push(b'\n');
        self.file
            .write_all(&line)
            .and_then(|_| self.file.sync_data())
            .map_err(|e| {
                format!("MCP audit write failed. Closing session after the current reply: {e}")
            })
    }
    pub fn record(
        &mut self,
        session: &Session,
        start: Instant,
        request: &Value,
        response: &Value,
    ) -> Result<()> {
        let method = request["method"]
            .as_str()
            .filter(|s| {
                matches!(
                    *s,
                    "initialize"
                        | "ping"
                        | "tools/list"
                        | "tools/call"
                        | "resources/list"
                        | "resources/read"
                        | "resources/templates/list"
                        | "prompts/get"
                        | "prompts/list"
                )
            })
            .unwrap_or("unknown");
        let result = &response["result"];
        let mut record = json!({"event":"request","method":method,
            "request_id_sha256":hash(&response["id"].to_string()),
            "duration_us":start.elapsed().as_micros() as u64,
            "success":response.get("error").is_none() && result["isError"]!=true});
        if let Some(code) = response["error"]["code"].as_i64() {
            record["rpc_error"] = json!(code);
        }
        if method == "tools/call" {
            let params = &request["params"];
            let known = session.tools.iter().find(|t| t["name"] == params["name"]);
            let name = known.and_then(|v| v["name"].as_str()).unwrap_or("unknown");
            record["tool"] = json!(name);
            let args = &params["arguments"];
            let legacy;
            let data = if let Some(v) = result.get("structuredContent") {
                v
            } else {
                legacy = result["content"][0]["text"]
                    .as_str()
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .unwrap_or_default();
                &legacy
            };
            if let Some(code) = data["code"].as_str() {
                record["code"] = json!(code);
            }
            if let Some(doc) = uuid(&data["document_id"]).or_else(|| uuid(&args["document_id"])) {
                record["document_id"] = json!(doc);
            }
            if let Some(rev) = args["expected_revision"]
                .as_u64()
                .or_else(|| data["base_revision"].as_u64())
            {
                record["expected_revision"] = json!(rev);
            }
            for key in ["revision", "command_count", "frames", "rendered_frames"] {
                if let Some(value) = data[key].as_u64() {
                    record[key] = json!(value);
                }
            }
            for key in ["dry_run", "verified", "dirty"] {
                if let Some(v) = data[key].as_bool() {
                    record[key] = json!(v);
                }
            }
            if let Some(path) = data["path"].as_str().or_else(|| args["path"].as_str()) {
                record["path_sha256"] = json!(hash(path));
            }
            if let Some(id) = uuid(&data["job_id"]) {
                record["job_id"] = json!(id);
                if let Some(
                    state @ ("running" | "completed" | "failed" | "cancelling" | "cancelled"
                    | "interrupted"),
                ) = data["state"].as_str()
                {
                    record["job_state"] = json!(state);
                }
            }
            let mut ids = BTreeSet::new();
            let mut collect = |object: &Value| {
                if let Some(id) = uuid(object)
                    && ids.len() < 64
                {
                    ids.insert(id);
                }
                for k in [
                    "id",
                    "rig",
                    "clip",
                    "bone",
                    "slot",
                    "attachment",
                    "asset",
                    "skin",
                    "key",
                    "constraint",
                    "draft_id",
                    "artifact_id",
                    "event",
                ] {
                    if let Some(id) = uuid(&object[k]).or_else(|| uuid(&object[k]["id"]))
                        && ids.len() < 64
                    {
                        ids.insert(id);
                    }
                }
            };
            for item in [args, data, &data["artifact"], &data["import"]] {
                collect(item);
            }
            for group in ["bones", "roles", "bindings"] {
                for item in data["changes"][group].as_array().into_iter().flatten() {
                    collect(item);
                }
            }
            if let Some(known) = known.filter(|_| name == "apply_commands") {
                let variants = &known["inputSchema"]["$defs"]["command"]["oneOf"];
                let mut kinds = BTreeSet::new();
                for command in args["commands"].as_array().into_iter().flatten().take(256) {
                    if let Some(kind) = variants
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| &v["properties"]["type"]["const"])
                        .find(|v| **v == command["type"])
                        .and_then(Value::as_str)
                    {
                        kinds.insert(kind);
                        collect(command);
                    }
                }
                record["commands"] = json!(kinds);
            }
            if !ids.is_empty() {
                record["entity_ids"] = json!(ids);
            }
        }
        self.write(record)
    }
}
