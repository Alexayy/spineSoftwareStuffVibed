//! Prepare a complete batch before asking for confirmation. Imported layers,
//! including hidden ones, share one history entry and one validation pass.
use crate::model::Scene;
use luma_core::*;
use luma_document::{Command, mesh};
use std::path::PathBuf;

pub struct Batch {
    pub commands: Vec<Command>,
    pub notes: Vec<String>,
    pub layers: usize,
}
impl Scene {
    pub fn prepare_art(&self, paths: &[PathBuf]) -> Result<Batch> {
        if paths.is_empty() || paths.len() > 256 {
            return Err("Choose between one and 256 artwork files".into());
        }
        let (rig, bone) = (self.rig().id, self.bone().id);
        let mut batch = Batch {
            commands: vec![],
            notes: vec![],
            layers: 0,
        };

        let mut bytes = 0usize;
        for path in paths {
            let start = batch.commands.len();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("psd"))
            {
                let art = luma_io::import_psd(path)?;
                batch.layers += art.layers.len();
                let (commands, warnings) = luma_automation::import_layers(rig, bone, art)?;
                batch.commands.extend(commands);
                batch.notes.extend(
                    warnings
                        .into_iter()
                        .map(|w| format!("{}: {w}", path.display())),
                );
            } else {
                let asset = luma_io::import_image(path)?;
                batch.commands.push(Command::Import {
                    rig,
                    bone,
                    asset,
                    slot: SlotId::new(),
                    attachment: AttachmentId::new(),
                });
                batch.layers += 1;
            }
            bytes = batch.commands[start..]
                .iter()
                .fold(bytes, |size, cmd| match cmd {
                    Command::Import { asset, .. } => size.saturating_add(asset.pixels.len()),
                    _ => size,
                });
            if bytes > 256 << 20 || batch.commands.len() > 4096 {
                return Err(
                    "Import in smaller groups (256 MiB decoded and 4096 edit commands per batch)"
                        .into(),
                );
            }
        }
        Ok(batch)
    }

    pub fn slot(&self) -> Result<&Slot> {
        self.rig()
            .slots
            .get(self.slot)
            .ok_or_else(|| "Attach artwork or select a slot first".into())
    }
    pub fn alternate(&mut self, asset: Asset) -> Result<()> {
        let r = self.rig();
        let slot = self.slot()?.id;
        let name = crate::model::unique(&asset.name, |name| {
            r.attachments
                .iter()
                .any(|a| a.slot == slot && a.name == name)
        });
        let attachment = Attachment {
            id: AttachmentId::new(),
            slot,
            name,
            transform: Transform::default(),
            shape: Shape::Region {
                asset: asset.id,
                width: asset.width as f64,
                height: asset.height as f64,
            },
        };
        self.apply(&[
            Command::AddAsset { asset },
            Command::PutAttachment {
                rig: r.id,
                attachment,
            },
        ])
    }
    pub fn visible_surface(&self) -> Result<AttachmentId> {
        let slot = self.slot()?.id;
        self.pose()?
            .draws
            .iter()
            .find(|d| d.slot == slot)
            .map(|d| d.attachment)
            .ok_or_else(|| "Choose a visible layer first".into())
    }
    pub fn grid(&mut self, divisions: u32) -> Result<()> {
        let attachment = self.visible_surface()?;
        self.apply(&[Command::MeshGrid {
            rig: self.rig().id,
            attachment,
            columns: divisions,
            rows: divisions,
        }])
    }
    pub fn edit_slot(&mut self, operation: SlotEdit) -> Result<()> {
        let rig = self.rig().id;
        let mut slot = self.slot()?.clone();
        let cmd = match operation {
            SlotEdit::Order(delta) => {
                let mut order = match self.track(Target::Order).and_then(|t| t.sample(self.tick)) {
                    Some(Value::Order(ids)) => ids,
                    _ => self.rig().slots.iter().map(|s| s.id).collect(),
                };
                let from = order
                    .iter()
                    .position(|id| *id == slot.id)
                    .ok_or("Incomplete draw order")?;
                let index = from.saturating_add_signed(delta).min(order.len() - 1);
                if index == from {
                    return Ok(());
                }
                order.swap(from, index);
                if let Some(clip) = self.clip {
                    Command::Key {
                        rig,
                        clip,
                        target: Target::Order,
                        tick: self.tick,
                        value: Value::Order(order),
                        curve: Curve::Step,
                    }
                } else {
                    Command::DrawOrder { rig, order }
                }
            }
            SlotEdit::Opacity(delta) => {
                if let Some(clip) = self.clip {
                    let target = Target::Tint { slot: slot.id };
                    let mut color = match self.track(target).and_then(|t| t.sample(self.tick)) {
                        Some(Value::Color(c)) => c,
                        _ => slot.color,
                    };
                    color[3] = (color[3] + delta).clamp(0., 1.);
                    Command::Key {
                        rig,
                        clip,
                        target: Target::Tint { slot: slot.id },
                        tick: self.tick,
                        value: Value::Color(color),
                        curve: self.key_curve(target),
                    }
                } else {
                    slot.color[3] = (slot.color[3] + delta).clamp(0., 1.);
                    Command::PutSlot {
                        rig,
                        slot: slot.clone(),
                    }
                }
            }
            SlotEdit::Blend => {
                slot.blend = match slot.blend {
                    Blend::Normal => Blend::Add,
                    Blend::Add => Blend::Multiply,
                    Blend::Multiply => Blend::Screen,
                    Blend::Screen => Blend::Normal,
                };
                Command::PutSlot {
                    rig,
                    slot: slot.clone(),
                }
            }
            SlotEdit::Attachment => {
                let mut options: Vec<_> = self
                    .rig()
                    .attachments
                    .iter()
                    .filter(|a| a.slot == slot.id)
                    .map(|a| Some(a.id))
                    .collect();
                options.push(None);
                let current = match self
                    .track(Target::Attachment { slot: slot.id })
                    .and_then(|t| t.sample(self.tick))
                {
                    Some(Value::Attachment(id)) => id,
                    _ => slot.attachment,
                };
                let next = options
                    [(options.iter().position(|v| *v == current).unwrap_or(0) + 1) % options.len()];
                if let Some(clip) = self.clip {
                    Command::Key {
                        rig,
                        clip,
                        target: Target::Attachment { slot: slot.id },
                        tick: self.tick,
                        value: Value::Attachment(next),
                        curve: Curve::Step,
                    }
                } else {
                    slot.attachment = next;
                    Command::PutSlot {
                        rig,
                        slot: slot.clone(),
                    }
                }
            }
        };
        self.apply(&[cmd])?;
        self.slot = self
            .rig()
            .slots
            .iter()
            .position(|s| s.id == slot.id)
            .unwrap_or_default();
        Ok(())
    }
}
pub enum SlotEdit {
    Order(isize),
    Opacity(f64),
    Blend,
    Attachment,
}

