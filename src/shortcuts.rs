//! GTK accelerator names are portable across keyboard layouts. Capture key
//! chords directly so artists do not have to learn the configuration syntax.
use super::*;
use gdk::{Key, ModifierType as Mods};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};
type Chord = (Key, Mods);
type Bindings = BTreeMap<String, String>;
struct Action(&'static str, &'static str, fn(&mut State) -> Result<()>);
const ACTIONS: &[Action] = &[
    Action("Play or pause", "space", State::play),
    Action("Previous frame", "Left", |s| {
        s.frame_step(-1);
        Ok(())
    }),
    Action("Next frame", "Right", |s| {
        s.frame_step(1);
        Ok(())
    }),
    Action("Previous key", "comma", |s| s.jump_key(false)),
    Action("Next key", "period", |s| s.jump_key(true)),
    Action("Frame selection", "<Shift>f", State::frame_bones),
    Action("Frame all", "f", |s| {
        s.fit = true;
        s.redraw = true;
        Ok(())
    }),
    Action("Insert key", "k", State::insert),
    Action("Delete keys", "Delete", State::delete_key),
    Action("Copy keys", "<Control>c", |s| s.copy_keys(false)),
    Action("Cut keys", "<Control>x", |s| s.copy_keys(true)),
    Action("Paste keys", "<Control>v", State::paste_keys),
    Action("Select visible keys", "<Control>a", |s| {
        s.select_span("All")
    }),
    Action("Save", "<Control>s", |s| {
        s.request = Some(Request::Save);
        Ok(())
    }),
    Action("Save as", "<Control><Shift>s", |s| {
        s.request = Some(Request::SaveAs);
        Ok(())
    }),
    Action("Open project", "<Control>o", |s| {
        s.request = Some(Request::Open);
        Ok(())
    }),
    Action("New project", "<Control>n", |s| {
        s.request = Some(Request::New);
        Ok(())
    }),
    Action("Undo", "<Control>z", |s| s.history(false)),
    Action("Redo", "<Control>y", |s| s.history(true)),
    Action("Alternate redo", "<Control><Shift>z", |s| s.history(true)),
    Action("Graph or dope sheet", "g", |s| {
        s.graph ^= true;
        s.refresh();
        Ok(())
    }),
    Action("Toggle ghosts", "o", |s| {
        s.ghosts ^= true;
        s.refresh();
        Ok(())
    }),
    Action("Runtime preview", "<Control>p", |s| {
        s.request = Some(Request::Preview);
        Ok(())
    }),
    Action("Publish", "<Control><Shift>p", |s| {
        s.request = Some(Request::Publish);
        Ok(())
    }),
];
fn normalized(k: Key, m: Mods) -> Chord {
    (k.to_lower(), m & gtk::accelerator_get_default_mod_mask())
}
fn key_reserved((k, m): Chord) -> bool {
    k == Key::F6 && (m.is_empty() || m == Mods::SHIFT_MASK)
}
fn bindable((k, m): Chord) -> bool {
    k != Key::Escape
        && !key_reserved((k, m))
        && (gtk::accelerator_valid(k, m)
            || matches!(k, Key::Left | Key::Right | Key::Up | Key::Down))
}
fn defaults() -> Vec<Chord> {
    ACTIONS
        .iter()
        .map(|a| gtk::accelerator_parse(a.1).expect("valid built-in accelerator"))
        .collect()
}
fn decode(map: &Bindings) -> Result<Vec<Chord>> {
    let mut keys = vec![];
    for action in ACTIONS {
        let code = map.get(action.0).map(String::as_str).unwrap_or(action.1);
        let (k, m) = gtk::accelerator_parse(code).ok_or("Unknown shortcut")?;
        let chord = normalized(k, m);
        if keys.contains(&chord) || !bindable(chord) {
            return Err(format!("Reserved or duplicate shortcut for {}", action.0));
        }
        keys.push(chord)
    }
    Ok(keys)
}
fn encode(keys: &[Chord]) -> Bindings {
    ACTIONS
        .iter()
        .zip(keys)
        .map(|(a, &(k, m))| (a.0.to_owned(), gtk::accelerator_name(k, m).to_string()))
        .collect()
}
fn read() -> Vec<Chord> {
    let p = files::data_dir().join("shortcuts.json");
    std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .and_then(|b| decode(&b).ok())
        .unwrap_or_else(defaults)
}
thread_local! {static SHORTCUTS:RefCell<Vec<Chord>>=RefCell::new(read());}

// An entry may focus an internal GtkText. Popovers and text editors own
// their keyboard input, including Space, arrows and clipboard shortcuts.
fn local_input(w: &gtk::Widget) -> bool {
    std::iter::successors(Some(w.clone()), |w| w.parent())
        .any(|w| w.is::<gtk::Editable>() || w.is::<gtk::TextView>() || w.is::<gtk::Popover>())
}

