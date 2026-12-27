use super::*;
#[derive(Default)]
pub(super) struct Scene {
    enabled: bool,
    sync: bool,
    offsets: BTreeMap<RigId, Point>,
}

impl State {
    // Keep the active rig in its own coordinates. Only the frozen background
    // draws move when the user changes the preview arrangement.
    pub fn surrounding_rigs(&self) -> Result<Pose> {
        let mut result = Pose::default();
        if !self.view.scene.enabled || self.view.no_art {
            return Ok(result);
        }
        let offset = |id| {
            self.view
                .scene
                .offsets
                .get(&id)
                .copied()
                .unwrap_or_default()
        };
        let origin = offset(self.rig);
        for rig in self.source().rigs.iter().filter(|r| r.id != self.rig) {
            let saved = self.view.memory.get(&rig.id);
            let mut skins = vec![];
            if let Some(v) = saved {
                for &id in v.stack.iter().chain(v.skin.iter()) {
                    if rig.skins.iter().any(|s| s.id == id) && !skins.contains(&id) {
                        skins.push(id)
                    }
                }
            }
            let layer = saved.and_then(|v| {
                let c = rig.clip(v.clip?).ok()?;
                let tick = if self.view.scene.sync && c.duration > 0 {
                    self.tick.rem_euclid(c.duration)
                } else {
                    v.tick.clamp(0, c.duration)
                };
                Some(Layer {
                    clip: c.id,
                    tick,
                    alpha: 1.,
                    additive: false,
                })
            });
            let pose = rig.sample_skins(layer.as_slice(), &skins)?;
            let pos = offset(rig.id);
            let visible = rig
                .slots
                .iter()
                .filter(|s| !self.view.hidden.contains(&s.bone))
                .map(|s| s.id)
                .collect::<BTreeSet<_>>();
            for mut draw in pose.draws {
                if !visible.contains(&draw.slot) {
                    continue;
                }
                for p in draw
                    .vertices
                    .iter_mut()
                    .chain(draw.clips.iter_mut().flatten())
                {
                    p[0] += pos[0] - origin[0];
                    p[1] += pos[1] - origin[1];
                }
                result.draws.push(draw);
            }
        }
        Ok(result)
    }
}

pub(super) fn controls(panel: &Panel, st: &Shared, s: &State) {
    if s.doc.project().rigs.len() < 2 {
        return;
    }
    title(panel, "SCENE PREVIEW");
    let line = row();
    toggle(&line, st, "Other rigs", s.view.scene.enabled, |s| {
        s.view.scene.enabled ^= true;
        s.fit = true
    });
    toggle(&line, st, "Sync time", s.view.scene.sync, |s| {
        s.view.scene.sync ^= true
    });
    panel.append(&line);
    if s.view.scene.enabled {
        for rig in &s.doc.project().rigs {
            let id = rig.id;
            let pos = s.view.scene.offsets.get(&id).copied().unwrap_or_default();
            let line = row();
            let b = button(&line, st, "", move |s| s.switch_rig(id));
            b.set_hexpand(true);
            b.set_child(Some(&text(&rig.name)));
            b.set_sensitive(id != s.rig);
            let entry = gtk::Entry::builder()
                .width_chars(10)
                .max_width_chars(16)
                .text(format!("{}, {}", pos[0], pos[1]))
                .build();
            entry.set_tooltip_text(Some(
                "Preview offset X, Y in world pixels. Press Enter to apply.",
            ));
            let st = st.clone();
            entry.connect_activate(move |i| {
                st.borrow_mut().action(|s| {
                    let pair = i.text();
                    let (x, y) = pair.split_once(',').ok_or("Expected X, Y")?;
                    let parse = |v: &str| {
                        v.trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|n| n.abs() <= 1e6)
                            .ok_or("Expected a finite offset up to one million pixels")
                    };
                    let p = [parse(x)?, parse(y)?];
                    s.view.scene.offsets.insert(id, p);
                    s.fit = true;
                    s.refresh();
                    Ok(())
                })
            });
            line.append(&entry);
            panel.append(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_document::demo;
    #[test]
    fn scene_preserves_rig_skin_time_and_document_space() -> Result<()> {
        let mut project = demo();
        let mut other = demo();
        let mut secondary = other.rigs.remove(0);
        secondary.name = "Another actor".into();
        let id = secondary.id;
        let first = project.rigs[0].id;
        project.assets.append(&mut other.assets);
        project.rigs.push(secondary);
        let mut s = State::new(project, 0, None)?;
        let pin = s.rig().skins[0].id;
        s.skin_stack.push(pin);
        s.channel = Channel::ScaleX;
        s.seek(FRAME * 30);
        let frozen = s.pose(s.tick)?;
        let zero = s.pose(0)?;
        s.switch_rig(id)?;
        assert!(s.skin_stack.is_empty());
        assert!(s.surrounding_rigs()?.draws.is_empty());
        s.view.scene.enabled = true;
        s.view.scene.offsets.insert(first, [200., 50.]);
        s.view.scene.offsets.insert(id, [25., 20.]);
        let check = |p: &Pose, ref_pose: &Pose| {
            for (draw, expected) in p.draws.iter().zip(&ref_pose.draws) {
                assert_eq!(draw.asset, expected.asset);
                for (a, b) in draw.vertices.iter().zip(&expected.vertices) {
                    assert!((a[0] - b[0] - 175.).abs() < 1e-8 && (a[1] - b[1] - 30.).abs() < 1e-8)
                }
            }
            assert_eq!(p.draws.len(), ref_pose.draws.len());
        };
        check(&s.surrounding_rigs()?, &frozen);
        s.view.scene.sync = true;
        check(&s.surrounding_rigs()?, &zero);
        s.switch_rig(first)?;
        assert_eq!(s.pose(s.tick)?, frozen);
        assert_eq!(s.channel, Channel::ScaleX);
        assert_eq!(s.skin_stack, [pin]);
        assert!(!s.doc.dirty());
        Ok(())
    }
}
