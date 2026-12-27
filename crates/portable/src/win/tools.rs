use super::*;
use luma_document::{library, pose};
pub(super) const GRAPH: usize = 400;
pub(super) const PAINT: usize = 401;
pub(super) const CHANNEL: usize = 402;
pub(super) const PREV_SLOT: usize = 403;
pub(super) const NEXT_SLOT: usize = 404;
pub(super) const BONE_UP: usize = 405;
pub(super) const BONE_DOWN: usize = 406;
pub(super) const PLUS: usize = 407;
pub(super) const MINUS: usize = 408;
pub(super) const PREV_KEY: usize = 409;
pub(super) const NEXT_KEY: usize = 410;
pub(super) const SKELETON: usize = 411;
pub(super) const ATLAS: usize = 412;
pub(super) const RECOVER: usize = 413;
pub(super) const FRAMES: usize = 414;
pub(super) const SIZE: usize = 415;
pub(super) const PROFILE: usize = 416;
pub(super) const READOUT: usize = 417;
type Menu = (&'static str, &'static [(usize, &'static str)]);
pub(super) const TOOL_MENUS: &[Menu] = &[
    (
        "&Rig",
        &[
            (BONE_UP, "Previous bone\tUp"),
            (BONE_DOWN, "Next bone\tDown"),
            (READOUT, "Selection details\tF2"),
            (470, "Rename bone..."),
            (486, "Set motion role..."),
            (471, "Set component value...\tF3"),
            (472, "Change bone length..."),
            (430, "Mark selected bone as target"),
            (431, "Reparent to target, preserve pose"),
            (432, "Add one bone IK"),
            (433, "Add two bone IK ending here"),
            (434, "Add physics"),
            (435, "Next constraint"),
            (436, "Decrease mix"),
            (437, "Increase mix"),
            (438, "Next solver parameter"),
            (439, "Key parameter lower"),
            (440, "Key parameter higher"),
        ],
    ),
    (
        "&Layers",
        &[
            (PREV_SLOT, "Previous slot\t["),
            (NEXT_SLOT, "Next slot\t]"),
            (473, "Rename slot..."),
            (487, "Add alternate artwork to slot..."),
            (474, "New skin..."),
            (475, "Map slot to alternate in skin"),
            (420, "Cycle attachment / hide"),
            (421, "Decrease opacity"),
            (422, "Increase opacity"),
            (423, "Cycle setup blend mode"),
            (424, "Move back"),
            (425, "Move forward"),
        ],
    ),
    (
        "&Mesh",
        &[
            (450, "Convert region to 4 × 4 grid"),
            (451, "Convert region to 12 × 12 grid"),
            (452, "Trace opaque outline"),
            (453, "Auto bind to skeleton"),
            (PAINT, "Toggle weight painting\tW"),
            (454, "Cycle brush mode"),
            (455, "Cycle radius"),
            (456, "Cycle strength"),
        ],
    ),
    (
        "&Animation",
        &[
            (GRAPH, "Toggle curve graph\tG"),
            (CHANNEL, "Next component\tTab"),
            (MINUS, "Decrease component\t−"),
            (PLUS, "Increase component\t+"),
            (PREV_KEY, "Previous key\t,"),
            (NEXT_KEY, "Next key\t."),
            (476, "Rename clip..."),
            (477, "Change duration..."),
            (478, "Insert event..."),
            (479, "Insert audio event..."),
            (460, "Apply current easing to segment"),
            (461, "Smooth channel"),
            (462, "Reverse clip into copy"),
            (463, "Mirror clip into copy"),
            (464, "Save motion..."),
            (465, "Load motion or preset..."),
            (466, "Save pose..."),
            (467, "Apply pose..."),
        ],
    ),
];
fn confirm(h: Handle, title: &str, text: &str) -> bool {
    unsafe { MessageBoxW(h, wide(text).as_ptr(), wide(title).as_ptr(), 0x121) == 1 }
}
fn next(v: usize, len: usize, back: bool) -> usize {
    if len == 0 {
        return 0;
    }
    (v + if back { len - 1 } else { 1 }) % len
}
impl Editor {
    pub(super) fn replace_scene(&mut self, scene: Scene) {
        self.recovery.clear();
        self.scene = scene;
        self.scroll = 0;
        self.graph = false;
        self.painting = false;
        self.constraint = 0;
        self.parameter = 0;
        self.goal = None;
    }
    pub(super) fn attach(&mut self, h: Handle, paths: &[PathBuf]) -> Result<()> {
        if self.gesture.is_some() {
            return Err("Finish the current drag first".into());
        }
        self.playing = false;
        let batch = self.scene.prepare_art(paths)?;
        let n = batch.layers;
        let mut message = format!("Attach {n} layer(s) to {}?\n", self.scene.bone().name);
        for cmd in batch
            .commands
            .iter()
            .filter(|c| matches!(c, Command::Import { .. }))
            .take(12)
        {
            if let Command::Import { asset, .. } = cmd {
                message.push_str(&format!(
                    "\n{}   {} × {}",
                    asset.name, asset.width, asset.height
                ));
            }
        }
        if n > 12 {
            message.push_str(&format!("\nAnd {} more", n - 12));
        }
        if !batch.notes.is_empty() {
            message.push_str(&format!(
                "\n\n{} import notes\n{}",
                batch.notes.len(),
                batch
                    .notes
                    .iter()
                    .take(8)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        }
        if !confirm(h, "Review artwork", &message) {
            return Ok(());
        }
        let start = self.scene.rig().slots.len();
        self.scene.apply(&batch.commands)?;
        self.scene.slot = (start..self.scene.rig().slots.len())
            .rev()
            .find(|&i| self.scene.rig().slots[i].attachment.is_some())
            .unwrap_or(start);
        self.scene.camera = None;
        self.status =
            format!("Attached {n} layers. Use [ and ] to select a slot. Ctrl+Z removes the batch.");
        Ok(())
    }
    fn load_other(&mut self, h: Handle, id: usize) -> Result<()> {
        if self.session.is_some() {
            return Err("Disconnect the live agent before switching projects".into());
        }
        let next = if id == RECOVER {
            std::fs::create_dir_all(&self.recovery.folder).map_err(|e| e.to_string())?;
            let Some(file) = files(
                h,
                "Recover into an unsaved copy",
                "rigproj",
                FILES,
                false,
                false,
                Some(&self.recovery.folder),
            )?
            .pop() else {
                return Ok(());
            };
            Scene::recover(file)?
        } else {
            let Some(file) = dialog(
                h,
                "Select an exported skeleton",
                "json",
                "Exported skeleton\0*.json\0",
                false,
            )?
            else {
                return Ok(());
            };
            let conversion = if id == ATLAS {
                let Some(atlas) = dialog(
                    h,
                    "Select atlas text",
                    "atlas",
                    "Atlas\0*.atlas;*.atlas.txt\0",
                    false,
                )?
                else {
                    return Ok(());
                };
                let bytes = luma_runtime::read_limited(&file, luma_io::MAX_SKELETON_JSON)?;
                luma_io::unpack_atlas(&atlas)?.convert(
                    &bytes,
                    file.file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or("Invalid filename")?,
                )?
            } else {
                let parent = file.parent().ok_or("Missing parent folder")?;
                let images = parent.join("images");
                let dir = if images.is_dir()
                    && confirm(
                        h,
                        "Source artwork",
                        "Read textures from the images subfolder? Cancel uses the JSON folder.",
                    ) {
                    images.as_path()
                } else {
                    parent
                };
                luma_io::import_skeleton(&file, dir)?
            };
            let r = conversion.report;
            let msg = format!(
                "Import {} with {} bones, {} slots and {} clips into a new unsaved document?\n\n{}",
                r.source_version,
                r.bones,
                r.slots,
                r.clips,
                r.warnings
                    .into_iter()
                    .take(10)
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            if !confirm(h, "Review conversion", &msg) {
                return Ok(());
            }
            Scene::from_project(conversion.project, 0, None, true)?
        };
        if self.may_close(h) {
            self.replace_scene(next);
            self.status = "Opened as a copy. Ctrl+S saves a new project.".into();
        }
        Ok(())
    }
    pub(super) fn tool(&mut self, h: Handle, id: usize) -> Result<()> {
        let s = &mut self.scene;
        let rig = s.rig().id;
        let channel = Channel::ALL[self.channel];
        let bone = s.bone().id;
        match id {
            SKELETON | ATLAS | RECOVER => return self.load_other(h, id),
            READOUT => {
                let slot = s.slot().map_or("None", |s| &s.name);
                let text = format!(
                    "Rig {}\nBone {}\nSlot {}\n{}\nTime {:.3} seconds\n{:?} {:.3}\n{} frames at {} pixels\nRevision {}\n{}",
                    s.rig().name,
                    s.bone().name,
                    slot,
                    s.clip().map_or("Setup pose", |c| c.name.as_str()),
                    s.tick as f64 / TICKS_PER_SECOND as f64,
                    channel,
                    s.value(channel),
                    s.frames,
                    s.size,
                    s.doc.revision(),
                    if s.dirty() {
                        "Unsaved edits"
                    } else {
                        "No pending edits"
                    }
                );
                unsafe {
                    MessageBoxW(
                        h,
                        wide(&text).as_ptr(),
                        wide("Current selection").as_ptr(),
                        64,
                    );
                }
            }
            FRAMES | SIZE => {
                if id == FRAMES {
                    s.frames = match s.frames {
                        12 => 24,
                        24 => 48,
                        48 => 96,
                        _ => 12,
                    }
                } else {
                    s.size = match s.size {
                        384 => 512,
                        512 => 1024,
                        1024 => 2048,
                        _ => 384,
                    }
                }
                self.status = format!("Sequence export   {} frames, {} px", s.frames, s.size);
            }
            PROFILE => {
                let Some(file) = dialog(
                    h,
                    "Open export profile",
                    "",
                    "Luma export profile\0*.rigexport.json\0",
                    false,
                )?
                else {
                    return Ok(());
                };
                let profile = luma_io::load_profile(&file)?;
                if let Some(path) =
                    dialog(h, "New output folder", "", "New directory\0*.*\0", true)?
                {
                    self.start_publish(path, profile)?;
                }
            }
            470..=487 => return self.form(h, id),
            BONE_UP | BONE_DOWN => {
                s.bone = next(s.bone, s.rig().bones.len(), id == BONE_UP);
                self.scroll = s.bone.saturating_sub(4);
            }
            PREV_SLOT | NEXT_SLOT => {
                s.slot = next(s.slot, s.rig().slots.len(), id == PREV_SLOT);
                self.status = format!("Selected layer {}", s.slot()?.name);
            }
            420..=425 => s.edit_slot(match id {
                420 => SlotEdit::Attachment,
                421 => SlotEdit::Opacity(-0.1),
                422 => SlotEdit::Opacity(0.1),
                423 => SlotEdit::Blend,
                424 => SlotEdit::Order(-1),
                _ => SlotEdit::Order(1),
            })?,
            CHANNEL => self.channel = (self.channel + 1) % Channel::ALL.len(),
            PLUS | MINUS => {
                return self.action(h, COLUMNS + 2 * self.channel + usize::from(id == PLUS));
            }
            GRAPH => {
                self.graph = !self.graph;
                self.painting = false;
                if self.graph {
                    self.status="Click the graph to insert. Drag keys or handles. Tab changes channel. Esc cancels.".into();
                }
            }
            PREV_KEY | NEXT_KEY | 460 | 461 => {
                let graph = Graph::new(s, channel, 200, 150);
                if id >= 460 {
                    graph.interpolate(s, id == 461)?
                } else {
                    let t = graph.track(s).ok_or("Choose a keyed component")?;
                    let key = if id == NEXT_KEY {
                        t.keys.iter().find(|k| k.tick > s.tick).or(t.keys.first())
                    } else {
                        t.keys
                            .iter()
                            .rev()
                            .find(|k| k.tick < s.tick)
                            .or(t.keys.last())
                    };
                    s.tick = key.ok_or("No keys")?.tick;
                }
            }
            430 => {
                self.goal = Some(bone);
                self.status = format!("Target set to {}", s.bone().name);
            }
            431 => s.apply(&[Command::Reparent {
                rig,
                bone,
                parent: self.goal.ok_or("Mark the intended parent first")?,
                preserve_world: true,
            }])?,
            432..=434 => {
                let solver = if id == 434 {
                    Solver::Physics {
                        bone,
                        force_bone: None,
                        settings: Box::default(),
                    }
                } else {
                    let target = self.goal.ok_or(
                        "Select an independent control bone and mark it as the target first",
                    )?;
                    let two = id == 433;
                    Solver::Ik {
                        bone: if two {
                            s.bone().parent.ok_or("Choose a child bone")?
                        } else {
                            bone
                        },
                        child: two.then_some(bone),
                        target,
                        bend_positive: true,
                    }
                };
                let label = if id == 434 { "Physics" } else { "IK" };
                let name = crate::model::unique(label, |n| {
                    s.rig().constraints.iter().any(|c| c.name == n)
                });
                let c = Constraint {
                    id: ConstraintId::new(),
                    mix: 1.,
                    solver,
                    name,
                };
                let index = s.rig().constraints.len();
                s.apply(&[Command::PutConstraint { rig, constraint: c }])?;
                self.constraint = index;
                self.parameter = 0;
            }
            435..=440 => {
                if id == 435 {
                    self.constraint = next(self.constraint, s.rig().constraints.len(), false);
                    self.parameter = 0;
                }
                let mut c = s
                    .rig()
                    .constraints
                    .get(self.constraint)
                    .ok_or("Select a constraint or add one first")?
                    .clone();
                let params = c.solver.parameters();
                if id == 438 {
                    self.parameter = next(self.parameter, params.len(), false);
                }
                let (target, mut v, label, range) = if id >= 438 {
                    let &(p, v) = params
                        .get(self.parameter)
                        .ok_or("This solver only exposes mix")?;
                    (
                        Target::Parameter {
                            constraint: c.id,
                            parameter: p,
                        },
                        v,
                        format!("{p:?}"),
                        p.range(),
                    )
                } else {
                    (
                        Target::Mix { constraint: c.id },
                        c.mix,
                        "Mix".to_string(),
                        (0., 1.),
                    )
                };
                if let Some(Value::Scalar(x)) = s
                    .clip()
                    .and_then(|clip| clip.tracks.iter().find(|t| t.target == target))
                    .and_then(|t| t.sample(s.tick))
                {
                    v = x;
                }
                if !matches!(id, 435 | 438) {
                    let step = if range.1 <= 1. {
                        0.1
                    } else {
                        v.abs().mul_add(0.1, 0.01)
                    };
                    v = (v + if matches!(id, 436 | 439) { -step } else { step })
                        .clamp(range.0, range.1);
                    let op = if let Some(clip) = s.clip {
                        Command::Key {
                            rig,
                            clip,
                            target,
                            tick: s.tick,
                            value: Value::Scalar(v),
                            curve: s.key_curve(target),
                        }
                    } else {
                        if id >= 438 {
                            return Err("Choose a clip for parameter keys".into());
                        }
                        c.mix = v;
                        Command::PutConstraint {
                            rig,
                            constraint: c.clone(),
                        }
                    };
                    s.apply(&[op])?;
                }
                self.status = format!("{}     {label}   {v:.3}", c.name);
            }
            PAINT | 450..=456 => {
                match id {
                    PAINT => self.painting = !self.painting,
                    450..=451 => {
                        s.grid(if id == 450 { 4 } else { 12 })?;
                        self.painting = true;
                    }
                    452 => {
                        s.apply(&[Command::EditMesh {
                            rig,
                            attachment: s.visible_surface()?,
                            edit: mesh::Edit::Trace {
                                threshold: 16,
                                padding: 1,
                                tolerance: 1.5,
                                limit: 256,
                            },
                        }])?;
                        self.painting = true;
                    }
                    453 => s.apply(&[Command::Bind {
                        rig,
                        attachment: s.visible_surface()?,
                        bones: s.rig().bones.iter().map(|b| b.id).collect(),
                    }])?,
                    454 => {
                        self.brush = match self.brush {
                            mesh::Brush::Add => mesh::Brush::Subtract,
                            mesh::Brush::Subtract => mesh::Brush::Replace,
                            mesh::Brush::Replace => mesh::Brush::Smooth,
                            mesh::Brush::Smooth => mesh::Brush::Add,
                        }
                    }
                    455 => {
                        self.radius = if self.radius >= 96. {
                            12.
                        } else {
                            self.radius * 2.
                        }
                    }
                    _ => {
                        self.strength = if self.strength >= 1. {
                            0.25
                        } else {
                            self.strength + 0.25
                        }
                    }
                }
                self.graph = false;
                self.status = format!(
                    "Paint {}    {:?}    Radius {} px    Strength {:.0}%    [ ] slot     W toggle",
                    if self.painting { "on" } else { "off" },
                    self.brush,
                    self.radius,
                    self.strength * 100.
                );
            }
            462 | 463 => {
                let clip = s.clip().ok_or("Choose a clip")?;
                let name = crate::model::unique(&format!("{} copy", clip.name), |n| {
                    s.rig().clips.iter().any(|c| c.name == n)
                });
                let new = ClipId::new();
                s.apply(&[Command::DuplicateClip {
                    rig,
                    clip: clip.id,
                    id: new,
                    name,
                    reverse: id == 462,
                    mirror: id == 463,
                }])?;
                s.clip = Some(new);
                s.tick = 0;
            }
            464 | 466 => {
                let (ext, bytes) = if id == 464 {
                    (
                        "rigclip",
                        library::export_clip_with_audio(
                            s.rig(),
                            s.clip.ok_or("Choose a clip")?,
                            luma_io::audio::from_pcm,
                        )?,
                    )
                } else {
                    ("rigpose", pose::export_pose(s.rig(), s.clip, s.tick)?)
                };
                if let Some(path) = dialog(
                    h,
                    "Save to motion library",
                    ext,
                    "Motion library\0*.rigpose;*.rigclip\0",
                    true,
                )? {
                    luma_io::save_motion(&path, &bytes)?
                }
            }
            465 | 467 => {
                let filter = if id == 467 {
                    "Pose\0*.rigpose\0"
                } else {
                    "Clip or preset\0*.rigclip;*.rigpreset.json\0"
                };
                let Some(file) = dialog(h, "Open motion library item", "", filter, false)? else {
                    return Ok(());
                };
                let bytes = luma_io::read_motion(&file)?;
                if id == 467 {
                    s.apply(&pose::import_pose(
                        s.rig(),
                        s.clip.ok_or("Choose a clip")?,
                        s.tick,
                        &bytes,
                    )?)?
                } else {
                    let name = crate::model::unique(
                        file.file_stem().and_then(|f| f.to_str()).unwrap_or("Clip"),
                        |n| s.rig().clips.iter().any(|c| c.name == n),
                    );
                    let cmd = if file.extension().is_some_and(|x| x == "json") {
                        library::import_preset(s.rig(), &bytes, name)?
                    } else {
                        library::import_clip_with_audio(
                            s.rig(),
                            &bytes,
                            name,
                            luma_io::audio::from_pcm,
                        )?
                    };
                    s.apply(&[cmd])?;
                    s.clip = s.rig().clips.last().map(|c| c.id);
                    s.tick = 0;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

impl Editor {
    fn form(&mut self, h: Handle, id: usize) -> Result<()> {
        let s = &mut self.scene;
        let rig = s.rig().id;
        let field = |label: &str, current: &str| prompt(h, "Luma Studio", label, current);
        let float = |v: &str| {
            v.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or("Enter a finite number")
        };
        let cmd = match id {
            487 => {
                if let Some(path) = dialog(
                    h,
                    "Add alternate to selected layer",
                    "",
                    "Artwork\0*.png;*.jpg;*.jpeg\0",
                    false,
                )? {
                    s.alternate(luma_io::import_image(&path)?)?;
                    self.status =
                        "Alternate attached. Cycle the attachment or map it in a named skin."
                            .into();
                }
                return Ok(());
            }
            486 => {
                let mut bone = s.bone().clone();
                let Some(name) = field(
                    "Motion role (blank clears the role)",
                    bone.role.as_deref().unwrap_or(""),
                )?
                else {
                    return Ok(());
                };
                bone.role = (!name.trim().is_empty()).then(|| name.trim().to_owned());
                Command::UpdateBone { rig, bone }
            }
            470 | 472 => {
                let mut bone = s.bone().clone();
                if id == 470 {
                    let Some(name) = field("Bone name", &bone.name)? else {
                        return Ok(());
                    };
                    bone.name = name;
                } else {
                    let Some(value) = field("Setup length in pixels", &bone.length.to_string())?
                    else {
                        return Ok(());
                    };
                    bone.length = float(&value)?;
                }
                Command::UpdateBone { rig, bone }
            }
            471 => {
                let channel = Channel::ALL[self.channel];
                let label = format!(
                    "{channel:?}   {}",
                    if s.clip.is_some() {
                        "Key at the playhead"
                    } else {
                        "Setup value"
                    }
                );
                if let Some(v) = field(&label, &s.value(channel).to_string())? {
                    s.change(&[(channel, float(&v)?)])?
                }
                return Ok(());
            }
            473 => {
                let mut slot = s.slot()?.clone();
                let Some(name) = field("Layer name", &slot.name)? else {
                    return Ok(());
                };
                slot.name = name;
                Command::PutSlot { rig, slot }
            }
            474 => {
                let Some(name) = field("Skin name", "")? else {
                    return Ok(());
                };
                let skin = Skin {
                    id: SkinId::new(),
                    name,
                    mappings: Default::default(),
                    bones: Default::default(),
                    constraints: Default::default(),
                };
                let id = skin.id;
                s.apply(&[Command::PutSkin { rig, skin }])?;
                s.skin = Some(id);
                return Ok(());
            }
            475 => {
                let mut skin = s
                    .rig()
                    .skins
                    .iter()
                    .find(|c| Some(c.id) == s.skin)
                    .ok_or("Choose or create a named skin")?
                    .clone();
                let slot = s.slot()?;
                let base = slot.attachment.ok_or("The setup attachment is hidden")?;
                let choices: Vec<_> = s
                    .rig()
                    .attachments
                    .iter()
                    .filter(|a| a.slot == slot.id && a.id != base)
                    .collect();
                if choices.is_empty() {
                    return Err("Add another attachment in this slot first".into());
                }
                let index = skin
                    .mappings
                    .get(&base)
                    .and_then(|current| choices.iter().position(|a| a.id == *current))
                    .map_or(0, |i| i + 1);
                if let Some(a) = choices.get(index) {
                    skin.mappings.insert(base, a.id);
                    self.status = format!("{} uses {}", skin.name, a.name);
                } else {
                    skin.mappings.remove(&base);
                    self.status = "Restored setup attachment".into();
                }
                Command::PutSkin { rig, skin }
            }
            476 => {
                let clip = s.clip().ok_or("Choose a clip first")?;
                let Some(name) = field("Clip name", &clip.name)? else {
                    return Ok(());
                };
                Command::RenameClip {
                    rig,
                    clip: clip.id,
                    name,
                }
            }
            477 => {
                let clip = s.clip().ok_or("Choose a clip first")?;
                let Some(secs) = field(
                    "Duration in seconds",
                    &(clip.duration as f64 / TICKS_PER_SECOND as f64).to_string(),
                )?
                else {
                    return Ok(());
                };
                Command::Duration {
                    rig,
                    clip: clip.id,
                    duration: (float(&secs)? * TICKS_PER_SECOND as f64).round() as i64,
                }
            }
            478 | 479 => {
                let clip = s.clip.ok_or("Choose a clip first")?;
                let Some(name) = field("Event name at the playhead", "")? else {
                    return Ok(());
                };
                let audio = if id == 479 {
                    let Some(path) = dialog(
                        h,
                        "Select audio",
                        "",
                        "Sound cue\0*.wav;*.ogg;*.mp3\0",
                        false,
                    )?
                    else {
                        return Ok(());
                    };
                    Some(luma_io::audio::import(&path)?)
                } else {
                    None
                };
                Command::AddEvent {
                    rig,
                    clip,
                    event: Event {
                        id: KeyId::new(),
                        name,
                        tick: s.tick,
                        audio,
                    },
                }
            }
            480 => {
                let Some(n) = field("Total output frames (1 to 1024)", &s.frames.to_string())?
                else {
                    return Ok(());
                };
                let Some(size) = field("Output size in pixels (1 to 4096)", &s.size.to_string())?
                else {
                    return Ok(());
                };
                let n = n.trim().parse().map_err(|_| "Invalid frame count")?;
                let size = size.trim().parse().map_err(|_| "Invalid size")?;
                luma_io::ExportProfile::images(Media::Png, n, size).validate()?;
                s.frames = n;
                s.size = size;
                self.status = format!("Export   {n} frames at {size} px");
                return Ok(());
            }
            481 => {
                if let Some(v) = field(
                    "Simulate complete cycles before rendering (0 to 16)",
                    &s.preroll.to_string(),
                )? {
                    s.preroll = v
                        .trim()
                        .parse()
                        .ok()
                        .filter(|n| *n <= 16)
                        .ok_or("Choose 0 to 16 cycles")?;
                    self.status = format!("Preroll   {} cycles", s.preroll);
                }
                return Ok(());
            }
            482 => {
                s.with_audio = !s.with_audio;
                self.status = format!("Movie audio   {}", if s.with_audio { "on" } else { "off" });
                return Ok(());
            }
            483 => {
                if let Some(job) = &self.publish {
                    job.cancel()
                }
                return Ok(());
            }
            484 => {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let mut child = std::process::Command::new(exe)
                    .arg("--new")
                    .spawn()
                    .map_err(|e| e.to_string())?;
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            485 => {
                let Some(name) = field("Rig name", "")? else {
                    return Ok(());
                };
                let mut definition = luma_document::blank("Blank").rigs.remove(0);
                definition.name = name;
                s.apply(&[Command::AddRig { definition }])?;
                s.rig = s.doc.project().rigs.len() - 1;
                s.bone = 0;
                s.slot = 0;
                s.skin = None;
                s.clip = None;
                s.tick = 0;
                s.camera = None;
                self.goal = None;
                self.scroll = 0;
                self.constraint = 0;
                self.parameter = 0;
                return Ok(());
            }
            _ => return Ok(()),
        };
        s.apply(&[cmd])
    }
}