pub fn attach(win: &impl IsA<gtk::Window>, state: &Shared, timeline: Option<&gtk::DrawingArea>) {
    let keys = gtk::EventControllerKey::new();
    keys.set_name(Some("luma-shortcuts"));
    // GTK buttons activate on Space before a bubbling handler can see it.
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let held = Rc::new(RefCell::new(BTreeSet::new()));
    let pressed = held.clone();
    win.connect_is_active_notify(move |win| {
        if !win.is_active() {
            pressed.borrow_mut().clear();
        }
    });
    let pressed = held.clone();
    keys.connect_key_released(move |_, _, code, _| {
        pressed.borrow_mut().remove(&code);
    });
    let timeline = timeline.map(|t| t.downgrade());
    let st = state.clone();
    keys.connect_key_pressed(move |input, key, code, mods| {
        if let Some(focus) = input.widget().and_then(|w| w.root()?.focus())
            && (local_input(&focus)
                || (accessibility::timeline_key(key, mods)
                    && timeline
                        .as_ref()
                        .and_then(|t| t.upgrade())
                        .is_some_and(|t| t.has_focus())))
        {
            return glib::Propagation::Proceed;
        }
        // A held shortcut must not become a different command if the
        // modifier is released first. Leave frame and key stepping repeatable.
        if held.borrow().contains(&code) {
            return glib::Propagation::Stop;
        }
        if key == Key::Escape {
            let mut s = st.borrow_mut();
            if let Some(cancel) = &s.job {
                cancel.store(true, Ordering::Relaxed)
            }
            s.cancel();
            s.refresh();
            return glib::Propagation::Stop;
        }
        let chord = normalized(key, mods);
        let Some(i) = SHORTCUTS.with_borrow(|v| v.iter().position(|k| *k == chord)) else {
            return glib::Propagation::Proceed;
        };
        if !matches!(ACTIONS[i].1, "Left" | "Right" | "comma" | "period") {
            held.borrow_mut().insert(code);
        }
        st.borrow_mut().action(ACTIONS[i].2);
        glib::Propagation::Stop
    });
    win.as_ref().add_controller(keys)
}
fn label((k, m): Chord) -> glib::GString {
    gtk::accelerator_get_label(k, m)
}
pub fn open(parent: &ApplicationWindow) {
    let win = gtk::Window::builder()
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .title("Luma Studio    /    Keyboard shortcuts")
        .default_width(435)
        .default_height(560)
        .build();
    win.add_css_class("luma");
    let box_ = column();
    box_.add_css_class("sidebar");
    let list = column();
    let status = text("Choose a shortcut and press its new key combination.");
    let draft = Rc::new(RefCell::new(SHORTCUTS.with_borrow(Clone::clone)));
    let waiting = Rc::new(Cell::new(None));
    let buttons: Vec<_> = ACTIONS
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let r = row();
            pack(&r, &text(a.0));
            let b = gtk::Button::with_label(&label(draft.borrow()[i]));
            b.set_width_request(154);
            let status = status.clone();
            let waiting = waiting.clone();
            b.connect_clicked(move |_| {
                waiting.set(Some(i));
                status.set_text(&format!("{}    /    Press keys or Escape to cancel", a.0))
            });
            r.append(&b);
            list.append(&r);
            b
        })
        .collect();
    box_.append(&status);
    box_.append(&scroller(&list));
    box_.append(&text("F6 moves between panels. Shift and F6 go back."));
    box_.append(&text("Escape always cancels the current operation."));
    let line = row();
    let reset = gtk::Button::with_label("Restore defaults");
    let save = gtk::Button::with_label("Save shortcuts");
    save.add_css_class("primary");
    pack(&line, &reset);
    pack(&line, &save);
    box_.append(&line);
    win.set_child(Some(&box_));
    let input = gtk::EventControllerKey::new();
    input.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let draft = draft.clone();
        let status = status.clone();
        let buttons = buttons.clone();
        let waiting = waiting.clone();
        input.connect_key_pressed(move |_, k, _, m| {
            let Some(i) = waiting.get() else {
                return glib::Propagation::Proceed;
            };
            if k == Key::Escape {
                waiting.set(None);
                status.set_text("Binding unchanged");
                return glib::Propagation::Stop;
            }
            let chord = normalized(k, m);
            if key_reserved(chord) {
                status.set_text("F6 and Shift with F6 move between panels.");
                return glib::Propagation::Stop;
            }
            if !bindable(chord) {
                return glib::Propagation::Stop;
            }
            let mut values = draft.borrow_mut();
            if let Some(j) = values.iter().position(|v| *v == chord)
                && i != j
            {
                status.set_text(&format!(
                    "Already used for {}. Choose another shortcut.",
                    ACTIONS[j].0
                ));
                return glib::Propagation::Stop;
            }
            waiting.set(None);
            values[i] = chord;
            buttons[i].set_label(&label(chord));
            status.set_text("Save to apply in all project windows.");
            glib::Propagation::Stop
        });
    }
    win.add_controller(input);
    {
        let draft = draft.clone();
        let status = status.clone();
        reset.connect_clicked(move |_| {
            waiting.set(None);
            let mut keys = draft.borrow_mut();
            *keys = defaults();
            for (b, &chord) in buttons.iter().zip(keys.iter()) {
                b.set_label(&label(chord))
            }
            status.set_text("Save to restore defaults.");
        });
    }
    let weak = win.downgrade();
    save.connect_clicked(move |_| {
        let map = encode(&draft.borrow());
        match decode(&map).and_then(|k| {
            dock::save_json("shortcuts.json", &map)?;
            Ok(k)
        }) {
            Ok(keys) => {
                SHORTCUTS.set(keys);
                if let Some(w) = weak.upgrade() {
                    w.close()
                }
            }
            Err(e) => status.set_text(&e),
        }
    });
    win.present()
}
#[cfg(test)]
pub fn check() {
    let keys = defaults();
    let mut map = encode(&keys);
    assert_eq!(decode(&map).unwrap(), keys);
    map.insert("Undo".into(), "<Control>s".into());
    assert!(decode(&map).is_err());
    for code in ["Escape", "F6", "<Shift>F6", "Tab"] {
        map.insert("Undo".into(), code.into());
        assert!(decode(&map).is_err(), "{code}");
    }
}
