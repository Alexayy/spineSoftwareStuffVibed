use super::*;
use gtk::{DrawingArea, gdk};

// Hit-test bones in screen space, then visible artwork in reverse paint order.
// Excluding a locked slot must still allow an unlocked slot behind it to win.
impl State {
    pub(crate) fn candidates(&self, pose: &Pose, start: Point) -> Vec<BoneId> {
        let eligible = |id: &BoneId| {
            !pose.inactive_bones.contains(id)
                && !self.view.locked.contains(id)
                && !self.view.hidden.contains(id)
        };
        let mut bones = vec![];
        if self.bones {
            for b in self.rig().bones.iter().rev().filter(|b| eligible(&b.id)) {
                let m = pose.world[&b.id];
                let a = self.camera.screen([m.x, m.y]);
                let end = self.camera.screen(m.point([b.length, 0.]));
                let d = [end[0] - a[0], end[1] - a[1]];
                let u = (((start[0] - a[0]) * d[0] + (start[1] - a[1]) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(1e-9))
                .clamp(0., 1.);
                let dist = (a[0] + u * d[0] - start[0]).hypot(a[1] + u * d[1] - start[1]);
                if dist < 12. {
                    bones.push((b.id, dist + u * 0.5))
                }
            }
            bones.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        let mut selected = bones.into_iter().map(|p| p.0).collect::<Vec<_>>();
        if !self.view.no_art {
            let slots = self
                .rig()
                .slots
                .iter()
                .map(|v| (v.id, v.bone))
                .collect::<BTreeMap<_, _>>();
            let mut seen = selected.iter().copied().collect::<BTreeSet<_>>();
            for d in pose.picks(self.camera.world(start), &self.source().assets) {
                if let Some(&id) = slots.get(&d.slot)
                    && eligible(&id)
                    && seen.insert(id)
                {
                    selected.push(id)
                }
            }
        }
        selected
    }
    pub(crate) fn select_siblings(&mut self) -> Result<()> {
        let p = self.pose(self.tick)?;
        let selected = self.bone();
        let set = self
            .rig()
            .bones
            .iter()
            .filter(|b| {
                b.id != selected.id
                    && b.parent == selected.parent
                    && b.inherit == selected.inherit
                    && !self.view.locked.contains(&b.id)
                    && !self.view.hidden.contains(&b.id)
                    && !p.inactive_bones.contains(&b.id)
            })
            .map(|b| b.id)
            .collect::<Ids>();
        if set.is_empty() {
            return Err("No visible siblings with the same inheritance".into());
        }
        self.view.extra = set;
        self.timing.selection.clear();
        self.selected_key = None;
        self.refresh();
        Ok(())
    }
}
fn show(area: &DrawingArea, shared: &Shared, [x, y]: Point) -> Result<()> {
    let popup = gtk::Popover::new();
    let list = column();
    list.add_css_class("sidebar");
    let s = shared.borrow();
    let pose = s.pose(s.tick)?;
    let hits = s.candidates(&pose, [x, y]);
    if !hits.is_empty() {
        title(&list, "PICK JOINT");
        for id in hits {
            let r = row();
            let b = button(&r, shared, "", move |s| {
                s.rig().bone(id)?;
                s.select(id);
                Ok(())
            });
            b.set_child(Some(&text(&s.rig().bone(id)?.name)));
            b.set_hexpand(true);
            let toggle = button(
                &r,
                shared,
                if s.is_selected(id) { "−" } else { "+" },
                move |s| {
                    s.rig().bone(id)?;
                    s.toggle_bone(id, false);
                    Ok(())
                },
            );
            for b in [b, toggle] {
                dismiss(&b, &popup)
            }
            list.append(&r)
        }
    }
    let siblings = button(
        &list,
        shared,
        "Select similar siblings",
        State::select_siblings,
    );
    let frame = button(&list, shared, "Frame selection", State::frame_bones);
    let clear = button(&list, shared, "Keep primary only", |s| {
        s.select(s.bone);
        Ok(())
    });
    for b in [siblings, frame, clear] {
        dismiss(&b, &popup)
    }
    drop(s);
    let scroll = crate::scroller(&list);
    scroll.set_min_content_width(224);
    scroll.set_max_content_height(360);
    scroll.set_propagate_natural_height(true);
    popup.set_child(Some(&scroll));
    popup.set_parent(area);
    popup.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    // GTK still routes focus and pointer events during the closed signal.
    // Release the native popup on the next main-loop iteration.
    popup.connect_closed(|p| {
        let p = p.clone();
        gtk::glib::idle_add_local_once(move || {
            if p.parent().is_some() {
                p.unparent();
            }
        });
    });
    popup.popup();
    Ok(())
}
fn dismiss(b: &gtk::Button, p: &gtk::Popover) {
    let weak = p.downgrade();
    b.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.popdown()
        }
    });
}
pub(crate) fn attach(area: &DrawingArea, shared: &Shared) {
    area.update_property(&[
        gtk::accessible::Property::Label("Rig viewport"),
        gtk::accessible::Property::Description("Right click for overlapping joints. Use the Rig and View panels to select and position joints by keyboard."),
        gtk::accessible::Property::HasPopup(true),
    ]);
    let density = shared.clone();
    area.connect_map(move |a| {
        density.borrow_mut().view.direct.monitor_scale = a.scale_factor() as u32
    });
    let density = shared.clone();
    area.connect_scale_factor_notify(move |a| {
        density.borrow_mut().view.direct.monitor_scale = a.scale_factor() as u32;
        a.queue_draw();
    });
    let hover = gtk::EventControllerMotion::new();
    let state = shared.clone();
    hover.connect_motion(move |motion, x, y| {
        if let Some(widget) = motion.widget() {
            let hint = {
                let s = state.borrow();
                let opt = &s.view.direct;
                opt.last
                    .iter()
                    .find(|m| m.hit([x, y], opt.size()))
                    .map(|m| m.help.clone())
            };
            if widget.tooltip_text().as_deref() != hint.as_deref() {
                widget.set_cursor_from_name(hint.as_ref().map(|_| "grab"));
                widget.set_tooltip_text(hint.as_deref());
                widget.queue_draw();
            }
        }
    });
    area.add_controller(hover);
    let right = gtk::GestureClick::new();
    right.set_button(3);
    let shared = shared.clone();
    right.connect_pressed(move |g, _, x, y| {
        if let Some(area) = g.widget().and_then(|w| w.downcast::<DrawingArea>().ok())
            && let Err(e) = show(&area, &shared, [x, y])
        {
            shared.borrow_mut().status = e
        }
    });
    area.add_controller(right)
}

