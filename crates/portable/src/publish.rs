//! Publishing owns a frozen project snapshot. The window can keep accepting
//! input while the shared exporter renders and verifies its staging folder.
use crate::model::Scene;
use luma_core::Result;
use luma_io::{ExportProfile, Media};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
};

impl Scene {
    pub fn profile(&self, format: Option<Media>) -> Result<ExportProfile> {
        let Some(format) = format else {
            return Ok(ExportProfile::runtime(None));
        };
        let mut profile = ExportProfile::images(format, self.frames, self.size);
        profile.rig = Some(self.rig().id);
        profile.clip = Some(self.clip.ok_or("Choose a clip to export")?);
        profile.skin = self.skin;
        profile.preroll_cycles = self.preroll;
        profile.audio = self.with_audio && matches!(format, Media::Mov | Media::Avi);
        profile.validate()?;
        Ok(profile)
    }
}

pub struct Publish {
    cancel: Arc<AtomicBool>,
    frames: Arc<AtomicU32>,
    total: Option<u32>,
    revision: u64,
    job: JoinHandle<Result<PathBuf>>,
}
impl Publish {
    pub fn start(scene: &Scene, path: PathBuf, profile: ExportProfile) -> Result<Self> {
        let (cancel, frames) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU32::new(0)),
        );
        let (flag, progress) = (cancel.clone(), frames.clone());
        let project = scene.doc.project().clone();
        let total = profile.media.map(|_| profile.frames);
        let job = thread::Builder::new()
            .name("publish".into())
            .spawn(move || {
                luma_io::export_profile_tracked(&path, &project, &profile, &flag, &progress)?;
                Ok(path)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cancel,
            frames,
            total,
            job,
            revision: scene.doc.revision(),
        })
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
    pub fn progress(&self) -> String {
        let status = if self.cancel.load(Ordering::Relaxed) {
            "Cancelling".into()
        } else if let Some(n) = self.total {
            format!(
                "Publishing frames   {} / {n}",
                self.frames.load(Ordering::Relaxed)
            )
        } else {
            "Publishing runtime bundle".into()
        };
        format!("{status}    Revision {}", self.revision)
    }
    pub fn finished(&self) -> bool {
        self.job.is_finished()
    }
    pub fn finish(self) -> Result<PathBuf> {
        self.job.join().map_err(|_| "Export worker failed")?
    }
}
#[test]
fn freezing_an_export_and_cancelling_leave_the_editor_usable() {
    let mut scene = Scene::new(None, false).unwrap();
    let destination = std::env::temp_dir().join(luma_core::ProjectId::new().to_string());
    scene.frames = 240;
    scene.size = 640;
    let worker = Publish::start(
        &scene,
        destination.clone(),
        scene.profile(Some(Media::Png)).unwrap(),
    )
    .unwrap();
    assert!(worker.progress().contains("Revision 0"));
    worker.cancel();
    scene.add_bone().unwrap();
    while !worker.finished() {
        std::thread::yield_now();
    }
    assert!(worker.finish().unwrap_err().contains("JOB_CANCELLED"));
    assert!(!destination.exists());
    assert!(scene.dirty());
}
