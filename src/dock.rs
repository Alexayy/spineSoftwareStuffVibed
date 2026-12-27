//! Per-window dock group. Tab names are stable identifiers in layout JSON.
use super::*;
use gtk::{Notebook, Widget, Window};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub middle: i32,
    pub timeline: i32,
    order: [Vec<String>; 3],
    active: [u32; 3],
    float_width: i32,
    float_height: i32,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            width: 1420,
            height: 900,
            left: 245,
            middle: 850,
            timeline: 535,
            order: [
                vec!["Rig".into(), "Browse".into(), "History".into()],
                vec!["Inspector".into(), "Keys".into(), "View".into()],
                vec![],
            ],
            active: [0; 3],
            float_width: 365,
            float_height: 625,
        }
    }
}
impl Layout {
    pub fn load() -> Self {
        let mut v: Self = std::fs::read(files::data_dir().join("layout.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        v.width = v.width.clamp(860, 8192);
        v.height = v.height.clamp(540, 8192);
        v
    }
}
fn presets() -> BTreeMap<String, Layout> {
    std::fs::read(files::data_dir().join("presets.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub fn save_json<T: Serialize>(name: &str, value: &T) -> Result<()> {
    let dir = files::data_dir();
    let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{}.tmp", ProjectId::new()));
    let result = (|| {
        use std::io::Write;
        let mut file = std::fs::File::create_new(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, dir.join(name))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result.map_err(|e: std::io::Error| e.to_string())
}
#[derive(Clone)]
pub struct Dock {
    books: [Notebook; 3],
    floating: Window,
    splits: [gtk::Paned; 3],
}
fn add(n: &Notebook, w: &Widget, label: &str) {
    n.append_page(w, Some(&gtk::Label::new(Some(label))));
    n.set_tab_reorderable(w, true);
    n.set_tab_detachable(w, true);
}
fn take(n: &Notebook, index: u32) -> Option<(String, Widget)> {
    let w = n.nth_page(Some(index))?;
    let label = n.tab_label_text(&w)?.to_string();
    n.remove_page(Some(index));
    Some((label, w))
}
fn attach_all(from: &Notebook, to: &Notebook) {
    while let Some((label, w)) = take(from, 0) {
        add(to, &w, &label);
    }
}
impl Dock {
    pub fn new(
        win: &ApplicationWindow,
        books: [Notebook; 2],
        splits: [gtk::Paned; 3],
        initial: &Layout,
    ) -> Self {
        let group = ProjectId::new().to_string();
        let floating = Window::builder()
            .title("Luma Studio   /   Panels")
            .transient_for(win)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .build();
        floating.add_css_class("luma");
        let [l, r] = books;
        let dock = Self {
            books: [l, r, Notebook::new()],
            floating,
            splits,
        };
        dock.floating.set_child(Some(&dock.books[2]));
        for book in &dock.books {
            book.set_group_name(Some(&group));
            book.set_scrollable(true);
            for i in 0..book.n_pages() {
                if let Some(w) = book.nth_page(Some(i)) {
                    book.set_tab_detachable(&w, true);
                    book.set_tab_reorderable(&w, true);
                }
            }
            let w = dock.floating.downgrade();
            let dest = dock.books[2].downgrade();
            book.connect_create_window(move |_, _| {
                let b = dest.upgrade()?;
                w.upgrade()?.present();
                Some(b)
            });
        }
        let right = dock.books[1].downgrade();
        let detached = dock.books[2].downgrade();
        dock.floating.connect_close_request(move |_| {
            if let (Some(from), Some(to)) = (detached.upgrade(), right.upgrade()) {
                attach_all(&from, &to);
            }
            glib::Propagation::Proceed
        });
        dock.restore(initial);
        dock
    }
    fn capture(&self, win: &ApplicationWindow) -> Layout {
        let [left, middle, timeline] = self.splits.each_ref().map(|p| p.position());
        Layout {
            width: win.width(),
            height: win.height(),
            left,
            middle,
            timeline,
            order: self.books.each_ref().map(|n| {
                (0..n.n_pages())
                    .filter_map(|i| {
                        n.tab_label_text(&n.nth_page(Some(i))?)
                            .map(|s| s.to_string())
                    })
                    .collect()
            }),
            active: self
                .books
                .each_ref()
                .map(|n| n.current_page().unwrap_or_default()),
            float_width: self.floating.width().max(345),
            float_height: self.floating.height().max(500),
        }
    }
    pub fn save(&self, win: &ApplicationWindow) {
        if let Err(e) = save_json("layout.json", &self.capture(win)) {
            eprintln!("Layout save failed: {e}")
        }
    }
    fn restore(&self, v: &Layout) {
        let mut pages = BTreeMap::new();
        for b in &self.books {
            while let Some((label, w)) = take(b, 0) {
                pages.insert(label, w);
            }
        }
        for (b, names) in self.books.iter().zip(&v.order) {
            for name in names {
                if let Some(w) = pages.remove(name) {
                    add(b, &w, name)
                }
            }
        }
        for (name, w) in pages {
            add(&self.books[1], &w, &name)
        }
        for (b, i) in self.books.iter().zip(v.active) {
            if b.n_pages() > 0 {
                b.set_current_page(Some(i.min(b.n_pages() - 1)))
            }
        }
        for (p, n) in self.splits.iter().zip([v.left, v.middle, v.timeline]) {
            p.set_position(n.clamp(0, 8192))
        }
        self.floating.set_default_size(
            v.float_width.clamp(280, 4096),
            v.float_height.clamp(240, 4096),
        );
        if self.books[2].n_pages() > 0 {
            self.floating.present()
        } else {
            self.floating.set_visible(false)
        }
    }
    pub fn menu(&self, win: &ApplicationWindow, bar: &Panel, state: &Shared) {
        shortcuts::attach(&self.floating, state, None);
        let menu = gtk::MenuButton::builder().label("Layout").build();
        let popup = gtk::Popover::new();
        let body = column();
        body.add_css_class("sidebar");
        let info = text("Drag tabs across panels or out of the window.");
        info.set_ellipsize(gtk::pango::EllipsizeMode::None);
        body.append(&info);
        let line = row();
        for (i, label) in ["Float left tab", "Float right tab"]
            .into_iter()
            .enumerate()
        {
            let d = self.clone();
            button(&line, state, label, move |_| {
                let book = &d.books[i];
                let i = book.current_page().ok_or("No tab on this side")?;
                let (label, w) = take(book, i).ok_or("Select a tab first")?;
                add(&d.books[2], &w, &label);
                d.books[2].set_current_page(None);
                d.floating.present();
                Ok(())
            });
        }
        body.append(&line);
        let d = self.clone();
        button(&body, state, "Restore default layout", move |_| {
            d.restore(&Layout::default());
            Ok(())
        });
        let weak = win.downgrade();
        let keymap = gtk::Button::with_label("Keyboard shortcuts");
        keymap.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                shortcuts::open(&w)
            }
        });
        body.append(&keymap);
        title(&body, "NAMED LAYOUTS");
        let name = gtk::Entry::builder()
            .placeholder_text("Layout name")
            .max_length(64)
            .build();
        body.append(&name);
        let list = column();
        let refill = |d: &Dock, st: &Shared, list: &Panel| {
            clear(list);
            for (label, preset) in presets() {
                let d = d.clone();
                button(list, st, &label, move |_| {
                    d.restore(&preset);
                    Ok(())
                });
            }
        };
        refill(self, state, &list);
        let w = win.downgrade();
        let d = self.clone();
        let st = state.clone();
        let saved = list.clone();
        button(&body, state, "Save current layout", move |s| {
            let label = name.text().trim().to_owned();
            if label.is_empty() {
                return Err("Enter a layout name".into());
            }
            let mut map = presets();
            map.insert(
                label.clone(),
                d.capture(&w.upgrade().ok_or("Window closed")?),
            );
            save_json("presets.json", &map)?;
            refill(&d, &st, &saved);
            s.status = format!("Saved layout {label}");
            Ok(())
        });
        body.append(&list);
        popup.set_child(Some(&body));
        menu.set_popover(Some(&popup));
        bar.append(&menu);
    }
}
pub fn history(panel: &Panel, st: &Shared, s: &State) {
    clear(panel);
    title(
        panel,
        &format!("DOCUMENT   /   REVISION {}", s.doc.revision()),
    );
    let line = row();
    button(&line, st, "Undo", |s| s.history(false)).set_sensitive(s.doc.can_undo());
    button(&line, st, "Redo", |s| s.history(true)).set_sensitive(s.doc.can_redo());
    panel.append(&line);
    title(panel, "UNDO THROUGH AN EDIT");
    for (i, label) in s.doc.undo_labels().enumerate() {
        let rev = s.doc.revision();
        let item = button(panel, st, "", move |s| {
            if s.doc.revision() != rev {
                return Err("History changed. Select again".into());
            }
            if !s.staged.is_empty() {
                return Err("Key or discard pending edits".into());
            }
            for _ in 0..=i {
                s.history(false)?
            }
            Ok(())
        });
        item.set_child(Some(&text(&format!("{}   {}", i + 1, label))));
    }
    title(panel, "REDO");
    for label in s.doc.redo_labels() {
        panel.append(&text(label));
    }
}

#[cfg(test)]
pub fn test_docking(win: &ApplicationWindow, pump: fn()) {
    let [l, r] = [Notebook::new(), Notebook::new()];
    let holder = gtk::Window::builder().transient_for(win).build();
    let body = row();
    body.append(&l);
    body.append(&r);
    holder.set_child(Some(&body));
    add(&l, &text("test 1").upcast(), "Rig");
    add(&r, &text("test 2").upcast(), "Keys");
    add(&r, &text("test 3").upcast(), "Inspector");
    let dock = Dock::new(
        win,
        [l, r],
        std::array::from_fn(|_| gtk::Paned::new(Horizontal)),
        &Layout::default(),
    );
    let original = dock.capture(win);
    let mut moved = original.clone();
    moved.order = [
        vec!["Keys".into()],
        vec!["Inspector".into()],
        vec!["Rig".into()],
    ];
    dock.restore(&moved);
    pump();
    assert!(dock.floating.is_visible());
    assert_eq!(dock.capture(win).order, moved.order);
    dock.floating.close();
    pump();
    assert_eq!(dock.books[1].n_pages(), 2);
    assert!(!dock.floating.is_visible());
    dock.restore(&serde_json::from_slice(&serde_json::to_vec(&original).unwrap()).unwrap());
    assert_eq!(dock.capture(win).order, original.order);
    dock.floating.destroy();
    holder.destroy();
}
