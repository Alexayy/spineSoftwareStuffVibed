//! Texture-space edits stay local until pointer release. A revision check
//! protects against a changed topology while a gesture is in flight.
use super::*;
use gtk::cairo::{Format, ImageSurface};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct Frame {
    origin: Point,
    extent: Point,
}
impl Frame {
    fn new(w: i32, h: i32, aspect: f64) -> Self {
        let aw = (w - 18).max(1) as f64;
        let ah = (h - 18).max(1) as f64;
        let width = aw.min(ah * aspect);
        let height = width / aspect;
        Self {
            origin: [(w as f64 - width) * 0.5, (h as f64 - height) * 0.5],
            extent: [width, height],
        }
    }
    fn screen(self, p: Point) -> Point {
        std::array::from_fn(|i| self.origin[i] + p[i] * self.extent[i])
    }
    fn offset(self, p: Point, delta: Point) -> Point {
        std::array::from_fn(|i| (p[i] + delta[i] / self.extent[i]).clamp(0., 1.))
    }
}
fn preview(asset: &Asset) -> Option<ImageSurface> {
    let scale = (384. / asset.width.max(asset.height) as f64).min(1.);
    let w = (scale * asset.width as f64).round().max(1.) as u32;
    let h = (scale * asset.height as f64).round().max(1.) as u32;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = x * asset.width / w;
            let v = y * asset.height / h;
            let i = ((v * asset.width + u) * 4) as usize;
            let pixel = asset.pixels.get(i..i + 4)?;
            let a = pixel[3] as u32;
            let component = |c: u8| (a * c as u32 + 127) / 255;
            let p = a << 24
                | component(pixel[0]) << 16
                | component(pixel[1]) << 8
                | component(pixel[2]);
            data.extend(p.to_ne_bytes());
        }
    }
    ImageSurface::create_for_data(data, Format::ARgb32, w as i32, h as i32, w as i32 * 4).ok()
}

fn commit(s: &mut State, revision: u64, id: AttachmentId, i: usize, uv: Point) -> Result<()> {
    if s.doc.revision() != revision || s.clip.is_some() {
        return Err("The setup changed while dragging. Select the UV again".into());
    }
    let mut a = s
        .rig()
        .attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or("Unknown attachment")?
        .clone();
    let Shape::Mesh { vertices, .. } = &mut a.shape else {
        return Err("Select an independent mesh".into());
    };
    let v = vertices.get_mut(i).ok_or("Missing vertex")?;
    if uv != v.uv {
        v.uv = uv;
        s.apply(&[Command::PutAttachment {
            rig: s.rig,
            attachment: a,
        }])?;
    }
    s.mesh_settings.pick(id, i);
    s.refresh();
    Ok(())
}

