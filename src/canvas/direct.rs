use super::*;
use crate::workspace::direct::Kind;

pub(super) fn overlay(c: &Context, s: &mut State, pose: &Pose) {
    let markers = s.direct_markers(pose);
    let size = s.view.direct.size();
    let radius = 6. * size;
    let _ = c.save();
    for m in &markers {
        let [x, y] = m.at;
        let target = !matches!(m.kind, Kind::Length);
        let turn = matches!(m.kind, Kind::Turn);
        let rgb = if target { GOLD } else { MINT };
        if target {
            c.set_dash(&[4., 4.], 0.);
        }
        color(c, rgb);
        c.set_line_width(1.5);
        line(c, m.from, m.at);
        c.set_dash(&[], 0.);
        if target {
            dot(c, m.from, 3.5, 0x111926);
            dot(c, m.from, 2., GOLD);
        }
        if turn {
            c.arc(x, y, radius, 0., TAU);
        } else if target {
            let r = radius * 1.4;
            c.move_to(x, y - r);
            c.line_to(x + r, y);
            c.line_to(x, y + r);
            c.line_to(x - r, y);
            c.close_path();
        } else {
            c.rectangle(x - radius, y - radius, radius * 2., radius * 2.);
        }
        color(c, 0x111926);
        let _ = c.fill_preserve();
        color(c, rgb);
        c.set_line_width(2.);
        let _ = c.stroke();
        if target && !turn {
            line(c, [x - 3., y], [x + 3., y]);
            line(c, [x, y - 3.], [x, y + 3.]);
        }
        if target || m.hit(s.cursor, size) || s.drag.is_some_and(|d| d.direct.is_some()) {
            let font = 11. * size;
            c.set_font_size(font);
            let w = c.text_extents(&m.caption).map_or(80., |e| e.x_advance()) + 10.;
            let x = if x + radius + w + 8. > s.camera.width as f64 {
                x - radius - w - 7.
            } else {
                x + radius + 7.
            };
            let y = (y - font - 9.).max(1.);
            c.set_source_rgba(0.04, 0.08, 0.12, 0.85);
            c.rectangle(x, y, w, font + 6.);
            let _ = c.fill();
            label(c, x + 5., y + font + 1., &m.caption, rgb);
        }
    }
    let _ = c.restore();
    s.view.direct.last = markers;
}
