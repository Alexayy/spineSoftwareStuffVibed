//! Keyboard access to the custom timeline. GTK manages focus inside standard
//! controls. F6 skips between regions without tabbing through every editor.
use crate::{ApplicationWindow, Shared, session::State, timing::track_name};
use gtk::{
    gdk::{Key, ModifierType as Mods},
    glib,
    prelude::*,
};
use luma_core::{Result, Target, Track};

pub fn regions(win: &ApplicationWindow, widgets: &[(&gtk::Widget, &str)]) {
    let groups = widgets
        .iter()
        .map(|(widget, name)| {
            widget.update_property(&[gtk::accessible::Property::Label(name)]);
            widget.downgrade()
        })
        .collect::<Vec<_>>();
    let controller = gtk::EventControllerKey::new();
    controller.set_name(Some("luma-regions"));
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_key_pressed(move |input, key, _, mods| {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if key != Key::F6 || !(mods.is_empty() || mods == Mods::SHIFT_MASK) {
            return glib::Propagation::Proceed;
        }
        let focus = input.widget().and_then(|w| w.root()?.focus());
        let regions: Vec<_> = groups
            .iter()
            .filter_map(|g| g.upgrade())
            .filter(|w| w.is_mapped() && w.is_sensitive())
            .collect();
        let current = regions
            .iter()
            .position(|w| focus.as_ref().is_some_and(|f| f == w || f.is_ancestor(w)));
        let n = regions.len();
        let reverse = mods == Mods::SHIFT_MASK;
        for step in 1..=n {
            let index = if reverse {
                (current.unwrap_or(0) + n - step) % n
            } else {
                (current.unwrap_or(n - 1) + step) % n
            };
            let next = &regions[index];
            if next.grab_focus() || next.child_focus(gtk::DirectionType::TabForward) {
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    win.add_controller(controller);
}

fn active(s: &State) -> Option<&Track> {
    s.clip()?
        .tracks
        .iter()
        .find(|t| t.target == s.active_target())
}
pub fn summary(s: &State) -> String {
    let Some(c) = s.clip() else {
        return "Setup pose. Select an animation to use the timeline.".into();
    };
    let view = if s.graph {
        "Curve editor"
    } else {
        "Dope sheet"
    };
    let Some(t) = active(s) else {
        return format!(
            "{view}, {}, tick {}. No keys on this channel.",
            c.name, s.tick
        );
    };
    let i = s.timing.component;
    let component = match t.target {
        Target::Tint { .. } | Target::Dark { .. } => ["red", "green", "blue", "alpha"]
            .get(i)
            .copied()
            .unwrap_or_default()
            .to_owned(),
        Target::Deform { .. } => format!(
            "point {} {}",
            1 + i / 2,
            if i.is_multiple_of(2) { "X" } else { "Y" }
        ),
        _ => String::new(),
    };
    let value = t
        .sample_component(s.tick, i)
        .map_or(String::new(), |v| format!("{component} value {v:.4}, "));
    let key = if t.keys.binary_search_by_key(&s.tick, |k| k.tick).is_ok() {
        "Key"
    } else {
        "Playhead"
    };
    format!(
        "{view}, {}, {}. {key} at tick {}, {value}{} selected.",
        c.name,
        track_name(s.rig(), t),
        s.tick,
        s.timing.selection.len()
    )
}

#[derive(Clone, Copy)]
enum Navigation {
    Row(bool),
    Component(bool),
    Key(bool),
    Select(bool),
    Boundary(bool),
}
fn navigate(s: &mut State, action: Navigation) -> Result<()> {
    if s.input.is_some() || s.drag.is_some() || !s.staged.is_empty() {
        return Err("Finish the gesture or pending pose before navigating".into());
    }
    let c = s.clip().ok_or("Select an animation")?;
    match action {
        Navigation::Row(next) => {
            let tracks: Vec<_> = c.tracks.iter().filter(|t| s.visible_track(t)).collect();
            if tracks.is_empty() {
                return Err("No visible channels".into());
            }
            let pos = tracks.iter().position(|t| t.target == s.active_target());
            let last = tracks.len() - 1;
            let row = if next {
                pos.map_or(0, |i| (i + 1).min(last))
            } else {
                pos.map_or(last, |i| i.saturating_sub(1))
            };
            let t = tracks[row];
            let target = t.target;
            let numeric = t
                .keys
                .first()
                .is_some_and(|k| k.value.component_count() > 0);
            if let Target::Bone { bone, channel } = target {
                s.select(bone);
                s.channel = channel;
            }
            s.focus_curve(Some(target));
            s.graph &= numeric;
            s.offset = row.saturating_sub(1);
            s.selected_key = None;
            s.timing.selection.clear();
        }
        Navigation::Component(next) => {
            let count = active(s)
                .and_then(|t| t.keys.first())
                .map_or(0, |k| k.value.component_count());
            if count < 2 {
                return Err("Choose a tint or deformation row".into());
            }
            let i = s.timing.component;
            s.timing.component = if next {
                (i + 1) % count
            } else {
                (i + count - 1) % count
            };
            s.graph = true;
        }
        Navigation::Key(next) => {
            let t = active(s).ok_or("Choose a row first")?;
            let i = if next {
                t.keys.partition_point(|k| k.tick <= s.tick)
            } else {
                t.keys
                    .partition_point(|k| k.tick < s.tick)
                    .checked_sub(1)
                    .ok_or("No earlier key")?
            };
            let k = t.keys.get(i).ok_or("No later key")?;
            let (tick, id) = (k.tick, k.id);
            s.seek(tick);
            s.select_keys([id]);
            s.follow_playhead();
        }
        Navigation::Select(add) => {
            let id = active(s)
                .and_then(|t| t.keys.iter().find(|k| k.tick == s.tick))
                .map(|k| k.id)
                .ok_or("No key at the playhead")?;
            let mut ids = if add {
                s.timing.selection.clone()
            } else {
                Default::default()
            };
            if !ids.insert(id) {
                ids.remove(&id);
            }
            s.select_keys(ids);
        }
        Navigation::Boundary(end) => {
            s.seek(if end { c.duration } else { 0 });
            s.follow_playhead();
        }
    }
    s.status = summary(s);
    s.refresh();
    Ok(())
}

fn navigation(key: Key, mods: Mods) -> Option<Navigation> {
    let mods = mods & gtk::accelerator_get_default_mod_mask();
    Some(match key {
        Key::Up | Key::Down if mods.is_empty() => Navigation::Row(key == Key::Down),
        Key::Up | Key::Down if mods == Mods::CONTROL_MASK => {
            Navigation::Component(key == Key::Down)
        }
        Key::Left | Key::Right if mods == Mods::CONTROL_MASK => Navigation::Key(key == Key::Right),
        Key::Home | Key::End if mods.is_empty() => Navigation::Boundary(key == Key::End),
        Key::Return | Key::KP_Enter if mods.is_empty() || mods == Mods::SHIFT_MASK => {
            Navigation::Select(!mods.is_empty())
        }
        _ => return None,
    })
}

pub fn timeline_key(key: Key, mods: Mods) -> bool {
    navigation(key, mods).is_some()
}

pub fn timeline(time: &gtk::DrawingArea, state: &Shared) {
    let help = "Up and Down move between rows. Ctrl and Left or Right select the previous or next key. Ctrl and Up or Down switch components. Enter selects a key. Shift and Enter toggles it. Home and End seek to the clip boundaries. F6 changes panel.";
    time.set_focusable(true);
    time.set_tooltip_text(Some(help));
    time.update_property(&[gtk::accessible::Property::Description(help)]);
    let keys = gtk::EventControllerKey::new();
    keys.set_name(Some("luma-timeline"));
    let state = state.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(action) = navigation(key, mods) else {
            return glib::Propagation::Proceed;
        };
        state.borrow_mut().action(|s| navigate(s, action));
        glib::Propagation::Stop
    });
    time.add_controller(keys);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_row_key_navigation_and_selection_are_view_only() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        navigate(&mut s, Navigation::Boundary(false))?;
        navigate(&mut s, Navigation::Row(true))?;
        let target = s.active_target();
        navigate(&mut s, Navigation::Key(true))?;
        let later = s.tick;
        assert!(later > 0 && s.status.contains("1 selected"));
        navigate(&mut s, Navigation::Select(true))?;
        assert!(s.selection_keys().is_empty());
        navigate(&mut s, Navigation::Select(false))?;
        assert_eq!(s.selection_keys().len(), 1);
        navigate(&mut s, Navigation::Key(false))?;
        assert!(s.tick < later && s.active_target() == target);
        navigate(&mut s, Navigation::Boundary(true))?;
        assert_eq!(s.tick, s.clip().unwrap().duration);
        assert_eq!(s.doc.revision(), 0);
        Ok(())
    }
}
