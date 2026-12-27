//! Keep at most one last good checkpoint per running editor. A failed write
//! never removes its predecessor. A crash leaves only complete published files
//! visible to the recovery picker, with a unique name for every writer.
use crate::model::Scene;
use luma_core::{ProjectId, Result};
use std::{
    path::PathBuf,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub struct Recovery {
    pub folder: PathBuf,
    checkpoint: Option<(u64, PathBuf)>,
    writer: Option<JoinHandle<Result<(u64, PathBuf)>>>,
    last: Instant,
}
impl Recovery {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            checkpoint: None,
            writer: None,
            last: Instant::now(),
        }
    }
    fn finish(&mut self) -> Result<()> {
        if let Some(writer) = self.writer.take() {
            let next = writer.join().map_err(|_| "Recovery writer failed")??;
            if let Some((_, old)) = self.checkpoint.replace(next) {
                std::fs::remove_file(old).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    pub fn clear(&mut self) {
        let _ = self.finish();
        if let Some((_, path)) = self.checkpoint.take() {
            let _ = std::fs::remove_file(path);
        }
        self.last = Instant::now();
    }
    pub fn poll(&mut self, scene: &Scene) -> Result<()> {
        if self.writer.as_ref().is_some_and(|w| !w.is_finished()) {
            return Ok(());
        }
        self.finish()?;
        if self.last.elapsed() < Duration::from_secs(60) {
            return Ok(());
        }
        self.last = Instant::now();
        let rev = scene.doc.revision();
        if !scene.dirty() {
            self.clear();
            return Ok(());
        }
        if self.checkpoint.as_ref().is_some_and(|(old, _)| *old == rev) {
            return Ok(());
        }
        std::fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
        let name: String = scene
            .doc
            .project()
            .name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ')
            .take(36)
            .collect();
        let path = self
            .folder
            .join(format!("Luma {name} r{rev} {}.rigproj", ProjectId::new()));
        let project = scene.doc.project().clone();
        self.writer = Some(
            thread::Builder::new()
                .name("recovery".into())
                .spawn(move || {
                    luma_io::save(&path, &project, rev, false)?;
                    Ok((rev, path))
                })
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
}
#[test]
fn recovery_rolls_forward_and_never_overwrites_opened_file() {
    let folder = std::env::temp_dir().join(ProjectId::new().to_string());
    let mut r = Recovery::new(folder.clone());
    let mut scene = Scene::new(None, true).unwrap();
    for i in 1..=2 {
        scene.add_bone().unwrap();
        r.last -= Duration::from_secs(62);
        r.poll(&scene).unwrap();
        r.finish().unwrap();
        assert_eq!(r.checkpoint.as_ref().unwrap().0, i);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }
    let path = r.checkpoint.as_ref().unwrap().1.clone();
    let copy = Scene::recover(path.clone()).unwrap();
    assert!(copy.dirty() && copy.source.is_none());
    assert_eq!(copy.doc.project(), scene.doc.project());
    r.clear();
    assert!(!path.exists());
    std::fs::remove_dir_all(folder).unwrap();
}
