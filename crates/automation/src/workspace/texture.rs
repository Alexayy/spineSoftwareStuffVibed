//! Independent of the open project. Always write a new registered source.
use super::{Workspace, digest, err};
use image::{ImageFormat, ImageReader};
use luma_core::Result;
use luma_runtime::{MAX_PAGE, MAX_SIDE};
use serde_json::{Value, json};
use std::io::Cursor;

impl Workspace {
    pub(super) fn clean_texture(&self, path: &str, args: &Value) -> Result<Value> {
        let dry = args["dry_run"].as_bool().ok_or("Missing dry_run")?;
        let destination = args["destination"]
            .as_str()
            .ok_or("Missing PNG destination")?;
        self.path(path, &["png"])?;
        let output = self.path(destination, &["png"])?;
        if self.output_exists(destination)? {
            return Err("OUTPUT_EXISTS".into());
        }
        let bytes = self.read(path, MAX_PAGE)?;
        let hash = digest(&bytes);
        match args.get("source_sha256") {
            None if !dry => {
                return Err("Run clean_texture with dry_run first and supply source_sha256".into());
            }
            Some(v) if v != &hash => {
                return Err("REVISION_CONFLICT: PNG changed since preview".into());
            }
            _ => (),
        }
        let (w, h) = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png)
            .into_dimensions()
            .map_err(err)?;
        if w > MAX_SIDE || h > MAX_SIDE {
            return Err("Source PNG exceeds 4096 pixels per side".into());
        }
        let source = luma_runtime::decode(&bytes, ImageFormat::Png)?;
        let (clean, mut report) = crate::cutout::cleanup::recover(&source, args)?;
        let result = digest(&luma_io::png(&clean)?);
        if !dry {
            luma_io::save_png(&output, &clean)?;
        }
        report["source_sha256"] = json!(hash);
        report["output_sha256"] = json!(result);
        report["path"] = json!(path);
        report["destination"] = json!(destination);
        report["dry_run"] = json!(dry);
        Ok(report)
    }
}
