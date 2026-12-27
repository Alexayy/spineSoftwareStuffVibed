//! Runtime player preview. The editor and preview never share playheads or history.
use crate::{
    Shared,
    panels::{column, pack, row, text, title},
};
use gtk::{
    Box as Panel,
    cairo::{Context, Format, ImageSurface},
    glib,
    prelude::*,
};
use luma_core::*;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

struct Preview {
    project: Project,
    player: Player,
    plan: PlaybackPlan,
    paused: bool,
    camera: Option<luma_io::Camera>,
    events: Vec<String>,
    dirty: bool,
}
impl Preview {
    fn new(st: &crate::session::State, looping: bool) -> Result<Self> {
        let rig = Arc::new(st.rig().clone());
        let mut plan = PlaybackPlan::new(rig.id);
        plan.skins = st.active_skins();
        if let Some(clip) = st.clip.or_else(|| rig.clips.first().map(|c| c.id)) {
            plan.tracks.insert(
                0,
                TrackPlan {
                    alpha: 1.,
                    speed: 1.,
                    additive: false,
                    mask: None,
                    entries: vec![PlayEntry {
                        clip,
                        delay: 0,
                        options: PlayOptions {
                            looping,
                            ..Default::default()
                        },
                    }],
                },
            );
        }
        let player = plan.instantiate(rig)?;
        Ok(Self {
            project: st.doc.project().clone(),
            player,
            plan,
            paused: false,
            camera: None,
            events: vec![],
            dirty: true,
        })
    }
    fn replay(&mut self, plan: PlaybackPlan) -> Result<()> {
        let player = plan.instantiate(Arc::new(self.player.rig().clone()))?;
        self.player = player;
        self.plan = plan;
        self.paused = false;
        self.events.clear();
        self.camera = None;
        Ok(())
    }
    fn collect(&mut self) {
        for item in self.player.drain_notifications() {
            let name = match item.kind {
                NotificationKind::Authored(e) => e.name,
                other => format!("{other:?}"),
            };
            let clip = self.player.rig().clip(item.clip).map_or("?", |c| &c.name);
            self.events.push(format!(
                "T{}   {clip}   {:.3}s    {name}",
                item.track,
                item.tick as f64 / TICKS_PER_SECOND as f64
            ));
        }
        self.events.drain(..self.events.len().saturating_sub(4));
    }
    fn draw(&mut self, c: &Context, w: u32, h: u32, bones: bool) -> Result<()> {
        if w == 0 || h == 0 {
            return Ok(());
        }
        let pose = self.player.pose()?;
        let camera = self.camera.get_or_insert_with(|| {
            let mut cam = luma_io::Camera::fit(&pose, w, h);
            cam.zoom *= 0.74;
            cam
        });
        camera.width = w;
        camera.height = h;
        let mut raw = crate::renderer::rgba(&self.project, &pose, *camera)?;
        for px in raw.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            let component = |x: u8| (u32::from(x) * a + 127) / 255;
            let value =
                (a << 24) | (component(px[0]) << 16) | (component(px[1]) << 8) | component(px[2]);
            px.copy_from_slice(&value.to_ne_bytes());
        }
        c.set_source_rgb(0.084, 0.106, 0.145);
        c.paint().map_err(|e| e.to_string())?;
        let surface =
            ImageSurface::create_for_data(raw, Format::ARgb32, w as i32, h as i32, w as i32 * 4)
                .map_err(|e| e.to_string())?;
        c.set_source_surface(surface, 0., 0.)
            .and_then(|_| c.paint())
            .map_err(|e| e.to_string())?;
        if bones {
            c.set_source_rgb(0.38, 0.88, 0.77);
            c.set_line_width(2.);
            for b in &self.player.rig().bones {
                if pose.inactive_bones.contains(&b.id) {
                    continue;
                }
                let m = pose.world[&b.id];
                let [x, y] = camera.screen([m.x, m.y]);
                let [u, v] = camera.screen(m.point([b.length, 0.]));
                c.move_to(x, y);
                c.line_to(u, v);
                c.stroke().map_err(|e| e.to_string())?;
                c.arc(x, y, 3., 0., std::f64::consts::TAU);
                c.fill().map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}
fn spin(parent: &Panel, label: &str, min: f64, max: f64, step: f64, value: f64) -> gtk::SpinButton {
    let line = row();
    pack(&line, &text(label));
    let entry = gtk::SpinButton::with_range(min, max, step);
    entry.set_value(value);
    entry.set_width_chars(6);
    line.append(&entry);
    parent.append(&line);
    entry
}
fn check(parent: &Panel, name: &str, on: bool) -> gtk::CheckButton {
    let widget = gtk::CheckButton::with_label(name);
    widget.set_active(on);
    parent.append(&widget);
    widget
}
fn list(parent: &Panel, items: Vec<String>, index: usize) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(&items.iter().map(String::as_str).collect::<Vec<_>>());
    d.set_selected(index as u32);
    d.set_enable_search(items.len() > 8);
    pack(parent, &d);
    d
}

fn preset_path(id: RigId, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|x| x.is_alphanumeric() || " _-".contains(x))
    {
        return Err("Use a preset name with letters, digits, spaces or underscores".into());
    }
    Ok(crate::files::data_dir()
        .join("previews")
        .join(id.to_string())
        .join(format!("{name}.rigpreview.json")))
}
fn save_plan(plan: &PlaybackPlan, path: PathBuf) -> Result<()> {
    use std::io::Write;
    let data = serde_json::to_vec_pretty(plan).map_err(|e| e.to_string())?;
    if data.len() > 2 << 20 {
        return Err("Preview preset too large".into());
    }
    let dir = path.parent().ok_or("Missing preview directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = dir.join(format!(".{}.tmp", ProjectId::new()));
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = file
        .write_all(&data)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::hard_link(&temp, &path));
    let _ = fs::remove_file(temp);
    result.map_err(|e| format!("Save to a new preset name. {e}"))
}
fn read_plan(path: PathBuf) -> Result<PlaybackPlan> {
    let info = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > 2 << 20 {
        return Err("Invalid preset file".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[derive(Clone)]
struct Inputs {
    rate: crate::timing::Rate,
    start: gtk::SpinButton,
    end: gtk::SpinButton,
    attachment: gtk::SpinButton,
    order: gtk::SpinButton,
    track: gtk::SpinButton,
    clip: gtk::DropDown,
    alpha: gtk::SpinButton,
    speed: gtk::SpinButton,
    fade: gtk::SpinButton,
    delay: gtk::SpinButton,
    looping: gtk::CheckButton,
    direction: gtk::DropDown,
    table: gtk::CheckButton,
    source: gtk::DropDown,
    summary: gtk::Label,
    additive: gtk::CheckButton,
    hold: gtk::CheckButton,
    mask: gtk::DropDown,
    ease: gtk::CheckButton,
    outgoing: gtk::SpinButton,
}
impl Inputs {
    fn index(&self) -> u32 {
        self.track.value_as_int() as u32
    }
    fn options(&self, rig: &Rig) -> TrackPlan {
        TrackPlan {
            speed: self.speed.value(),
            alpha: self.alpha.value(),
            additive: self.additive.is_active(),
            mask: rig
                .bones
                .get((self.mask.selected() as usize).wrapping_sub(1))
                .map(|b| b.id),
            entries: vec![],
        }
    }
    fn transition(&self) -> Transition {
        let curve = if self.ease.is_active() {
            Curve::Bezier {
                outgoing: [0.4, 0.],
                incoming: [0.6, 1.],
            }
        } else {
            Curve::Linear
        };
        Transition {
            duration: self.rate.ticks(self.fade.value()),
            curve,
            hold_previous: self.hold.is_active(),
            outgoing_events_until: self.outgoing.value(),
            attachment_threshold: self.attachment.value(),
            order_threshold: self.order.value(),
        }
    }
    fn load_rule(&self, rule: Transition) {
        self.fade.set_value(self.rate.frames(rule.duration));
        self.attachment.set_value(rule.attachment_threshold);
        self.order.set_value(rule.order_threshold);
        self.hold.set_active(rule.hold_previous);
        self.ease
            .set_active(matches!(rule.curve, Curve::Bezier { .. }));
        self.outgoing.set_value(rule.outgoing_events_until);
    }
    fn clip_id(&self, rig: &Rig) -> Result<ClipId> {
        rig.clips
            .get(self.clip.selected() as usize)
            .map(|c| c.id)
            .ok_or_else(|| "Select an animation".into())
    }
    fn pair(&self, rig: &Rig) -> Result<(ClipId, ClipId)> {
        let from = rig
            .clips
            .get(self.source.selected() as usize)
            .ok_or("Select the source clip")?
            .id;
        Ok((from, self.clip_id(rig)?))
    }
    fn show_rules(&self, p: &Preview) {
        let mut names = vec![format!(
            "Default    {:.2} frames",
            self.rate.frames(p.plan.default_transition.duration)
        )];
        for t in p.plan.transitions.iter().take(16) {
            let name = |id| p.player.rig().clip(id).map_or("?", |c| c.name.as_str());
            names.push(format!(
                "{} → {}    {:.2} f",
                name(t.from),
                name(t.to),
                self.rate.frames(t.rule.duration)
            ));
        }
        if p.plan.transitions.len() > 16 {
            names.push(format!("… and {} more", p.plan.transitions.len() - 16));
        }
        self.summary.set_text(&names.join(
            "
",
        ));
    }
    fn update_pair(&self, p: &mut Preview, rule: Option<Transition>) -> Result<()> {
        let (from, to) = self.pair(p.player.rig())?;
        p.player.set_transition(from, to, rule)?;
        p.plan.transitions.retain(|r| r.from != from || r.to != to);
        if let Some(rule) = rule {
            p.plan.transitions.push(ClipTransition { from, to, rule });
        }
        self.table.set_active(true);
        self.show_rules(p);
        Ok(())
    }
    fn play(&self, p: &mut Preview, queue: bool) -> Result<()> {
        let track = self.index();
        let clip = self.clip_id(p.player.rig())?;
        let options = PlayOptions {
            start: self.rate.ticks(self.start.value()),
            end: (self.end.value() > 0.).then(|| self.rate.ticks(self.end.value())),
            looping: self.looping.is_active(),
            direction: match self.direction.selected() {
                1 => Direction::Reverse,
                2 => Direction::ReverseWithEvents,
                _ => Direction::Forward,
            },
            transition: (!self.table.is_active()).then(|| self.transition()),
        };
        let mut player = p.player.clone();
        let mut plan = self.options(player.rig());
        let delay = if queue {
            self.rate.ticks(self.delay.value())
        } else {
            0
        };
        if queue {
            player.enqueue_with(track, clip, delay, options)?;
            plan = p
                .plan
                .tracks
                .get(&track)
                .ok_or("Play a track before queuing")?
                .clone();
        } else {
            player.play_with(track, clip, options)?;
            plan.configure(&mut player, track)?;
        }
        plan.entries.push(PlayEntry {
            clip,
            delay,
            options,
        });
        p.plan.tracks.insert(track, plan);
        p.player = player;
        p.paused = false;
        Ok(())
    }
    fn sync(&self, p: &Preview) {
        self.show_rules(p);
        let index = self.index();
        let Some(plan) = p.plan.tracks.get(&index) else {
            return;
        };
        let rig = p.player.rig();
        if let Some(pos) = rig
            .clips
            .iter()
            .position(|c| Some(c.id) == p.player.current(index))
        {
            self.clip.set_selected(pos as u32);
        }
        self.alpha.set_value(plan.alpha);
        self.speed.set_value(plan.speed);
        self.additive.set_active(plan.additive);
        self.mask.set_selected(
            rig.bones
                .iter()
                .position(|b| Some(b.id) == plan.mask)
                .map_or(0, |i| i as u32 + 1),
        );
        if let Some(e) = plan.entries.iter().rev().nth(p.player.queue_len(index)) {
            self.looping.set_active(e.options.looping);
            self.delay.set_value(self.rate.frames(e.delay));
            self.start.set_value(self.rate.frames(e.options.start));
            self.end
                .set_value(self.rate.frames(e.options.end.unwrap_or_default()));
            self.direction.set_selected(match e.options.direction {
                Direction::Forward => 0,
                Direction::Reverse => 1,
                Direction::ReverseWithEvents => 2,
            });
            self.table.set_active(e.options.transition.is_none());
            let previous = plan.entries.iter().rev().nth(p.player.queue_len(index) + 1);
            let pair = previous.and_then(|prev| {
                p.plan
                    .transitions
                    .iter()
                    .find(|t| t.from == prev.clip && t.to == e.clip)
                    .map(|t| t.rule)
            });
            self.load_rule(
                e.options
                    .transition
                    .or(pair)
                    .unwrap_or(p.plan.default_transition),
            );
        }
    }
}

pub fn open(app: &gtk::Application, state: &Shared) {
    open_with_looping(app, state, true);
}

pub fn open_with_looping(app: &gtk::Application, state: &Shared, repeat: bool) {
    let initial = match Preview::new(&state.borrow(), repeat) {
        Ok(p) => p,
        Err(e) => {
            gtk::AlertDialog::builder()
                .message("Cannot preview this rig")
                .detail(e)
                .build()
                .show(app.active_window().as_ref());
            return;
        }
    };
    let rate = state.borrow().timing.rate;
    let rig = initial.player.rig();
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title(format!("Luma   /   {}   ·   Runtime preview", rig.name))
        .default_width(1000)
        .default_height(770)
        .build();
    win.add_css_class("luma");
    let root = row();
    let center = column();
    let side = column();
    side.add_css_class("sidebar");
    let controls = gtk::ScrolledWindow::new();
    controls.set_width_request(350);
    controls.set_hexpand(false);
    controls.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    controls.set_child(Some(&side));
    let area = gtk::DrawingArea::new();
    area.set_vexpand(true);
    center.append(&area);
    let monitor = text("");
    monitor.add_css_class("readout");
    center.append(&monitor);
    let events = text("");
    events.set_lines(4);
    events.set_height_request(74);
    center.append(&events);
    let actions = row();
    actions.add_css_class("toolbar");
    center.append(&actions);
    let msg = text("Preview uses a snapshot. Reopen it after editing the rig.");
    msg.add_css_class("status");
    center.append(&msg);
    pack(&root, &center);
    root.append(&controls);
    win.set_child(Some(&root));
    title(&side, "RUNTIME   /   TRACK");
    let track = spin(&side, "Track", 0., 255., 1., 0.);
    let clip = list(
        &side,
        rig.clips.iter().map(|c| c.name.clone()).collect(),
        rig.clips
            .iter()
            .position(|c| Some(c.id) == initial.player.current(0))
            .unwrap_or(0),
    );
    let toggles = row();
    let looping = check(&toggles, "Loop", repeat);
    let additive = check(&toggles, "Additive", false);
    side.append(&toggles);
    let direction = list(
        &side,
        vec![
            "Forward".into(),
            "Reverse · silent".into(),
            "Reverse · emit events".into(),
        ],
        0,
    );
    direction.set_tooltip_text(Some("Direction for Play now or Queue. Reverse starts at the range end and keeps lifecycle messages."));
    let alpha = spin(&side, "Alpha", 0., 1., 0.01, 1.);
    let speed = spin(&side, "Speed", 0.01, 16., 0.01, 1.);
    let mask = list(
        &side,
        std::iter::once("All bones".to_string())
            .chain(rig.bones.iter().map(|b| format!("{} and children", b.name)))
            .collect(),
        0,
    );
    let advanced = column();
    let more = gtk::Expander::new(Some("Playback range and switch thresholds"));
    more.set_child(Some(&advanced));
    let start = spin(&advanced, "Start frame", 0., 20736000., 0.01, 0.);
    let end = spin(&advanced, "End (0 = full clip)", 0., 20736000., 0.01, 0.);
    let attachment = spin(&advanced, "Attachments", 0., 1., 0.01, 0.5);
    let order = spin(&advanced, "Draw order", 0., 1., 0.01, 0.5);
    title(&side, &format!("TRANSITION   /   {} FPS", rate.label()));
    let fade = spin(&side, "Fade", 0., 3600., 1., 6.);
    let delay = spin(&side, "Queue delay", 0., 3600., 1., 0.);
    let outgoing = spin(&side, "Outgoing events until", 0., 1., 0.01, 0.);
    let toggles = row();
    let hold = check(&toggles, "Hold previous", false);
    let ease = check(&toggles, "Ease", false);
    side.append(&toggles);
    side.append(&more);
    let table = check(&side, "Use transition table", false);
    table.set_tooltip_text(Some("For Play now or Queue, look up the incoming pair or default. Uncheck for an explicit override."));
    let rules = column();
    let table_ui = gtk::Expander::new(Some("Directional mix rules"));
    table_ui.set_child(Some(&rules));
    side.append(&table_ui);
    title(&rules, "FROM   /   TO SELECTED CLIP ABOVE");
    let source = list(
        &rules,
        rig.clips.iter().map(|c| c.name.clone()).collect(),
        0,
    );
    let summary = text("");
    summary.set_wrap(true);
    summary.set_max_width_chars(32);
    let input = Inputs {
        direction,
        source,
        summary,
        table,
        rate,
        start,
        end,
        attachment,
        order,
        track,
        clip,
        alpha,
        speed,
        mask,
        looping,
        additive,
        fade,
        delay,
        hold,
        ease,
        outgoing,
    };
    input.show_rules(&initial);
    let view = Rc::new(RefCell::new(initial));
    let action = |parent: &Panel, label: &str, f: fn(&Inputs, &mut Preview) -> Result<()>| {
        let b = gtk::Button::with_label(label);
        let model = view.clone();
        let msg = msg.clone();
        let input = input.clone();
        b.connect_clicked(move |_| {
            let mut p = model.borrow_mut();
            let result = f(&input, &mut p);
            p.dirty = true;
            msg.set_text(&result.err().unwrap_or_default());
        });
        pack(parent, &b);
        b
    };
    let pair_controls = row();
    action(&pair_controls, "Set pair", |i, p| {
        i.update_pair(p, Some(i.transition()))
    })
    .set_tooltip_text(Some(
        "Save the fade, curve, hold and switch thresholds as a directional rule.",
    ));
    action(&pair_controls, "Read pair", |i, p| {
        let (from, to) = i.pair(p.player.rig())?;
        let t = p
            .plan
            .transitions
            .iter()
            .find(|t| t.from == from && t.to == to)
            .ok_or("No pair rule. The default applies.")?;
        i.load_rule(t.rule);
        Ok(())
    });
    action(&pair_controls, "Remove", |i, p| i.update_pair(p, None));
    rules.append(&pair_controls);
    let defaults = row();
    action(&defaults, "Set default", |i, p| {
        let rule = i.transition();
        p.player.set_default_transition(rule)?;
        p.plan.default_transition = rule;
        i.table.set_active(true);
        i.show_rules(p);
        Ok(())
    });
    action(&defaults, "Read default", |i, p| {
        i.load_rule(p.plan.default_transition);
        Ok(())
    });
    rules.append(&defaults);
    rules.append(&input.summary);
    let buttons = row();
    action(&buttons, "Play now", |i, p| i.play(p, false)).add_css_class("primary");
    action(&buttons, "Queue", |i, p| i.play(p, true)).set_tooltip_text(Some(
        "Append this clip and delay. Uses the existing track speed, mask and alpha.",
    ));
    side.append(&buttons);
    action(&side, "Apply track settings", |i, p| {
        let index = i.index();
        let mut options = i.options(p.player.rig());
        let plan = p.plan.tracks.get_mut(&index).ok_or("Missing track")?;
        options.configure(&mut p.player, index)?;
        std::mem::swap(&mut plan.entries, &mut options.entries);
        *plan = options;
        Ok(())
    })
    .set_tooltip_text(Some(
        "Update alpha, speed, mask and blend mode without restarting",
    ));
    let stop = row();
    action(&stop, "Fade out", |i, p| {
        p.player
            .stop(i.index(), StopMode::Fade(i.rate.ticks(i.fade.value())))?;
        p.plan.tracks.remove(&i.index());
        Ok(())
    });
    action(&stop, "Clear track", |i, p| {
        p.player.stop(i.index(), StopMode::Clear)?;
        p.plan.tracks.remove(&i.index());
        Ok(())
    });
    side.append(&stop);
    action(&advanced, "Release held channels", |i, p| {
        p.player.release_held(i.index())
    });
    let seek = spin(&side, "Seek to frame", 0., 20736000., 0.01, 0.);
    let go = gtk::Button::with_label("Seek and pause");
    let model = view.clone();
    let tr = input.track.clone();
    let note = msg.clone();
    go.connect_clicked(move |_| {
        let mut p = model.borrow_mut();
        let result = p
            .player
            .seek(tr.value_as_int() as u32, rate.ticks(seek.value()));
        if result.is_ok() {
            p.paused = true;
            p.dirty = true;
        }
        note.set_text(&result.err().unwrap_or_default());
    });
    let navigation = row();
    action(&navigation, "‹ Frame", |i, p| {
        p.player.seek_relative(i.index(), -i.rate.ticks(1.))?;
        p.paused = true;
        Ok(())
    });
    pack(&navigation, &go);
    action(&navigation, "Frame ›", |i, p| {
        p.player.seek_relative(i.index(), i.rate.ticks(1.))?;
        p.paused = true;
        Ok(())
    });
    side.append(&navigation);
    action(&side, "Reset physics", |_, p| {
        p.player.reset_physics()?;
        p.paused = true;
        Ok(())
    });
    title(&side, "LOCAL PRESETS");
    let name = gtk::Entry::new();
    name.set_placeholder_text(Some("New preset name"));
    side.append(&name);
    let line = row();
    for save in [true, false] {
        let b = gtk::Button::with_label(if save { "Save preset" } else { "Load preset" });
        let model = view.clone();
        let name = name.clone();
        let note = msg.clone();
        let input = input.clone();
        b.connect_clicked(move |_| {
            let mut p = model.borrow_mut();
            let result = (|| -> Result<()> {
                let path = preset_path(p.plan.rig, &name.text())?;
                if save {
                    save_plan(&p.plan, path)?;
                } else {
                    let plan = read_plan(path)?;
                    p.replay(plan)?;
                    input.sync(&p);
                    p.dirty = true;
                }
                Ok(())
            })();
            note.set_text(&result.err().unwrap_or_else(|| {
                if save {
                    "Preset saved".into()
                } else {
                    "Preset loaded".into()
                }
            }));
        });
        pack(&line, &b);
    }
    side.append(&line);
    let bones = check(&actions, "Bones", view.borrow().project.assets.is_empty());
    let mute = check(&actions, "Mute events", false);
    let model = view.clone();
    mute.connect_toggled(move |_| model.borrow_mut().dirty = true);
    let drawing = area.clone();
    bones.connect_toggled(move |_| drawing.queue_draw());
    action(&actions, "Pause / resume", |_, p| {
        p.paused = !p.paused;
        Ok(())
    });
    action(&actions, "Step", |i, p| {
        p.paused = true;
        p.player.advance(i.rate.ticks(1.))
    });
    action(&actions, "Replay", |_, p| p.replay(p.plan.clone()));
    action(&actions, "Fit", |_, p| {
        p.camera = None;
        Ok(())
    });
    let model = view.clone();
    let sync = input.clone();
    let track_copy = sync.track.downgrade();
    let track = sync.track.clone();
    // Avoid a strong reference from the track widget back to its controls.
    let track_change = Cell::new(Some(track.connect_value_changed(move |_| {
        let mut p = model.borrow_mut();
        sync.sync(&p);
        p.dirty = true;
    })));
    win.connect_destroy(move |_| {
        if let (Some(t), Some(handler)) = (track_copy.upgrade(), track_change.take()) {
            t.disconnect(handler);
        }
    });
    let model = view.clone();
    let note = msg.clone();
    area.set_draw_func(move |_, c, w, h| {
        let mut p = model.borrow_mut();
        if let Err(e) = p.draw(c, w as u32, h as u32, bones.is_active()) {
            p.paused = true;
            note.set_text(&e);
        }
    });
    let weak = win.downgrade();
    let mut last = Instant::now();
    let mut fraction = 0.;
    glib::timeout_add_local(Duration::from_millis(16), move || {
        if !weak.upgrade().is_some_and(|w| w.is_visible()) {
            return glib::ControlFlow::Break;
        }
        let mut p = view.borrow_mut();
        let now = Instant::now();
        let elapsed = now.duration_since(last).as_secs_f64();
        last = now;
        if !p.paused {
            let ticks = elapsed * TICKS_PER_SECOND as f64 + fraction;
            fraction = ticks.fract();
            if let Err(e) = p.player.advance(ticks.floor() as i64) {
                p.paused = true;
                msg.set_text(&e);
            }
            p.dirty = true;
        }
        if p.dirty {
            p.dirty = false;
            if mute.is_active() {
                p.player.drain_notifications();
                p.events.clear();
            } else {
                p.collect();
            }
            events.set_text(&p.events.join("\n"));
            let tr = input.index();
            let active = p
                .player
                .active_tracks()
                .map(|t| format!("{t}"))
                .collect::<Vec<_>>()
                .join(" ");
            let clip = p
                .player
                .current(tr)
                .and_then(|id| p.player.rig().clip(id).ok())
                .map_or("Empty", |c| &c.name);
            let dir = match p.player.direction(tr) {
                Some(Direction::Reverse | Direction::ReverseWithEvents) => "◀",
                Some(Direction::Forward) => "▶",
                None => "",
            };
            let held = p.player.held_targets(tr).map_or(0, |v| v.len());
            let tick = p.player.time(tr).unwrap_or(0);
            monitor.set_text(&format!(
                "  {dir}  {clip}   F {:.1}   ·   {} queued   ·   {held} held   ·   Tracks   {active}",
                rate.frames(tick),
                p.player.queue_len(tr)
            ));
            area.queue_draw();
        }
        glib::ControlFlow::Continue
    });
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::State;

    #[test]
    fn original_v1_preset_defaults_to_forward_and_implicit_linear_transitions() -> Result<()> {
        let st = State::new(luma_document::demo(), 7, None)?;
        let mut view = Preview::new(&st, true)?;
        let old = serde_json::json!({
            "version":1,"rig":st.rig,"skins":[],
            "tracks":{"0":{
                "speed":1.0,"alpha":1.0,"additive":false,"mask":null,
                "entries":[{"clip":st.rig().clips[0].id,"delay":0,"options":{
                    "start":0,"end":null,"looping":true,"transition":null
                }}]
            }}
        });
        let decoded: PlaybackPlan = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(decoded, view.plan);
        assert_eq!(serde_json::to_value(&decoded).unwrap(), old);
        view.replay(decoded)?;
        view.player.advance(FRAME)?;
        assert_eq!(view.player.time(0), Some(FRAME));
        assert_eq!(view.player.direction(0), Some(Direction::Forward));
        Ok(())
    }

    #[test]
    fn preview_preset_roundtrip_retains_queue_and_rejects_stale_and_duplicate_paths() -> Result<()>
    {
        let st = State::new(luma_document::demo(), 7, None)?;
        let mut view = Preview::new(&st, true)?;
        let mut plan = view.plan.clone();
        plan.default_transition = Transition::linear(500);
        plan.transitions.push(ClipTransition {
            from: st.rig().clips[0].id,
            to: st.rig().clips[1].id,
            rule: Transition::linear(250),
        });
        plan.tracks.get_mut(&0).unwrap().entries[0]
            .options
            .direction = Direction::Reverse;
        let entry = PlayEntry {
            clip: st.rig().clips[1].id,
            options: PlayOptions {
                looping: true,
                transition: Some(Transition::linear(FRAME * 2)),
                ..Default::default()
            },
            delay: FRAME,
        };
        plan.tracks.get_mut(&0).unwrap().entries.push(entry);
        let path = std::env::temp_dir().join(format!("{}.rigpreview.json", ProjectId::new()));
        save_plan(&plan, path.clone())?;
        assert!(save_plan(&plan, path.clone()).is_err());
        let loaded = read_plan(path.clone())?;
        fs::remove_file(path).map_err(|e| e.to_string())?;
        assert_eq!(loaded, plan);
        view.replay(loaded)?;
        assert_eq!(view.player.queue_len(0), 1);
        assert_eq!(view.player.direction(0), Some(Direction::Reverse));
        let previous = view.player.pose()?;
        plan.rig = RigId::new();
        assert!(view.replay(plan).is_err());
        assert_eq!(view.player.pose()?, previous);
        assert_eq!(st.doc.revision(), 7);
        assert!(preset_path(st.rig, "../bad").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn native_runtime_preview() {
        gtk::init().unwrap();
        crate::style();
        let app = gtk::Application::builder()
            .application_id("studio.luma.RuntimeTest")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        let model = Rc::new(RefCell::new(
            State::new(luma_document::demo(), 5, None).unwrap(),
        ));
        open(&app, &model);
        let win = app.active_window().unwrap();
        fn pump() {
            let until = Instant::now() + Duration::from_millis(150);
            while Instant::now() < until {
                glib::MainContext::default().iteration(false);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Button> {
            if let Some(b) = w.downcast_ref::<gtk::Button>()
                && b.label().as_deref() == Some(name)
            {
                return Some(b.clone());
            }
            let mut next = w.first_child();
            while let Some(c) = next {
                if let Some(b) = find(&c, name) {
                    return Some(b);
                }
                next = c.next_sibling();
            }
            None
        }
        fn prepare(w: &gtk::Widget) {
            if let Some(expander) = w.downcast_ref::<gtk::Expander>()
                && expander.label().as_deref() == Some("Directional mix rules")
            {
                expander.set_expanded(true)
            }
            if let Some(drop) = w.downcast_ref::<gtk::DropDown>()
                && let Some(selected) = drop
                    .selected_item()
                    .and_then(|o| o.downcast::<gtk::StringObject>().ok())
                && selected.string() == "Forward"
            {
                drop.set_selected(2);
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                prepare(&c);
                child = c.next_sibling();
            }
        }
        fn contains(w: &gtk::Widget, s: &str) -> bool {
            if w.downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains(s))
            {
                return true;
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if contains(&c, s) {
                    return true;
                }
                child = c.next_sibling();
            }
            false
        }
        pump();
        prepare(win.as_ref());
        pump();
        for label in [
            "Pause / resume",
            "Step",
            "Seek and pause",
            "Reset physics",
            "Frame ›",
            "‹ Frame",
            "Set default",
            "Set pair",
            "Read pair",
            "Read default",
            "Remove",
            "Play now",
            "Apply track settings",
            "Queue",
            "Replay",
            "Fade out",
            "Play now",
            "Clear track",
            "Play now",
            "Fit",
        ] {
            let b = find(win.as_ref(), label).unwrap_or_else(|| panic!("Missing {label}"));
            b.emit_clicked();
            pump();
            match label {
                "Set pair" => assert!(contains(win.as_ref(), "Idle → Idle")),
                "Remove" => assert!(!contains(win.as_ref(), "Idle → Idle")),
                "Play now" | "Replay" => assert!(contains(win.as_ref(), "◀  Idle")),
                _ => (),
            }
        }
        assert_eq!(model.borrow().doc.revision(), 5);
        assert_eq!(model.borrow().tick, 0);
        win.destroy();
        pump();
    }
}
