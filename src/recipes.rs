//! Inspect a deterministic draft in an isolated player before adding its keys.
use crate::{
    Shared,
    panels::{button, column, pack, row, text, title},
    session::{Request, State},
};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::{
    Command, Motion,
    motion::{RecipeDraft, RecipeOptions, draft},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    rig: RigId,
    name: String,
    motion: Motion,
    duration: i64,
    amplitude: f64,
    options: RecipeOptions,
}
struct Candidate {
    settings: Settings,
    revision: u64,
    recipe: RecipeDraft,
}
impl Candidate {
    fn build(s: &State, settings: Settings) -> Result<Self> {
        let recipe = draft(
            s.rig(),
            ClipId::new(),
            settings.name.clone(),
            settings.motion,
            settings.duration,
            settings.amplitude,
            settings.options,
        )?;
        Ok(Self {
            settings,
            recipe,
            revision: s.doc.revision(),
        })
    }
    fn command(&self) -> Command {
        Command::AddClip {
            rig: self.settings.rig,
            clip: self.recipe.clip.clone(),
        }
    }
    fn preview(&self, s: &mut State) -> Result<State> {
        let project = s.doc.apply(self.revision, &[self.command()], true)?;
        let mut preview = State::new(project, self.revision, None)?;
        preview.rig = self.settings.rig;
        preview.skin = s.skin;
        preview.skin_stack = s.skin_stack.clone();
        preview.timing.rate = s.timing.rate;
        preview.normalize();
        preview.select_clip(Some(self.recipe.clip.id));
        Ok(preview)
    }
    fn commit(&self, s: &mut State, current: &Settings) -> Result<()> {
        if self.revision != s.doc.revision() || current != &self.settings {
            return Err("Preview the updated recipe before adding it".into());
        }
        s.apply(&[self.command()])?;
        s.select_clip(Some(self.recipe.clip.id));
        Ok(())
    }
    fn report(&self) -> String {
        let d = &self.recipe.metrics;
        let mut lines = vec![format!(
            "{} channels   ·   {} keys   ·   {} events",
            self.recipe.clip.tracks.len(),
            d.keys,
            self.recipe.clip.events.len()
        )];
        if let Some(seam) = d.seam_error {
            lines.push(format!("Loop seam   {seam:.3} px"));
        }
        if let Some(slip) = d.max_slip {
            lines.push(format!("Max foot slip   {slip:.3} px"));
            lines.push(format!("Root travel   {:.2} px", d.root_delta[0]));
        }
        lines.extend(d.warnings.iter().cloned());
        lines.join("\n")
    }
}

fn input(p: &Panel, label: &str, value: &str) -> gtk::Entry {
    let line = row();
    line.append(&text(label));
    let entry = gtk::Entry::builder().text(value).width_chars(7).build();
    pack(&line, &entry);
    p.append(&line);
    entry
}
fn wrap() -> gtk::Label {
    let out = gtk::Label::new(None);
    out.set_wrap(true);
    out.set_xalign(0.);
    out.set_max_width_chars(29);
    out
}
fn check(p: &Panel, name: &str, active: bool) -> gtk::CheckButton {
    let b = gtk::CheckButton::with_label(name);
    b.set_active(active);
    p.append(&b);
    b
}
fn optional(field: &gtk::Entry) -> Result<Option<f64>> {
    match field.text().trim() {
        "" => Ok(None),
        s => s
            .parse()
            .map(Some)
            .map_err(|_| "Use a number of pixels or leave blank for automatic sizing".into()),
    }
}
fn selected(list: &gtk::DropDown) -> Motion {
    Motion::ALL
        .get(list.selected() as usize)
        .copied()
        .unwrap_or(Motion::Idle)
}

/// Only propose exact, unambiguous name matches. The list is shown to the
/// animator before the separate mapping command can change any roles.
fn suggest(r: &Rig, motion: Motion, plant: bool) -> Vec<(Bone, String)> {
    let info = motion.describe();
    let extra = if plant { info.optional } else { &[] };
    let mut proposed = vec![];
    for &role in info.required.iter().chain(extra) {
        if r.bones.iter().any(|b| b.role.as_deref() == Some(role)) {
            continue;
        }
        let mut matches = r.bones.iter().filter(|b| {
            b.role.is_none() && b.name.trim().to_lowercase().replace([' ', '-'], "_") == role
        });
        if let Some(b) = matches.next()
            && matches.next().is_none()
        {
            proposed.push((b.clone(), role.to_string()));
        }
    }
    proposed
}

