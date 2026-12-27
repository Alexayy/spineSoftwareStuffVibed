//! A recoverable job persists an export recipe and exact saved-file identity.
//! A worker holds the file lock until it completes. OS release after process
//! death makes the recipe visible to a new session. Never run on discovery.
use super::*;
use luma_core::ProjectId;
use serde::{Deserialize, Serialize};
use std::io::Write;

const PREFIX: &str = ".luma-export-";
const MAX_RECORD: usize = 64 << 10;
const MAX_RECORDS: usize = 64;

fn filename(id: Uuid) -> String {
    format!("{PREFIX}{id}.json")
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    job_id: Uuid,
    document_id: ProjectId,
    revision: u64,
    source: String,
    source_sha256: String,
    path: String,
    profile: ExportProfile,
}

pub(super) struct Journal {
    path: PathBuf,
    _lock: File,
}

impl Journal {
    pub(super) fn clear(self) -> Result<()> {
        fs::remove_file(&self.path).map_err(err)
    }
}

struct Interrupted {
    journal: Journal,
    record: Record,
    token: String,
    output_exists: bool,
}

impl Interrupted {
    fn report(&self) -> Value {
        let r = &self.record;
        json!({
            "state":"interrupted","job_id":r.job_id,"document_id":r.document_id,
            "revision":r.revision,"source":r.source,"source_sha256":r.source_sha256,
            "path":r.path,"output_exists":self.output_exists,"profile":r.profile,
            "recovery_token":self.token,"recoverable":true
        })
    }

    fn confirm(&self, a: &Value) -> Result<()> {
        if a["recovery_token"] != self.token {
            return Err(
                "RECOVERY_CONFLICT: review the current job and pass its recovery_token".into(),
            );
        }
        Ok(())
    }
}

impl Workspace {
    pub(super) fn verified_source(&self, snapshot: &Snapshot) -> Result<&documents::Source> {
        let source = self
            .source
            .as_ref()
            .filter(|s| !snapshot.dirty && s.2 == snapshot.revision)
            .ok_or("UNSAVED_CHANGES: recoverable exports require a saved revision")?;
        self.path(&source.0, &["rigproj"])?;
        if digest(&self.read(&source.0, MAX_PROJECT)?) != source.1 {
            return Err("REVISION_CONFLICT: the saved file changed on disk".into());
        }
        Ok(source)
    }

    pub(super) fn create_journal(
        &self,
        job_id: Uuid,
        output: &str,
        snapshot: &Snapshot,
        profile: &ExportProfile,
    ) -> Result<Journal> {
        let (source, source_sha256, _) = self.verified_source(snapshot)?;
        let bytes = serde_json::to_vec(&Record {
            version: 1,
            job_id,
            document_id: snapshot.project.id,
            revision: snapshot.revision,
            source: source.clone(),
            source_sha256: source_sha256.clone(),
            path: output.to_owned(),
            profile: profile.clone(),
        })
        .map_err(err)?;
        if bytes.len() > MAX_RECORD {
            return Err("Recovery record exceeds quota".into());
        }
        let path = self.root.join(filename(job_id));
        let mut opts = File::options();
        opts.create_new(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path).map_err(err)?;
        let write = file.try_lock().map_err(err).and_then(|()| {
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(err)
        });
        if let Err(message) = write {
            let _ = fs::remove_file(&path);
            return Err(message);
        }
        Ok(Journal { path, _lock: file })
    }

    fn interrupted(&self, id: Uuid) -> Result<Interrupted> {
        // The reserved filename is derived solely from a parsed UUID. Do
        // not pass an input path from the client or manifest to open_root.
        let name = filename(id);
        let path = self.root.join(&name);
        let invalid = "JOB_UNAVAILABLE: no valid recovery record for this job";
        if !path
            .symlink_metadata()
            .is_ok_and(|m| ordinary(&m) && m.len() <= MAX_RECORD as u64)
        {
            return Err(invalid.into());
        }
        let mut file = self.open_root(&name).map_err(|_| invalid)?;
        file.try_lock()
            .map_err(|_| "DOCUMENT_LOCKED: export owned by another session")?;
        if !ordinary(&file.metadata().map_err(err)?) {
            return Err(invalid.into());
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_RECORD as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        if bytes.len() > MAX_RECORD {
            return Err(invalid.into());
        }
        let r: Record = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
        if r.version != 1
            || r.job_id != id
            || r.source_sha256.len() != 64
            || !r.source_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid.into());
        }
        // Treat disk data as untrusted. Repeat current profile and path
        // policies, even when this record came from an older server.
        Self::check_profile(&r.profile)?;
        self.path(&r.source, &["rigproj"])?;
        let output_exists = self.output_exists(&r.path)?;
        Ok(Interrupted {
            record: r,
            token: digest(&bytes),
            output_exists,
            journal: Journal { path, _lock: file },
        })
    }

    pub(super) fn list_jobs(&mut self) -> Result<Value> {
        let mut jobs = Vec::new();
        let active = self.job.as_mut().map(|job| {
            let report = job.poll(false);
            let id = report["job_id"].clone();
            jobs.push(report);
            id
        });
        let mut truncated = false;
        for (scanned, entry) in fs::read_dir(&self.root).map_err(err)?.enumerate() {
            if scanned == list::SCAN_LIMIT || jobs.len() >= MAX_RECORDS {
                truncated = true;
                break;
            }
            let name = entry.map_err(err)?.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|n| n.strip_prefix(PREFIX))
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| n.parse::<Uuid>().ok())
            else {
                continue;
            };
            if name != filename(id).as_str() || active.as_ref() == Some(&json!(id)) {
                continue;
            }
            if let Ok(job) = self.interrupted(id) {
                jobs.push(job.report());
            }
        }
        Ok(json!({"jobs":jobs,"truncated":truncated,"scan_limit":list::SCAN_LIMIT}))
    }

    pub(super) fn job_status(&mut self, a: &Value, cancel: bool) -> Result<Value> {
        let id: Uuid = serde_json::from_value(a["job_id"].clone()).map_err(err)?;
        if let Some(job) = self
            .job
            .as_mut()
            .filter(|job| job.report["job_id"] == json!(id))
        {
            return Ok(job.poll(cancel));
        }
        let job = self.interrupted(id)?;
        if !cancel {
            return Ok(job.report());
        }
        job.confirm(a)?;
        job.journal.clear()?;
        Ok(json!({"job_id":id,"state":"cancelled","path":job.record.path,"recoverable":false}))
    }

    pub(super) fn recover_job(&mut self, a: &Value) -> Result<Value> {
        let id: Uuid = serde_json::from_value(a["job_id"].clone()).map_err(err)?;
        let snapshot = Snapshot::read(self.active(guard(a)?)?);
        self.check_idle()?;
        let job = self.interrupted(id)?;
        job.confirm(a)?;
        let r = job.record;
        let source = self.verified_source(&snapshot)?;
        if r.document_id != snapshot.project.id
            || snapshot.revision != r.revision
            || source.0 != r.source
            || source.1 != r.source_sha256
        {
            return Err("REVISION_CONFLICT: open the exact saved source shown by job_get".into());
        }
        if job.output_exists {
            return Err(
                "OUTPUT_EXISTS: verify the existing output before retiring this record".into(),
            );
        }
        let path = self.path(&r.path, &[])?;
        self.start_job(
            &json!({"path":r.path}),
            path,
            snapshot,
            r.profile,
            Some((id, job.journal)),
        )
    }
}