#[cfg(test)]
pub(crate) fn test_popup(
    parent: &gtk::ApplicationWindow,
    shared: &Shared,
    find: fn(&gtk::Widget, &str) -> Option<gtk::Button>,
    pump: impl Fn(),
) {
    let area = DrawingArea::new();
    let win = gtk::Window::builder()
        .transient_for(parent)
        .default_width(800)
        .default_height(500)
        .child(&area)
        .build();
    win.present();
    pump();
    let (at, id) = {
        let s = shared.borrow();
        let id = s
            .rig()
            .bones
            .iter()
            .find(|b| b.role.as_deref() == Some("head"))
            .unwrap()
            .id;
        let m = s.pose(s.tick).unwrap().world[&id];
        (s.camera.screen([m.x, m.y]), id)
    };
    show(&area, shared, at).unwrap();
    pump();
    let pop = area
        .first_child()
        .unwrap()
        .downcast::<gtk::Popover>()
        .unwrap();
    assert!(pop.is_visible());
    let plus = find(pop.as_ref(), "+").unwrap();
    plus.emit_clicked();
    pump();
    assert!(shared.borrow().is_selected(id));
    assert!(pop.parent().is_none());
    show(&area, shared, at).unwrap();
    pump();
    find(area.as_ref(), "Keep primary only")
        .unwrap()
        .emit_clicked();
    pump();
    assert!(shared.borrow().view.extra.is_empty());
    assert!(!shared.borrow().doc.dirty());
    win.close();
    let mut s = shared.borrow_mut();
    let torso = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("torso"))
        .unwrap()
        .id;
    s.select(torso);
}
