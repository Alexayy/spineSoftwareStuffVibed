//! Only one document can receive a command. Switching moves the entire
//! document, including its undo stack and optimistic save preconditions.
use super::*;
use luma_core::ProjectId;

pub(crate) const MAX_DOCUMENTS: usize = 8;
pub(super) type Source = (String, String, u64);

pub(super) struct Parked {
    doc: Document,
    source: Option<Source>,
}

impl Workspace {
    pub(super) fn documents(&self) -> Value {
        let mut docs = Vec::new();
        let mut add = |doc: &Document, source: &Option<Source>, active: bool| {
            docs.push(json!({
                "document_id":doc.project().id,"revision":doc.revision(),
                "name":doc.project().name,"active":active,"dirty":doc.dirty(),
                "path":source.as_ref().map(|s|&s.0),
                "saved_revision":source.as_ref().map(|s|s.2),
                "guard":{"document_id":doc.project().id,"expected_revision":doc.revision()}
            }));
        };
        if let Some(doc) = &self.doc {
            add(doc, &self.source, true);
        }
        for other in self.parked.iter().rev() {
            add(&other.doc, &other.source, false);
        }
        json!({"documents":docs,"limit":MAX_DOCUMENTS})
    }

    pub(super) fn check_new_tab(&self, args: &Value) -> Result<()> {
        let Some(current) = &self.doc else {
            if args.get("document_id").is_some() || args.get("expected_revision").is_some() {
                return Err("NO_PROJECT".into());
            }
            return Ok(());
        };
        if args["keep_open"] != true {
            return Err("Close the active project first or supply keep_open and its guard".into());
        }
        guard(args)?.check(current)?;
        self.has_room()
    }

    fn has_room(&self) -> Result<()> {
        if self.parked.len() + 1 >= MAX_DOCUMENTS {
            return Err("DOCUMENT_LIMIT: close an open document before adding another".into());
        }
        Ok(())
    }

    fn activate(&mut self, doc: Document, source: Option<Source>) {
        let previous = std::mem::replace(&mut self.source, source);
        if let Some(doc) = self.doc.replace(doc) {
            self.parked.push(Parked {
                doc,
                source: previous,
            });
        }
    }

    pub(super) fn install(&mut self, doc: Document, source: Option<Source>) -> Result<Value> {
        let id = doc.project().id;
        if self.doc.as_ref().is_some_and(|d| d.project().id == id)
            || self.parked.iter().any(|d| d.doc.project().id == id)
        {
            return Err(
                "DOCUMENT_LOCKED: project ID already open. Switch to it or duplicate it.".into(),
            );
        }
        let summary = Snapshot::read(&doc).summary();
        self.activate(doc, source);
        Ok(summary)
    }

    pub(super) fn duplicate(&mut self, args: &Value) -> Result<Value> {
        self.has_room()?;
        let mut p = self.active(guard(args)?)?.project().clone();
        p.id = ProjectId::new();
        p.name = args["name"].as_str().ok_or("Missing name")?.to_owned();
        self.install(Document::new(p, 0)?, None)
    }

    pub(super) fn switch(&mut self, args: &Value) -> Result<Value> {
        let current = self.active(guard(args)?)?;
        let id: ProjectId =
            serde_json::from_value(args["target_document_id"].clone()).map_err(err)?;
        if current.project().id == id {
            return Ok(Snapshot::read(current).summary());
        }
        let index = self
            .parked
            .iter()
            .position(|d| d.doc.project().id == id)
            .ok_or("ENTITY_NOT_FOUND: target document is closed")?;
        let Parked { doc, source } = self.parked.remove(index);
        let summary = Snapshot::read(&doc).summary();
        self.activate(doc, source);
        Ok(summary)
    }

    pub(super) fn close(&mut self, args: &Value) -> Result<Value> {
        let doc = self.active(guard(args)?)?;
        if doc.dirty() && args["discard"] != true {
            return Err("UNSAVED_CHANGES".into());
        }
        let mut result =
            json!({"document_id":doc.project().id,"revision":doc.revision(),"closed":true});
        if let Some(Parked { doc, source }) = self.parked.pop() {
            result["active_guard"] =
                json!({"document_id":doc.project().id,"expected_revision":doc.revision()});
            self.doc = Some(doc);
            self.source = source;
        } else {
            self.doc = None;
            self.source = None;
        }
        Ok(result)
    }
}

