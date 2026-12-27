//! Viewport selections, authoring-only visibility and per-rig navigation.
use crate::{Shared, panels::*, session::State, timing::toggle};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use std::collections::{BTreeMap, BTreeSet};

type Ids = BTreeSet<BoneId>;
pub(crate) mod direct;
pub(crate) mod gizmo;
pub(crate) mod picker;
pub(crate) mod pivot;
mod scene;
struct RigSelection {
    pivot: Option<Point>,
    bone: BoneId,
    clip: Option<ClipId>,
    skin: Option<SkinId>,
    stack: Vec<SkinId>,
    tick: i64,
    extra: Ids,
    channel: Channel,
}
#[derive(Default)]
pub struct View {
    pub(crate) direct: direct::Options,
    pub pivot: Option<Point>,
    pub(crate) pivot_start: Option<pivot::Start>,
    pub trails: crate::canvas::trails::Settings,
    pub recovery_interval: u64,
    pub extra: Ids,
    pub hidden: Ids,
    pub locked: Ids,
    pub folded: Ids,
    pub favorites: Ids,
    pub stars: bool,
    pub checker: bool,
    pub rulers: bool,
    pub no_art: bool,
    pub snap: f64,
    pub angle_snap: f64,
    pub fine: bool,
    pub modify: bool,
    pub subtract: bool,
    pub marquee: Option<(Point, Point)>,

