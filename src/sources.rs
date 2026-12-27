//! Per-window external artwork links. A project can never start a watch or
//! choose a path. Only an explicit local image import or relink can do so.
pub(crate) mod library;
use crate::{
    Shared,
    panels::*,
    session::{Request, State},
};
use gtk::{Box as Panel, gio, prelude::*};
use luma_core::*;
use std::{cell::Cell, path::Path, rc::Rc};
#[derive(Clone)]
pub struct Stamp {
    pub modified: Option<std::time::SystemTime>,
    pub digest: String,
}
impl Stamp {
    pub fn description(&self) -> String {
        let date = self
            .modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|t| gtk::glib::DateTime::from_unix_local(t.as_secs() as i64).ok())
            .and_then(|date| date.format("%Y-%m-%d %H:%M:%S %Z").ok())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Unavailable".into());
        format!("Source modified {date}\nSHA-256 {}", self.digest)
    }
}
pub struct Source {
    stamp: Stamp,
    pub path: std::path::PathBuf,
    changed: Rc<Cell<bool>>,
    missing: Rc<Cell<bool>>,
    monitor: Option<gio::FileMonitor>,
}
impl Drop for Source {
    fn drop(&mut self) {
        if let Some(m) = &self.monitor {
            m.cancel();
        }
    }
}
impl Source {
    pub fn new(path: &Path, stamp: Stamp) -> Self {
        let modified = std::fs::metadata(path);
        let missing = Rc::new(Cell::new(modified.is_err()));
        let changed = Rc::new(Cell::new(
            missing.get() || modified.and_then(|m| m.modified()).ok() != stamp.modified,
        ));
        let monitor = gio::File::for_path(path)
            .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
            .ok();
        if let Some(m) = &monitor {
            m.set_rate_limit(350);
            let flag = changed.clone();
            let absent = missing.clone();
            m.connect_changed(move |_, _, _, event| {
                use gio::FileMonitorEvent::*;
                match event {
                    Deleted | Moved | MovedOut | Unmounted | Renamed => absent.set(true),
                    Created | Changed | MovedIn | ChangesDoneHint => absent.set(false),
                    _ => {}
                }
                flag.set(true)
            });
        }
        Self {
            path: path.to_owned(),
            stamp,
            changed,
            missing,
            monitor,
        }
    }
}
pub fn poll(s: &mut State) {
    for (id, source) in &s.sources {
        if source.changed.replace(false) && s.doc.project().assets.iter().any(|a| a.id == *id) {
            s.changed_art.insert(*id);
            s.status = if source.missing.get() {
                format!(
                    "Missing source {}. Embedded artwork retained. Use Link to reconnect.",
                    source.path.display()
                )
            } else {
                "Source artwork changed. Use Reload in Rig → Assets to accept.".into()
            };
            s.rebuild = true;
        }
    }
}
pub fn controls(line: &Panel, st: &Shared, s: &State, id: AssetId) {
    let setup = s.clip.is_none();
    if let Some(source) = s.sources.get(&id) {
        let name = if source.missing.get() {
            "Missing"
        } else if s.changed_art.contains(&id) {
            "Reload •"
        } else {
            "Reload"
        };
        let reload = crate::file_button(line, st, name, Request::RefreshAsset(id));
        reload.set_sensitive(setup && !source.missing.get());
        reload.set_tooltip_text(Some(&format!(
            "{}\n{}\n{}",
            source.path.display(),
            source.stamp.description(),
            if source.monitor.is_some() {
                "Watching for changes"
            } else {
                "Manual refresh only"
            }
        )));
        button(line, st, "×", move |s| {
            s.sources.remove(&id);
            s.changed_art.remove(&id);
            s.refresh();
            Ok(())
        })
        .set_tooltip_text(Some("Stop watching and keep the embedded artwork"));
    }
    let link = crate::file_button(line, st, "Link", Request::LinkAsset(id));
    link.set_sensitive(setup);
    link.set_tooltip_text(Some("Replace pixels from a PNG or JPEG, preserve geometry and watch this file during this session"));
}