impl Workspace {
    pub(super) fn retarget(&mut self, a: &Value) -> Result<Value> {
        use luma_document::{Command, library};
        let source_guard = Guard {
            document_id: serde_json::from_value(a["source_document_id"].clone()).map_err(err)?,
            expected_revision: a["source_revision"]
                .as_u64()
                .ok_or("Missing source revision")?,
        };
        let target = self.doc.as_ref().ok_or("NO_PROJECT")?;
        guard(a)?.check(target)?;
        let source = self
            .parked
            .iter()
            .map(|d| &d.doc)
            .find(|d| d.project().id == source_guard.document_id)
            .ok_or("ENTITY_NOT_FOUND: select another open document as the source")?;
        source_guard.check(source)?;
        let src = source
            .project()
            .rig(serde_json::from_value(a["source_rig"].clone()).map_err(err)?)?;
        let source_clip = serde_json::from_value(a["source_clip"].clone()).map_err(err)?;
        let dst = selection(a)?.rig(target.project())?;
        let data = library::export_clip_with_audio(src, source_clip, luma_io::audio::from_pcm)?;
        let op = library::import_clip_with_audio(
            dst,
            &data,
            a["name"]
                .as_str()
                .ok_or("Missing destination clip name")?
                .into(),
            luma_io::audio::from_pcm,
        )?;
        let Command::AddClip { rig, clip } = &op else {
            return Err("Expected a clip edit".into());
        };
        let dry = a["dry_run"] == true;
        let mut report = json!({"document_id":target.project().id,"source_document_id":source.project().id,
            "source_revision":source.revision(),"source_clip":source_clip,"rig":rig,"clip":clip.id,
            "events":clip.events.len(),"tracks":clip.tracks.len(),"duration":clip.duration,"dry_run":dry});
        if dry {
            report["draft"] = json!(clip);
        }
        let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
        doc.apply(doc.revision(), &[op], dry)?;
        report["revision"] = json!(doc.revision());
        Ok(report)
    }

    pub(super) fn reimport(&mut self, a: &Value) -> Result<Value> {
        let id: luma_core::AssetId = serde_json::from_value(a["asset"].clone()).map_err(err)?;
        let name = a["path"].as_str().ok_or("Missing path")?;
        let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
        guard(a)?.check(doc)?;
        let old = doc
            .project()
            .assets
            .iter()
            .find(|v| v.id == id)
            .ok_or("Unknown asset")?;
        let psd = a["layer"].as_str();
        let data = if psd.is_some() {
            self.path(name, &["psd"])?;
            self.read(name, luma_io::MAX_PSD_BYTES)?
        } else {
            self.path(name, &["png", "jpg", "jpeg"])?;
            self.read(name, MAX_PAGE)?
        };
        let hash = digest(&data);
        let dry = a["dry_run"] == true;
        if !dry && a["source_sha256"] != hash {
            return Err(
                "REVISION_CONFLICT: preview with dry_run and pass the returned source_sha256"
                    .into(),
            );
        }
        let (mut asset, mut warnings) = if let Some(layer) = psd {
            let art = luma_io::import_psd_bytes(&data)?;
            let mut matches = art.layers.into_iter().filter(|v| v.asset.name == layer);
            let selected = matches
                .next()
                .ok_or("ENTITY_NOT_FOUND: PSD layer missing")?;
            if matches.next().is_some() {
                return Err("NAME_AMBIGUOUS: multiple PSD layers have this name".into());
            }
            (selected.asset, art.warnings)
        } else {
            (import_image_bytes(&data, name)?, Vec::new())
        };
        let resize = (old.width, old.height) != (asset.width, asset.height);
        if resize {
            warnings.push("Artwork dimensions changed. Existing geometry and normalized UVs will be preserved.".into());
            if !dry && a["allow_resize"] != true {
                return Err("INVALID_ARGUMENT: dimensions changed. Set allow_resize after reviewing the dry run".into());
            }
        }
        asset.id = old.id;
        asset.name.clone_from(&old.name);
        let mut report = json!({"document_id":doc.project().id,"asset":id,"path":name,"dry_run":dry,
            "source_sha256":hash,"old_size":[old.width,old.height],"new_size":[asset.width,asset.height],
            "warnings":warnings,"requires_resize":resize});
        let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
        doc.apply(
            doc.revision(),
            &[luma_document::Command::ReplaceAsset { asset }],
            dry,
        )?;
        report["revision"] = json!(doc.revision());
        Ok(report)
    }
}