pub struct Stroke {
    pub attachment: Attachment,
    pub points: Vec<Point>,
    pub previous: Point,
    coverage: Vec<f64>,
    owner: BoneId,
    bone: BoneId,
    radius: f64,
    strength: f64,
    brush: mesh::Brush,
}
impl Stroke {
    pub fn begin(
        scene: &Scene,
        start: Point,
        radius: f64,
        strength: f64,
        brush: mesh::Brush,
    ) -> Result<Self> {
        let slot = scene.slot()?;
        let camera = scene.camera.ok_or("Fit the viewport first")?;
        let pose = scene.pose()?;
        let draw = pose
            .draws
            .iter()
            .find(|d| d.slot == slot.id)
            .ok_or("Choose a visible slot")?;
        let attachment = scene
            .rig()
            .attachments
            .iter()
            .find(|a| a.id == draw.attachment)
            .ok_or("Missing attachment")?;
        if !matches!(attachment.shape, Shape::Mesh { .. }) {
            return Err("Convert the active region to a grid or select the source mesh".into());
        }
        let points = draw
            .vertices
            .iter()
            .map(|p| camera.screen(*p))
            .collect::<Vec<_>>();
        let coverage = vec![0.; points.len()];
        Ok(Self {
            attachment: attachment.clone(),
            points,
            previous: start,
            coverage,
            owner: slot.bone,
            bone: scene.bone().id,
            radius,
            strength,
            brush,
        })
    }
    pub fn extend(&mut self, p: Point) {
        let [x, y] = self.previous;
        let (dx, dy) = (p[0] - x, p[1] - y);
        for (&[u, v], c) in self.points.iter().zip(&mut self.coverage) {
            let t = (((u - x) * dx + (v - y) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0., 1.);
            *c = c.max(1. - (u - x - t * dx).hypot(v - y - t * dy) / self.radius);
        }
        self.previous = p;
    }
    pub fn preview(&self) -> Result<Attachment> {
        let mut a = self.attachment.clone();
        let Shape::Mesh {
            vertices, indices, ..
        } = &mut a.shape
        else {
            return Err("Missing mesh".into());
        };
        mesh::paint(
            vertices,
            indices,
            mesh::Stroke {
                owner: self.owner,
                bone: self.bone,
                mode: self.brush,
                locks: &Default::default(),
                strength: if self.brush == mesh::Brush::Replace {
                    1.
                } else {
                    self.strength
                },
                value: self.strength,
                coverage: &self.coverage,
            },
        )?;
        Ok(a)
    }
    pub fn commit(self, scene: &mut Scene) -> Result<()> {
        let attachment = self.preview()?;
        if self.attachment != attachment {
            scene.apply(&[Command::PutAttachment {
                rig: scene.rig().id,
                attachment,
            }])?;
        }
        Ok(())
    }
}
#[test]
fn layered_reimport_paint_and_edit_slot() {
    let mut s = Scene::new(None, false).unwrap();
    let dir = std::env::temp_dir().join(ProjectId::new().to_string());
    s.frames = 3;
    s.size = 128;
    crate::publish::Publish::start(
        &s,
        dir.clone(),
        s.profile(Some(luma_io::Media::Psd)).unwrap(),
    )
    .unwrap()
    .finish()
    .unwrap();
    let original = s.doc.project().clone();
    let psd = dir.join("frames.psd");
    assert!(
        s.prepare_art(&[psd.clone(), dir.join("missing.png")])
            .is_err()
    );
    assert_eq!(&original, s.doc.project());
    let alt = luma_io::import_psd(&psd).unwrap().layers.remove(0).asset;
    s.alternate(alt).unwrap();
    assert_eq!(s.rig().slots.len(), original.rigs[0].slots.len());
    assert_eq!(
        s.rig().attachments.len(),
        original.rigs[0].attachments.len() + 1
    );
    s.history(false).unwrap();
    assert_eq!(s.doc.project(), &original);
    let batch = s.prepare_art(&[psd]).unwrap();
    assert_eq!(batch.layers, 3);
    assert!(batch.notes.len() < 100);
    s.apply(&batch.commands).unwrap();
    assert_eq!(s.rig().slots.len(), original.rigs[0].slots.len() + 3);
    s.history(false).unwrap();
    assert_eq!(&original, s.doc.project());
    s.history(true).unwrap();
    s.clip = None;
    s.slot = (original.rigs[0].slots.len()..s.rig().slots.len())
        .find(|&i| s.rig().slots[i].attachment.is_some())
        .unwrap();
    s.grid(4).unwrap();
    s.add_bone().unwrap();
    s.fit(600, 500).unwrap();
    let mut stroke = Stroke::begin(&s, [0., 0.], 55., 0.5, mesh::Brush::Add).unwrap();
    let pt = stroke.points[0];
    stroke.previous = pt;
    stroke.extend(pt);
    let preview = stroke.preview().unwrap();
    stroke.extend(pt);
    assert_ne!(preview, stroke.attachment);
    assert_eq!(preview, stroke.preview().unwrap());
    let before = s.doc.project().clone();
    stroke.commit(&mut s).unwrap();
    assert!(s.rig().attachments.contains(&preview));
    let mut replace = Stroke::begin(&s, pt, 55., 0.25, mesh::Brush::Replace).unwrap();
    replace.extend(pt);
    let Shape::Mesh { vertices, .. } = replace.preview().unwrap().shape else {
        unreachable!()
    };
    assert!((vertices[0].weights[&s.bone().id] - 0.25).abs() < 1e-7);
    s.history(false).unwrap();
    assert_eq!(s.doc.project(), &before);
    s.edit_slot(SlotEdit::Blend).unwrap();
    s.edit_slot(SlotEdit::Opacity(-0.1)).unwrap();
    s.edit_slot(SlotEdit::Order(-1)).unwrap();
    s.edit_slot(SlotEdit::Attachment).unwrap();
    s.new_clip(None).unwrap();
    s.edit_slot(SlotEdit::Attachment).unwrap();
    s.edit_slot(SlotEdit::Opacity(0.1)).unwrap();
    s.edit_slot(SlotEdit::Order(1)).unwrap();
    assert_eq!(s.clip().unwrap().tracks.len(), 3);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hidden_tint_and_draw_order_build_on_existing_animation() {
    let mut s = Scene::new(None, false).unwrap();
    s.new_clip(None).unwrap();
    let id = s.slot().unwrap().id;
    s.edit_slot(SlotEdit::Order(1)).unwrap();
    s.edit_slot(SlotEdit::Order(1)).unwrap();
    let Some(Value::Order(v)) = s.track(Target::Order).unwrap().sample(0) else {
        panic!("missing order")
    };
    assert_eq!(v[2], id);
    s.curve = Curve::Step;
    s.edit_slot(SlotEdit::Opacity(-0.25)).unwrap();
    s.edit_slot(SlotEdit::Attachment).unwrap();
    s.curve = Curve::Linear;
    s.edit_slot(SlotEdit::Opacity(-0.25)).unwrap();
    let k = &s.track(Target::Tint { slot: id }).unwrap().keys[0];
    assert_eq!(k.curve, Curve::Step);
    assert_eq!(k.value, Value::Color([1., 1., 1., 0.5]));
}
