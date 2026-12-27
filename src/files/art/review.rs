use super::*;
use crate::panels::{column, row, text};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const PAGE: usize = 16;
struct Review {
    batch: RefCell<Batch>,
    page: Cell<usize>,
    rows: gtk::Box,
    status: gtk::Label,
    summary: gtk::Label,
    report: gtk::TextView,
    previous: gtk::Button,
    next: gtk::Button,
}
impl Review {
    fn update(&self) {
        let batch = self.batch.borrow();
        let selected = batch.selected().count();
        let index = self.page.get();
        let pages = batch.parts.len().div_ceil(PAGE);
        self.previous.set_sensitive(index > 0);
        self.next.set_sensitive(index + 1 < pages);
        let mut notes = batch.gaps();
        notes.extend_from_slice(&batch.warnings);
        self.summary.set_text(&format!(
            "{selected} of {} selected   ·   Page {} of {pages}   ·   {} notices",
            batch.parts.len(),
            index + 1,
            notes.len()
        ));
        self.report.buffer().set_text(&if notes.is_empty() {
            "No import notices".into()
        } else {
            notes.join("\n")
        });
        self.status.set_text("");
    }
    fn render(self: &Rc<Self>) {
        crate::panels::clear(&self.rows);
        self.update();
        let b = self.batch.borrow();
        let start = self.page.get() * PAGE;
        for (i, part) in b.parts.iter().enumerate().skip(start).take(PAGE) {
            let a = &part.layer.asset;
            let line = row();
            let check = gtk::CheckButton::builder()
                .label(format!("{}", i + 1))
                .active(part.selected)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&format!(
                "Include {}",
                a.name
            ))]);
            check.set_width_request(64);
            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                if let Some(view) = weak.upgrade() {
                    view.batch.borrow_mut().parts[i].selected = check.is_active();
                    view.update();
                }
            });
            line.append(&check);
            let preview = crate::panels::thumbnail(a, 48);
            preview.set_tooltip_text(Some(&format!("{}\n{}", a.name, part.stamp.description())));
            line.append(&preview);
            let labels = column();
            let name = text(&a.name);
            name.set_tooltip_text(Some(&a.name));
            name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            labels.append(&name);
            let layer = &part.layer;
            let description = if part.path.is_some() {
                format!("{} × {} px", a.width, a.height)
            } else {
                format!(
                    "{} × {} px · center ({}, {}) · {} · {:?} · {:.0}%",
                    a.width,
                    a.height,
                    layer.center[0],
                    layer.center[1],
                    if layer.visible { "visible" } else { "hidden" },
                    layer.blend,
                    layer.opacity * 100.
                )
            };
            let t = text(&description);
            t.add_css_class("dim-label");
            t.set_tooltip_text(Some(&description));
            labels.append(&t);
            crate::panels::pack(&line, &labels);
            for (label, j, verb) in [("↑", i.wrapping_sub(1), "earlier"), ("↓", i + 1, "later")]
            {
                let move_to = gtk::Button::with_label(label);
                move_to.set_sensitive(j < b.parts.len());
                let tip = format!("Move {} {verb}", a.name);
                move_to.update_property(&[gtk::accessible::Property::Label(&tip)]);
                move_to.set_tooltip_text(Some(&tip));
                let weak = Rc::downgrade(self);
                move_to.connect_clicked(move |_| {
                    if let Some(view) = weak.upgrade() {
                        view.batch.borrow_mut().parts.swap(i, j);
                        view.page.set(j / PAGE);
                        view.render();
                    }
                });
                line.append(&move_to);
            }
            self.rows.append(&line);
        }
    }
}

pub(super) fn open(
    win: &ApplicationWindow,
    state: &Shared,
    ctx: Context,
    batch: Batch,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("Review artwork")
        .transient_for(win)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(720)
        .default_height(640)
        .build();
    window.add_css_class("luma");
    let panel = column();
    panel.add_css_class("sidebar");
    window.set_child(Some(&panel));
    let current = state.borrow();
    let heading = text(&format!(
        "{}   /   {}",
        current.rig().name,
        current.bone().name
    ));
    drop(current);
    heading.add_css_class("section");
    panel.append(&heading);
    let mode = gtk::DropDown::from_strings(&[
        "Slots on selected bone",
        "One child bone per image or layer",
        "One image sequence in listed order",
    ]);
    mode.update_property(&[gtk::accessible::Property::Label("Import as")]);
    let controls = row();
    crate::panels::pack(&controls, &mode);
    let watch = gtk::CheckButton::with_label("Watch PNG and JPEG files");
    watch.set_active(true);
    controls.append(&watch);
    panel.append(&controls);
    let nav = row();
    let summary = text("");
    crate::panels::pack(&nav, &summary);
    let prev = gtk::Button::with_label("Previous");
    let next = gtk::Button::with_label("Next");
    nav.append(&prev);
    nav.append(&next);
    panel.append(&nav);
    let rows = column();
    let list = crate::scroller(&rows);
    list.set_vexpand(true);
    panel.append(&list);
    let report = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();
    report.update_property(&[gtk::accessible::Property::Label(
        "Import warnings and sequence gaps",
    )]);
    let report_view = crate::scroller(&report);
    report_view.set_vexpand(false);
    report_view.set_min_content_height(84);
    panel.append(&report_view);
    let status = text("");
    status.set_wrap(true);
    status.set_ellipsize(gtk::pango::EllipsizeMode::None);
    status.add_css_class("warn");
    panel.append(&status);
    let view = Rc::new(Review {
        batch: RefCell::new(batch),
        page: Cell::new(0),
        rows,
        status,
        summary,
        report,
        previous: prev,
        next,
    });
    for (button, direction) in [(&view.previous, -1), (&view.next, 1)] {
        let weak = Rc::downgrade(&view);
        let scroll = list.vadjustment();
        button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.page
                    .set(view.page.get().saturating_add_signed(direction));
                view.render();
                scroll.set_value(0.);
            }
        });
    }
    let actions = row();
    for (label, value) in [("All", true), ("None", false)] {
        let b = gtk::Button::with_label(label);
        let view = view.clone();
        b.connect_clicked(move |_| {
            for part in &mut view.batch.borrow_mut().parts {
                part.selected = value;
            }
            view.render();
        });
        actions.append(&b);
    }
    let cancel = gtk::Button::with_label("Cancel");
    let weak = window.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close();
        }
    });
    actions.append(&cancel);
    let accept = gtk::Button::with_label("Import selected");
    accept.add_css_class("primary");
    crate::panels::pack(&actions, &accept);
    panel.append(&actions);
    view.render();
    let weak = window.downgrade();
    let shared = state.clone();
    let applied = Rc::new(Cell::new(false));
    let completed = applied.clone();
    let status = state.clone();
    window.connect_close_request(move |_| {
        if !completed.get()
            && let Ok(mut s) = status.try_borrow_mut()
        {
            s.status = "Artwork import cancelled".into();
        }
        glib::Propagation::Proceed
    });
    accept.connect_clicked(move |_| {
        let mode = match mode.selected() {
            1 => Mode::Bones,
            2 => Mode::Sequence,
            _ => Mode::Slots,
        };
        let result =
            view.batch
                .borrow()
                .apply(ctx, &mut shared.borrow_mut(), mode, watch.is_active());
        match result {
            Ok(()) => {
                applied.set(true);
                if let Some(w) = weak.upgrade() {
                    w.close();
                }
            }
            Err(e) => view.status.set_text(&e),
        }
    });
    window.present();
    window
}
