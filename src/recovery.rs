//! Workspace-local recovery metadata. Paths are never embedded in an exported rig.
use crate::{
    Shared,
    dock::save_json,
    files,
    panels::*,
    session::{Request, State},
};
use gtk::{ApplicationWindow, glib, prelude::*};
use luma_core::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_owned())
}
fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    let m = p.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}
fn recent() -> Vec<PathBuf> {
    read_json(&files::data_dir().join("recent.json")).unwrap_or_default()
}
pub fn remember(path: &Path) {
    let path = absolute(path);
    let mut list = recent();
    list.retain(|p| p != &path);
    list.insert(0, path);
    list.truncate(16);
    if let Err(e) = save_json("recent.json", &list) {
        eprintln!("Recent projects: {e}")
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Info {
    version: u8,
    project: ProjectId,
    revision: u64,
    disk_revision: u64,
    original: Option<PathBuf>,
    created: u64,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn snapshot(dir: &Path, project: &Project, info: &Info) -> Result<PathBuf> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("snapshot.rigproj");
    luma_io::save(&path, project, info.revision, true)?;
    let data = serde_json::to_vec(info).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{}.tmp", ProjectId::new()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    use std::io::Write;
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, dir.join("info.json")))
        .map_err(|e| e.to_string())?;
    Ok(path)
}
pub struct Autosave {
    directory: PathBuf,
    last: Instant,
    saved: Option<u64>,
    worker: Option<mpsc::Receiver<Result<u64>>>,
}
impl Autosave {
    pub fn new() -> Self {
        Self {
            directory: files::recovery_dir().join(ProjectId::new().to_string()),
            last: Instant::now(),
            saved: None,
            worker: None,
        }
    }
    pub fn poll(&mut self, s: &mut State) {
        if let Some(rx) = &self.worker {
            match rx.try_recv() {
                Ok(Ok(rev)) => self.saved = Some(rev),
                Ok(Err(e)) => s.status = format!("Error   Recovery snapshot failed. {e}"),
                Err(mpsc::TryRecvError::Disconnected) => {
                    s.status = "Error   Recovery worker stopped".into()
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
            self.worker = None;
        }
        // Only retire a snapshot owned by this window after its manual save
        // completed. Never clean other windows' or recovered projects' files.
        if self.saved.is_some_and(|v| v <= s.disk_revision) && s.file.is_some() && !s.doc.dirty() {
            for name in ["snapshot.rigproj", "snapshot.rigproj.bak", "info.json"] {
                let _ = fs::remove_file(self.directory.join(name));
            }
            let _ = fs::remove_dir(&self.directory);
            self.saved = None;
        }
        if self.last.elapsed().as_secs() < s.view.recovery_interval.max(15) {
            return;
        }
        self.last = Instant::now();
        let revision = s.doc.revision();
        if self.saved == Some(revision) || !s.doc.dirty() {
            return;
        }
        let p = s.doc.project().clone();
        let info = Info {
            version: 1,
            project: p.id,
            revision,
            disk_revision: s.disk_revision,
            original: s.file.as_deref().map(absolute),
            created: now(),
        };
        let path = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(snapshot(&path, &p, &info).map(|_| revision));
        });
    }
}
#[derive(Debug)]
struct Candidate {
    path: PathBuf,
    name: String,
    detail: String,
    created: u64,
}
fn inspect(path: PathBuf) -> Result<Option<Candidate>> {
    let meta = path
        .parent()
        .and_then(|p| read_json::<Info>(&p.join("info.json")));
    let (project, rev) = luma_io::load(&path)?;
    let meta = meta.filter(|m| m.version == 1 && m.project == project.id && m.revision == rev);
    let created = meta.as_ref().map_or(0, |v| v.created);
    let mut detail = String::from("Original project unavailable");
    if let Some(m) = meta
        && let Some(original) = m.original
        && original.is_absolute()
        && original.extension().is_some_and(|ext| ext == "rigproj")
    {
        let label = original.file_name().unwrap_or_default().to_string_lossy();
        detail = match luma_io::load(&original) {
            Ok((other, r)) if other.id == project.id => {
                // A second window may have saved a higher revision of the
                // same project on a divergent branch. Only identical content
                // proves that this session has nothing left to recover.
                if other == project {
                    return Ok(None);
                }
                if r > rev {
                    format!("{label} has newer, different edits at r{r}")
                } else if r == m.disk_revision && rev > r {
                    format!("{label} saved at r{r}")
                } else {
                    format!("{label} also changed at r{r}")
                }
            }
            Ok(_) => format!("Different project at {label}"),
            Err(_) => format!("Missing or unreadable original {label}"),
        };
    }
    Ok(Some(Candidate {
        path,
        name: format!("{}   r{rev}", project.name),
        detail,
        created,
    }))
}
fn scan(dir: &Path) -> Vec<Candidate> {
    let mut items = vec![];
    let Ok(entries) = fs::read_dir(dir) else {
        return items;
    };
    for entry in entries.flatten().take(256) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let p = entry.path();
        let path = if kind.is_dir()
            && entry
                .file_name()
                .to_string_lossy()
                .parse::<ProjectId>()
                .is_ok()
        {
            p.join("snapshot.rigproj")
        } else if kind.is_file() && p.extension().is_some_and(|e| e == "rigproj") {
            p
        } else {
            continue;
        };
        // Also check the previous backup if the primary entry is absent.
        // The project reader accepts regular files only.
        match inspect(path.clone()) {
            Ok(Some(item)) => items.push(item),
            Ok(None) => (),
            Err(_) => {
                let backup = path.with_extension("rigproj.bak");
                if let Ok(Some(mut item)) = inspect(backup) {
                    item.detail = "Latest snapshot unreadable. Showing previous backup".into();
                    items.push(item)
                }
            }
        }
    }
    items.sort_by_key(|v| std::cmp::Reverse(v.created));
    items
}
pub fn projects(win: &ApplicationWindow, st: &Shared, bar: &gtk::Box, startup: bool) {
    let menu = gtk::MenuButton::builder().label("Projects").build();
    let popup = gtk::Popover::new();
    let body = column();
    body.add_css_class("sidebar");
    let actions = row();
    crate::file_button(&actions, st, "Save copy", Request::SaveCopy);
    crate::file_button(&actions, st, "Browse recovery", Request::Recover);
    body.append(&actions);
    title(&body, "RECENT PROJECTS");
    let list = column();
    body.append(&list);
    let weak = win.downgrade();
    let state = st.clone();
    let pop = popup.downgrade();
    popup.connect_show(move |_| {
        clear(&list);
        let paths = recent();
        if paths.is_empty() {
            list.append(&text("No recent projects"));
        }
        for path in paths {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('\0', "");
            let b = gtk::Button::with_label(&name);
            b.set_tooltip_text(Some(&path.to_string_lossy().replace('\0', "")));
            let w = weak.clone();
            let s = state.clone();
            let p = pop.clone();
            b.connect_clicked(move |_| {
                if let Some(p) = p.upgrade() {
                    p.popdown()
                }
                if let Some(w) = w.upgrade() {
                    files::dispatch(&w, &s, Request::Open, path.clone())
                }
            });
            list.append(&b);
        }
    });
    let recovery = column();
    body.append(&recovery);
    let scroll = crate::scroller(&body);
    scroll.set_min_content_width(355);
    scroll.set_min_content_height(300);
    scroll.set_max_content_height(540);
    scroll.set_propagate_natural_height(true);
    popup.set_child(Some(&scroll));
    menu.set_popover(Some(&popup));
    bar.append(&menu);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(scan(&files::recovery_dir()));
    });
    let w = win.downgrade();
    let state = st.clone();
    glib::timeout_add_local(Duration::from_millis(175), move || {
        let Some(win) = w.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let items = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(_) => return glib::ControlFlow::Break,
        };
        if !items.is_empty() {
            title(&recovery, "RECOVERY   /   OPEN A COPY");
            menu.set_label(&format!("Projects  •  {}", items.len()));
            for item in items {
                let b = gtk::Button::new();
                let labels = column();
                labels.append(&text(&item.name));
                labels.append(&text(&item.detail));
                if item.created > 0
                    && let Ok(date) = glib::DateTime::from_unix_local(item.created as i64)
                    && let Ok(display) = date.format("%Y-%m-%d   %H:%M")
                {
                    labels.append(&text(&display));
                }
                b.set_child(Some(&labels));
                let weak = win.downgrade();
                let st = state.clone();
                let p = popup.downgrade();
                b.connect_clicked(move |_| {
                    if let Some(p) = p.upgrade() {
                        p.popdown()
                    }
                    if let Some(w) = weak.upgrade() {
                        files::dispatch(&w, &st, Request::Recover, item.path.clone())
                    }
                });
                recovery.append(&b);
            }
            if startup && win.is_visible() {
                popup.popup()
            }
        }
        glib::ControlFlow::Break
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_compares_contents_and_preserves_the_manual_file() -> Result<()> {
        let root = std::env::temp_dir().join(ProjectId::new().to_string());
        fs::create_dir(&root).unwrap();
        let orig = root.join("manual.rigproj");
        let dir = root.join("recovery");
        let session = dir.join(ProjectId::new().to_string());
        let mut p = luma_document::blank("Original");
        luma_io::save(&orig, &p, 1, false)?;
        let mut info = Info {
            version: 1,
            project: p.id,
            revision: 2,
            disk_revision: 1,
            created: 1234,
            original: Some(orig.clone()),
        };
        p.name = "Recovered".into();
        let path = snapshot(&session, &p, &info)?;
        assert_eq!(scan(&dir).len(), 1);
        assert_eq!(luma_io::load(&orig)?.0.name, "Original");
        info.revision = 3;
        p.name = "Changed".into();
        snapshot(&session, &p, &info)?;
        fs::write(path, b"torn").unwrap();
        let fallback = scan(&dir);
        assert_eq!(fallback.len(), 1);
        assert!(fallback[0].name.contains("Recovered"));
        fs::remove_file(session.join("snapshot.rigproj")).unwrap();
        let previous = scan(&dir);
        assert_eq!(previous.len(), 1);
        assert!(previous[0].name.contains("Recovered"));
        snapshot(&session, &p, &info)?;
        luma_io::save_checked(&orig, &p, 3, 1)?;
        assert!(scan(&dir).is_empty());
        p.name = "Concurrent edits".into();
        luma_io::save_checked(&orig, &p, 4, 3)?;
        let divergent = scan(&dir);
        assert_eq!(divergent.len(), 1);
        assert!(divergent[0].detail.contains("newer, different edits at r4"));
        assert_eq!(luma_io::load(&divergent[0].path)?.0.name, "Changed");
        fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}