pub fn controls(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "MOTION LIBRARY");
    let name = input(panel, "Clip name", "");
    name.set_placeholder_text(Some("Automatic"));
    let labels = Motion::ALL.map(|m| format!("{m:?}"));
    let choices =
        gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    choices.set_enable_search(true);
    pack(panel, &choices);
    let info = wrap();
    panel.append(&info);
    let roles = column();
    panel.append(&roles);
    let frames = input(panel, "Frames", "30");
    let gain = input(panel, "Amplitude", "1");
    let flags = row();
    let mirror = check(&flags, "Mirror", false);
    let blink = check(&flags, "Blink event", false);
    panel.append(&flags);
    let gait = column();
    let plant = check(&gait, "Plant feet", true);
    let fields = column();
    let travel = check(&fields, "Move root by stride", false);
    let stride = input(&fields, "Stride", "");
    let lift = input(&fields, "Foot lift", "");
    let bounce = input(&fields, "Hip bounce", "");
    for f in [&stride, &lift, &bounce] {
        f.set_placeholder_text(Some("Auto · px"));
    }
    let samples = input(&fields, "Samples", "32");
    samples.set_tooltip_text(Some("8 to 128 samples per cycle, in multiples of 4"));
    gait.append(&fields);
    panel.append(&gait);
    let rig = s.rig;
    let revision = s.doc.revision();
    let shared = st.clone();
    let gait = gait.downgrade();
    let update = move |motion: Motion, plant: bool, r: &Rig| {
        let Some(gait) = gait.upgrade() else {
            return;
        };
        let detail = motion.describe();
        gait.set_visible(matches!(motion, Motion::Walk | Motion::Run));
        fields.set_sensitive(plant);
        let required = detail
            .required
            .iter()
            .chain(if plant { detail.optional } else { &[] })
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        info.set_text(&format!(
            "{}   ·   {}\n{}\nRoles   {required}",
            detail.profile,
            if detail.looping { "loop" } else { "one shot" },
            detail.phases
        ));
        crate::panels::clear(&roles);
        let mappings = suggest(r, motion, plant);
        if mappings.is_empty() {
            return;
        }
        let message = wrap();
        message.set_text(
            &mappings
                .iter()
                .map(|(b, v)| format!("{} → {v}", b.name))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        roles.append(&message);
        button(&roles, &shared, "Assign suggested roles", move |s| {
            if s.rig != rig || s.doc.revision() != revision {
                return Err("Review updated role suggestions first".into());
            }
            let commands = mappings
                .iter()
                .map(|(b, v)| {
                    let mut bone = b.clone();
                    bone.role = Some(v.clone());
                    Command::UpdateBone { rig, bone }
                })
                .collect::<Vec<_>>();
            s.apply(&commands)
        });
    };
    update(selected(&choices), plant.is_active(), s.rig());
    let update = Rc::new(update);
    let callback = update.clone();
    let shared = st.clone();
    let planting = plant.clone();
    choices.connect_selected_notify(move |list| {
        if let Ok(s) = shared.try_borrow() {
            callback(selected(list), planting.is_active(), s.rig());
        }
    });
    let shared = st.clone();
    let list = choices.downgrade();
    plant.connect_toggled(move |toggle| {
        if let Some(list) = list.upgrade()
            && let Ok(s) = shared.try_borrow()
        {
            update(selected(&list), toggle.is_active(), s.rig());
        }
    });
    let settings = Rc::new(move |s: &State| -> Result<Settings> {
        let motion = selected(&choices);
        let amplitude = gain
            .text()
            .trim()
            .parse()
            .map_err(|_| "Invalid amplitude")?;
        let count = frames
            .text()
            .trim()
            .parse::<u32>()
            .map_err(|_| "Enter a whole number of frames")?;
        let duration = s.timing.rate.ticks(f64::from(count));
        let mut name = name.text().trim().to_owned();
        if name.is_empty() {
            let mut n = 1;
            loop {
                name = format!("{motion:?} {n}");
                if !s.rig().clips.iter().any(|c| c.name == name) {
                    break;
                }
                n += 1;
            }
        }
        let mut options = RecipeOptions {
            plant: plant.is_active(),
            mirror: mirror.is_active(),
            blink: blink.is_active(),
            ..Default::default()
        };
        if matches!(motion, Motion::Walk | Motion::Run) && options.plant {
            options.stride = optional(&stride)?;
            options.lift = optional(&lift)?;
            options.bounce = optional(&bounce)?;
            options.root_motion = travel.is_active();
            options.samples = samples
                .text()
                .trim()
                .parse()
                .map_err(|_| "Use an integer sample count")?;
        }
        options.validate(motion, duration, amplitude)?;
        Ok(Settings {
            rig: s.rig,
            name,
            motion,
            duration,
            amplitude,
            options,
        })
    });
    let controls = row();
    let preset = settings.clone();
    button(&controls, st, "Save preset", move |s| {
        let v = preset(s)?;
        s.request = Some(Request::SavePreset(
            v.motion,
            v.duration,
            v.amplitude,
            v.options,
        ));
        Ok(())
    })
    .set_hexpand(true);
    crate::file_button(&controls, st, "Load motion", Request::LoadMotion).set_hexpand(true);
    panel.append(&controls);
    let report = wrap();
    let output = report.clone();
    let stored = Rc::new(RefCell::new(None::<Candidate>));
    let candidate = stored.clone();
    let read = settings.clone();
    let owner = panel.downgrade();
    let actions = row();
    button(&actions, st, "Preview draft", move |s| {
        candidate.borrow_mut().take();
        output.set_text("");
        let app = owner
            .upgrade()
            .and_then(|p| p.root())
            .and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|w| w.application())
            .ok_or("Preview needs an application window")?;
        let generated = Candidate::build(s, read(s)?)?;
        let state = generated.preview(s)?;
        crate::preview::open_with_looping(
            &app,
            &Rc::new(RefCell::new(state)),
            generated.settings.motion.describe().looping,
        );
        output.set_text(&generated.report());
        candidate.replace(Some(generated));
        Ok(())
    })
    .set_hexpand(true);
    let commit = button(&actions, st, "Add clip", move |s| {
        let candidate = stored.borrow();
        let generated = candidate
            .as_ref()
            .ok_or("Preview the recipe before adding it")?;
        generated.commit(s, &settings(s)?)
    });
    commit.set_hexpand(true);
    commit.add_css_class("primary");
    panel.append(&actions);
    panel.append(&report);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recipe_preview_commit_guard_and_undo() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 3, None)?;
        let settings = Settings {
            rig: s.rig,
            name: "Stride".into(),
            motion: Motion::Walk,
            duration: TICKS_PER_SECOND,
            amplitude: 1.,
            options: RecipeOptions {
                root_motion: true,
                ..Default::default()
            },
        };
        let initial = s.doc.project().clone();
        let draft = Candidate::build(&s, settings.clone())?;
        let preview = draft.preview(&mut s)?;
        assert_eq!(s.doc.project(), &initial);
        assert_eq!(s.doc.revision(), 3);
        let mut stale = settings.clone();
        stale.amplitude = 0.9;
        assert!(draft.commit(&mut s, &stale).is_err());
        draft.commit(&mut s, &settings)?;
        assert_eq!(s.doc.revision(), 4);
        assert_eq!(preview.pose(FRAME * 7)?, s.pose(FRAME * 7)?);
        assert!(draft.commit(&mut s, &settings).is_err());
        s.history(false)?;
        assert_eq!(s.doc.project(), &initial);
        Ok(())
    }
    #[test]
    fn role_mapping_is_explicit_and_rejects_ambiguous_names() {
        let mut p = luma_document::demo();
        let r = &mut p.rigs[0];
        let thigh = r
            .bones
            .iter_mut()
            .find(|b| b.role.as_deref() == Some("thigh_left"))
            .unwrap();
        thigh.role = None;
        let mut duplicate = thigh.clone();
        assert_eq!(suggest(r, Motion::Walk, true).len(), 1);
        duplicate.id = BoneId::new();
        duplicate.name = "Thigh-left".into();
        r.bones.push(duplicate);
        assert!(suggest(r, Motion::Walk, true).is_empty());
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn native_recipe_preview() {
        gtk::init().unwrap();
        crate::style();
        let app = gtk::Application::builder()
            .application_id("studio.luma.RecipeTest")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        let model = Rc::new(RefCell::new(
            State::new(luma_document::demo(), 1, None).unwrap(),
        ));
        let panel = column();
        controls(&panel, &model, &model.borrow());
        let window = gtk::ApplicationWindow::builder()
            .application(&app)
            .child(&panel)
            .default_width(400)
            .default_height(880)
            .build();
        window.add_css_class("luma");
        window.present();
        fn pump() {
            let until = std::time::Instant::now() + std::time::Duration::from_millis(280);
            while std::time::Instant::now() < until {
                gtk::glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        fn find(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
            if let Some(b) = w.downcast_ref::<gtk::Button>()
                && b.label().as_deref() == Some(label)
            {
                return Some(b.clone());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(b) = find(&c, label) {
                    return Some(b);
                }
                child = c.next_sibling();
            }
            None
        }
        let menu = panel
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        menu.set_selected(1);
        pump();
        find(panel.as_ref(), "Preview draft")
            .unwrap()
            .emit_clicked();
        pump();
        assert_eq!(app.windows().len(), 2, "{}", model.borrow().status);
        assert_eq!(model.borrow().doc.revision(), 1);
        find(panel.as_ref(), "Add clip").unwrap().emit_clicked();
        assert_eq!(
            model.borrow().doc.revision(),
            2,
            "{}",
            model.borrow().status
        );
        assert_eq!(model.borrow().clip().unwrap().name, "Walk 1");
        for win in app.windows() {
            win.destroy();
        }
        pump();
    }
}