pub(super) fn editor(panel: &Panel, st: &Shared, s: &State, a: &Attachment, index: usize) {
    let Shape::Mesh {
        vertices,
        indices,
        asset,
    } = &a.shape
    else {
        return;
    };
    let Some(art) = s.doc.project().assets.iter().find(|v| v.id == *asset) else {
        return;
    };
    let Some(texture) = preview(art) else { return };
    let aspect = art.width as f64 / art.height as f64;
    let revision = s.doc.revision();
    let id = a.id;
    let vertices = Rc::new(vertices.iter().map(|v| v.uv).collect::<Vec<_>>());
    let indices = indices.clone();
    let active = Rc::new(Cell::new(None::<(usize, Point)>));
    let area = gtk::DrawingArea::builder()
        .content_height(188)
        .focusable(true)
        .hexpand(true)
        .build();
    area.set_cursor_from_name(Some("crosshair"));
    area.set_tooltip_text(Some(
        "Drag a UV to move texture coordinates. Escape cancels. Geometry stays fixed.",
    ));
    let dim = gtk::CheckButton::with_label("Dim texture");
    dim.set_active(s.mesh_settings.dim_uv);
    let view = area.clone();
    let state = st.clone();
    dim.connect_toggled(move |b| {
        state.borrow_mut().mesh_settings.dim_uv = b.is_active();
        view.queue_draw();
    });
    let state = st.clone();
    let drag = active.clone();
    let points = vertices.clone();
    area.set_draw_func(move |_, c, w, h| {
        let frame = Frame::new(w, h, aspect);
        c.set_source_rgb(0.085, 0.10, 0.13);
        let _ = c.paint();
        let _ = c.save();
        c.translate(frame.origin[0], frame.origin[1]);
        c.scale(
            frame.extent[0] / texture.width() as f64,
            frame.extent[1] / texture.height() as f64,
        );
        if c.set_source_surface(&texture, 0., 0.).is_ok() {
            let _ = c.paint_with_alpha(if state.borrow().mesh_settings.dim_uv {
                0.25
            } else {
                0.85
            });
        }
        let _ = c.restore();
        let (chosen, new) = drag.get().unwrap_or((index, points[index]));
        let at = |i: usize| frame.screen(if i == chosen { new } else { points[i] });
        c.set_line_width(1.);
        c.set_source_rgba(0.52, 0.9, 1., 0.8);
        for &[a, b, d] in indices.as_chunks::<3>().0 {
            let [x, y] = at(a as usize);
            c.move_to(x, y);
            for v in [b, d] {
                let [x, y] = at(v as usize);
                c.line_to(x, y);
            }
            c.close_path();
            let _ = c.stroke();
        }
        c.set_source_rgb(0.96, 0.96, 1.);
        for i in 0..points.len() {
            let [x, y] = at(i);
            c.arc(x, y, 2., 0., std::f64::consts::TAU);
            let _ = c.fill();
        }
        let [x, y] = at(chosen);
        c.set_source_rgb(1., 0.66, 0.2);
        c.arc(x, y, 4.5, 0., std::f64::consts::TAU);
        let _ = c.fill();
    });
    let gesture = gtk::GestureDrag::new();
    let points = vertices.clone();
    let drag = active.clone();
    gesture.connect_drag_begin(move |g, x, y| {
        let Some(view) = g.widget() else { return };
        let frame = Frame::new(view.width(), view.height(), aspect);
        let nearest = points
            .iter()
            .enumerate()
            .filter_map(|(i, &uv)| {
                let [a, b] = frame.screen(uv);
                let d = (x - a).hypot(y - b);
                (d <= 10.).then_some((d, i, uv))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i, uv)) = nearest {
            g.set_state(gtk::EventSequenceState::Claimed);
            view.grab_focus();
            drag.set(Some((i, uv)));
            view.queue_draw();
        }
    });
    let drag = active.clone();
    let points = vertices.clone();
    gesture.connect_drag_update(move |g, x, y| {
        if let (Some((i, _)), Some(view)) = (drag.get(), g.widget()) {
            let frame = Frame::new(view.width(), view.height(), aspect);
            drag.set(Some((i, frame.offset(points[i], [x, y]))));
            view.queue_draw();
        }
    });
    let drag = active.clone();
    gesture.connect_cancel(move |g, _| {
        drag.set(None);
        if let Some(view) = g.widget() {
            view.queue_draw()
        }
    });
    let state = st.clone();
    let drag = active.clone();
    gesture.connect_drag_end(move |g, x, y| {
        if let (Some((i, _)), Some(view)) = (drag.take(), g.widget()) {
            let frame = Frame::new(view.width(), view.height(), aspect);
            let uv = frame.offset(vertices[i], [x, y]);
            state
                .borrow_mut()
                .action(|s| commit(s, revision, id, i, uv));
            view.queue_draw();
        }
    });
    area.add_controller(gesture);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |k, key, _, _| {
        if key == gtk::gdk::Key::Escape && active.take().is_some() {
            if let Some(view) = k.widget() {
                view.queue_draw()
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    area.add_controller(keys);
    title(panel, "UV   /   DRAG TO EDIT");
    panel.append(&area);
    panel.append(&dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_uv_uses_letterboxed_coordinates_and_one_revision() -> Result<()> {
        let frame = Frame::new(218, 218, 2.);
        assert_eq!(frame.screen([0., 1.]), [9., 159.]);
        let uv = frame.offset([0., 0.], [50., 50.]);
        assert_eq!(uv, [0.25, 0.5]);
        assert_eq!(frame.offset(uv, [-100., 100.]), [0., 1.]);
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.select_clip(None);
        let id = s.rig().attachments[0].id;
        let bind = s.pose(0)?.draws[0].clone();
        commit(&mut s, 0, id, 0, uv)?;
        let painted = s.pose(0)?.draws[0].clone();
        assert_eq!(painted.vertices, bind.vertices);
        assert_eq!(painted.uvs[0], uv);
        assert!(commit(&mut s, 0, id, 0, [0., 0.]).is_err());
        assert_eq!(s.doc.revision(), 1);
        s.history(false)?;
        assert_eq!(s.pose(0)?.draws[0].uvs, bind.uvs);
        Ok(())
    }
}
