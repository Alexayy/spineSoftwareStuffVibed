//! Turn one PNG and traced masks into a single, registered document edit.
use super::{Workspace, digest, err, guard, selection};
use image::{ImageFormat, ImageReader};
use luma_core::{Asset, AssetId, Attachment, AttachmentId, Result, Shape, SlotId, Transform};
use luma_document::Command;
use luma_runtime::{MAX_PAGE, MAX_PIXELS, MAX_SIDE};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Cursor};

impl Workspace {
    pub(super) fn import_cutout(&mut self, path: &str, args: &Value) -> Result<Value> {
        let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
        let current = guard(args)?;
        current.check(doc)?;
        let dry_run = args["dry_run"].as_bool().ok_or("Missing dry_run")?;
        let project = doc.project();
        let (rig, bone) = crate::import_target(
            project,
            selection(args)?.rig,
            serde_json::from_value(args["bone"].clone()).map_err(err)?,
        )?;
        let parts = args["parts"].as_array().ok_or("Missing parts")?;
        let mut names: BTreeSet<_> = project
            .rig(rig)?
            .slots
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        for part in parts {
            let name = part["name"].as_str().ok_or("Missing part name")?;
            if !names.insert(name) {
                return Err(format!("NAME_AMBIGUOUS: Slot {name:?} already exists"));
            }
        }
        if project.assets.len() + parts.len() > 4096 {
            return Err("Cutout would exceed the 4096 asset limit".into());
        }
        self.path(path, &["png"])?;
        let bytes = self.read(path, MAX_PAGE)?;
        let hash = digest(&bytes);
        if args
            .get("source_sha256")
            .is_some_and(|expected| expected != &hash)
        {
            return Err("REVISION_CONFLICT: PNG changed since preview".into());
        }
        let (width, height) = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png)
            .into_dimensions()
            .map_err(err)?;
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err("Source PNG exceeds 4096 pixels per side".into());
        }
        let (cutouts, coverage) = crate::cutout::split(&bytes, &args["parts"])?;
        let mut pixels: u64 = project
            .assets
            .iter()
            .map(|a| u64::from(a.width) * u64::from(a.height))
            .sum();
        let mut layers = Vec::with_capacity(cutouts.len());
        let mut commands = Vec::with_capacity(cutouts.len() * 2);
        let mut repaired_pixels = 0u64;
        for (name, crop, x, y, repaired) in cutouts {
            let (w, h) = crop.dimensions();
            pixels += u64::from(w) * u64::from(h);
            if pixels > MAX_PIXELS {
                return Err("Cutout would exceed the project pixel budget".into());
            }
            let asset = Asset {
                id: AssetId::new(),
                width: w,
                height: h,
                name: name.clone(),
                pixels: crop.into_raw().into(),
            };
            let slot = SlotId::new();
            let attachment = AttachmentId::new();
            repaired_pixels += repaired;
            layers.push(json!({
                "name":name,"asset":asset.id,"slot":slot,"attachment":attachment,
                "rect":[x,y,w,h],"repaired_pixels":repaired
            }));
            let shape = Shape::Region {
                asset: asset.id,
                width: f64::from(w),
                height: f64::from(h),
            };
            commands.push(Command::Import {
                rig,
                bone,
                asset,
                slot,
                attachment,
            });
            // Keep half-pixel centers for odd dimensions. Luma's local Y points up.
            let transform = Transform {
                x: f64::from(x) + (f64::from(w) - f64::from(width)) * 0.5,
                y: (f64::from(height) - f64::from(h)) * 0.5 - f64::from(y),
                ..Default::default()
            };
            commands.push(Command::PutAttachment {
                rig,
                attachment: Attachment {
                    id: attachment,
                    slot,
                    name,
                    transform,
                    shape,
                },
            });
        }
        let doc = self.active(current)?;
        doc.apply(doc.revision(), &commands, dry_run)?;
        Ok(json!({
            "document_id":doc.project().id,"revision":doc.revision(),"dry_run":dry_run,
            "rig":rig,"bone":bone,"width":width,"height":height,"source_sha256":hash,
            "layer_count":layers.len(),"layers":layers,"repaired_pixels":repaired_pixels,
            "coverage":coverage
        }))
    }
}