    pub reference: Option<AssetId>,
    pub reference_alpha: f64,
    pub reference_origin: Point,
    pub group: Vec<(BoneId, Transform, Affine)>,
    memory: BTreeMap<RigId, RigSelection>,
    scene: scene::Scene,
}
impl State {
    pub fn is_selected(&self, id: BoneId) -> bool {
        id == self.bone || self.view.extra.contains(&id)
    }
    pub fn normalize_selection(&mut self) {
        let r = self.doc.project().rig(self.rig).unwrap();
        let bones: Ids = r.bones.iter().map(|b| b.id).collect();
        self.view
            .extra
            .retain(|b| bones.contains(b) && *b != self.bone);
        if let Some(c) = self.clip.and_then(|id| r.clip(id).ok()) {
            if !self.timing.selection.is_empty() {
                let keys = luma_document::timeline::all(c)
                    .map(|(id, _)| id)
                    .collect::<BTreeSet<_>>();
                self.timing.selection.retain(|id| keys.contains(id));
            }
        } else {
            self.timing.reset_clip()
        }
    }
    pub fn switch_rig(&mut self, id: RigId) -> Result<()> {
        if !self.staged.is_empty() {
            return Err("Key or discard the pending pose before switching".into());
        }
        let root = self.doc.project().rig(id)?.bones[0].id;
        self.view.memory.insert(
            self.rig,
            RigSelection {
                pivot: self.view.pivot,
                bone: self.bone,
                clip: self.clip,
                skin: self.skin,
                stack: std::mem::take(&mut self.skin_stack),
                tick: self.tick,
                extra: std::mem::take(&mut self.view.extra),
                channel: self.channel,
            },
        );
        self.rig = id;
        let saved = self.view.memory.remove(&id).unwrap_or(RigSelection {
            pivot: None,
            bone: root,
            clip: None,
            skin: None,
            stack: vec![],
            tick: 0,
            extra: Ids::new(),
            channel: Channel::Rotation,
        });
        self.view.pivot = saved.pivot;
        self.bone = saved.bone;
        self.view.extra = saved.extra;
        self.skin = saved.skin;
        self.skin_stack = saved.stack;
        self.clip = saved.clip;
        self.channel = saved.channel;
        self.tick = saved.tick;
        self.layer = None;
        self.timing.reset_clip();
        self.offset = 0;
        self.fit = true;
        self.tool = crate::Tool::Move;
        self.normalize();
        Ok(())
    }
    pub fn toggle_bone(&mut self, id: BoneId, subtract: bool) {
        if id == self.bone {
            if let Some(other) = self.view.extra.pop_first() {
                self.bone = other
            }
        } else if !self.view.extra.remove(&id) && !subtract {
            self.view.extra.insert(self.bone);
            self.bone = id
        }
        self.selected_key = None;
        self.timing.selection.clear();
        self.refresh()
    }
    pub fn marquee_to(&mut self, x: f64, y: f64, done: bool) -> Result<()> {
        let Some((a, _)) = self.view.marquee else {
            return Ok(());
        };
        let b = [a[0] + x, a[1] + y];
        self.view.marquee = Some((a, b));
        self.redraw = true;
        if !done {
            return Ok(());
        }
        self.view.marquee = None;
        let pose = self.pose(self.tick)?;
        let mut hits: Ids = pose
            .world
            .iter()
            .filter_map(|(&id, m)| {
                let p = self.camera.screen([m.x, m.y]);
                (!pose.inactive_bones.contains(&id)
                    && !self.view.hidden.contains(&id)
                    && !self.view.locked.contains(&id)
                    && (0..2).all(|i| p[i] >= a[i].min(b[i]) && p[i] <= a[i].max(b[i])))
                .then_some(id)
            })
            .collect();
        if self.view.subtract {
            let old = self.bone;
            self.view.extra.retain(|id| !hits.contains(id));
            if hits.contains(&old)
                && let Some(id) = self.view.extra.pop_first()
            {
                self.bone = id
            }
        } else if self.view.modify {
            hits.remove(&self.bone);
            self.view.extra.extend(hits)
        } else if let Some(id) = hits.pop_first() {
            self.select(id);
            self.view.extra = hits
        } else {
            self.view.extra.clear()
        }
        self.timing.selection.clear();
        self.selected_key = None;
        self.refresh();
        Ok(())
    }
    pub fn frame_bones(&mut self) -> Result<()> {
        let pose = self.pose(self.tick)?;
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut include = |p: Point| {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i])
            }
        };
        for b in self.rig().bones.iter().filter(|b| self.is_selected(b.id)) {
            let m = pose.world[&b.id];
            include([m.x, m.y]);
            include(m.point([b.length, 0.]));
        }
        for d in &pose.draws {
            if self
                .rig()
                .slots
                .iter()
                .any(|slot| slot.id == d.slot && self.is_selected(slot.bone))
            {
                for &p in &d.vertices {
                    include(p)
                }
            }
        }
        self.camera.center = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
        self.camera.zoom = (0.74
            * (self.camera.width as f64 / (hi[0] - lo[0]).max(1.))
                .min(self.camera.height as f64 / (hi[1] - lo[1]).max(1.)))
        .clamp(0.02, 20.);
        self.fit = false;
        self.redraw = true;
        Ok(())
    }
}
pub fn inspector(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "VIEWPORT");
    let line = row();
    button(&line, st, "Fit selection", State::frame_bones).set_hexpand(true);
    button(&line, st, "100%", |s| {
        s.camera.zoom = 1.;
        s.fit = false;
        s.redraw = true;
        Ok(())
    })
    .set_hexpand(true);
    panel.append(&line);
    let line = row();
    toggle(&line, st, "Checks", s.view.checker, |s| {
        s.view.checker ^= true
    });
    toggle(&line, st, "Rulers", s.view.rulers, |s| {
        s.view.rulers ^= true
    });
    toggle(&line, st, "Artwork", !s.view.no_art, |s| {
        s.view.no_art ^= true
    });
    panel.append(&line);
    direct::controls(panel, st, s);
    scene::controls(panel, st, s);
    crate::canvas::trails::controls(panel, st, s);
    pivot::controls(panel, st, s);
    title(panel, "WORLD POSITION");
    if let Ok(pose) = s.pose(s.tick) {
        let world = pose.world[&s.bone];
        for (i, (name, value)) in [("World X", world.x), ("World Y", world.y)]
            .into_iter()
            .enumerate()
        {
            field(panel, st, name, &value.to_string(), move |s, v| {
                s.world_position(i, v)
            });
        }
    }
    title(panel, "TRANSFORM SNAP   /   0 DISABLES");
    for (label, v) in [
        ("Pixels", s.view.snap),
        ("Degrees", s.view.angle_snap),
        ("Length", s.view.direct.length_step),
        ("Scale ratio", s.view.direct.scale_step),
    ] {
        field(panel, st, label, &v.to_string(), move |s, v| {
            let n = v.parse::<f64>().map_err(|_| "Enter a number")?;
            if !(0. ..=10_000.).contains(&n) {
                return Err("Use a snap step from 0 to 10000".into());
            }
            match label {
                "Pixels" => s.view.snap = n,
                "Degrees" => s.view.angle_snap = n,
                "Length" => s.view.direct.length_step = n,
                _ => s.view.direct.scale_step = n,
            }
            Ok(())
        });
    }
    title(panel, "REFERENCE   /   VIEW ONLY");
    let assets = &s.doc.project().assets;
    let mut names = vec!["None".to_owned()];
    names.extend(assets.iter().map(|a| a.name.clone()));
    let n = assets
        .iter()
        .position(|a| Some(a.id) == s.view.reference)
        .map_or(0, |i| i + 1);
    choice(panel, st, "Reference image", &names, n, |s, i| {
        s.view.reference = s.doc.project().assets.get(i.wrapping_sub(1)).map(|a| a.id);
        if s.view.reference_alpha == 0. {
            s.view.reference_alpha = 0.4
        }
        s.refresh();
        Ok(())
    });
    if s.view.reference.is_some() {
        for (i, (name, v)) in [
            ("Opacity", s.view.reference_alpha),
            ("Center X", s.view.reference_origin[0]),
            ("Center Y", s.view.reference_origin[1]),
        ]
        .into_iter()
        .enumerate()
        {
            field(panel, st, name, &v.to_string(), move |s, v| {
                let n = v.parse::<f64>().map_err(|_| "Enter a number")?;
                if !n.is_finite() || n.abs() > 1e7 || i == 0 && !(0. ..=1.).contains(&n) {
                    return Err("Invalid reference value".into());
                }
                if i == 0 {
                    s.view.reference_alpha = n
                } else {
                    s.view.reference_origin[i - 1] = n
                }
                s.redraw = true;
                Ok(())
            });
        }
    }
}
impl State {
    pub fn limit_draws(&self, p: &mut Pose, ghost: bool) {
        if self.view.no_art {
            p.draws.clear();
            return;
        }
        if self.view.hidden.is_empty()
            && self.view.locked.is_empty()
            && !(ghost && self.timing.ghost_selected)
        {
            return;
        }
        let slots = self
            .rig()
            .slots
            .iter()
            .map(|s| (s.id, s.bone))
            .collect::<BTreeMap<_, _>>();
        p.draws.retain(|d| {
            slots.get(&d.slot).is_some_and(|id| {
                !self.view.hidden.contains(id)
                    && (!ghost || !self.timing.ghost_selected || self.is_selected(*id))
            })
        });
    }
}
fn op_set(set: &mut Ids, ids: &Ids, remove: bool) {
    for &id in ids {
        if remove {
            set.remove(&id);
        } else {
            set.insert(id);
        }
    }
}
pub fn hierarchy_options(panel: &Panel, st: &Shared, s: &State) {
    let line = row();
    button(&line, st, "Parent", |s| {
        s.select(s.bone().parent.ok_or("No parent")?);
        Ok(())
    })
    .set_hexpand(true);
    button(&line, st, "Children", |s| {
        let ids = s
            .rig()
            .bones
            .iter()
            .filter(|b| b.parent == Some(s.bone))
            .map(|b| b.id)
            .collect::<Vec<_>>();
        s.select(*ids.first().ok_or("No child bones")?);
        s.view.extra.extend(&ids[1..]);
        Ok(())
    })
    .set_hexpand(true);
    toggle(&line, st, "★", s.view.stars, |s| s.view.stars ^= true);
    panel.append(&line);
    let line = row();
    for (label, set) in [
        ("Lock", &s.view.locked),
        ("Hide", &s.view.hidden),
        ("★", &s.view.favorites),
    ] {
        let on = set.contains(&s.bone);
        let b = button(&line, st, label, move |s| {
            let mut ids = s.view.extra.clone();
            ids.insert(s.bone);
            let set = match label {
                "Lock" => &mut s.view.locked,
                "Hide" => &mut s.view.hidden,
                _ => &mut s.view.favorites,
            };
            let remove = set.contains(&s.bone);
            op_set(set, &ids, remove);
            s.refresh();
            Ok(())
        });
        b.set_hexpand(true);
        b.set_tooltip_text(Some(match label {
            "Lock" => "Lock local joint transforms and viewport picking",
            "Hide" => "Toggle selected joints and attached artwork in this window",
            _ => "Toggle favorites",
        }));
        if on {
            b.add_css_class("chosen")
        }
    }
    button(&line, st, "1", |s| {
        s.select(s.bone);
        Ok(())
    })
    .set_tooltip_text(Some("Keep only the primary selection"));
    panel.append(&line);
}
