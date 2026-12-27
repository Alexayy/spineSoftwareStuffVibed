//! Track-local sparse mixing, masks and crossfade policies.
use super::*;
pub(super) type Sample = BTreeMap<Target, (Value, f64)>;

impl State {
    fn clip_sample(rig: &Rig, c: Cursor, out: &mut Sample) -> Result<()> {
        for t in &rig.clip(c.id)?.tracks {
            if let Some(v) = rig.sample_track(t, c.at)? {
                out.insert(t.target, (v, 1.));
            }
        }
        Ok(())
    }
    pub(super) fn source(&self, rig: &Rig, c: Cursor) -> Result<Sample> {
        let mut out = (*self.held).clone();
        Self::clip_sample(rig, c, &mut out)?;
        Ok(out)
    }
    pub(super) fn sample(&self, rig: &Rig) -> Result<Sample> {
        let Some(f) = &self.fade else {
            return self.source(rig, self.current);
        };
        let mut old = match &f.frozen {
            Some(frozen) => (**frozen).clone(),
            None => self.source(rig, f.from)?,
        };
        let mut out = Sample::new();
        let weight = f
            .rule
            .curve
            .factor(f.elapsed as f64 / f.rule.duration as f64);
        let switches = |target| match target {
            Target::Order => Some(f.rule.order_threshold),
            Target::Attachment { .. } | Target::Sequence { .. } => {
                Some(f.rule.attachment_threshold)
            }
            _ => None,
        };
        for track in &rig.clip(self.current.id)?.tracks {
            let key = track.target;
            let Some(value) = rig.sample_track(track, self.current.at)? else {
                continue;
            };
            if let Some(threshold) = switches(key) {
                if weight >= threshold {
                    old.remove(&key);
                    out.insert(key, (value, 1.));
                }
                continue;
            }
            if let Some((from, alpha)) = old.remove(&key) {
                let coverage = (1. - weight) * alpha + weight;
                if coverage > 0. {
                    let mixed = crate::eval::mix_value(&from, &value, weight / coverage)
                        .ok_or("Incompatible continuous transition channels")?;
                    out.insert(key, (mixed, coverage));
                }
            } else if weight > 0. {
                out.insert(key, (value, weight));
            }
        }
        for (target, (value, alpha)) in old {
            let alpha = if f.rule.hold_previous {
                alpha
            } else if let Some(threshold) = switches(target) {
                if weight >= threshold {
                    continue;
                }
                alpha
            } else {
                alpha * (1. - weight)
            };
            if alpha > 0. {
                out.insert(target, (value, alpha));
            }
        }
        Ok(out)
    }
}

impl Player {
    /// Limit this track's authored output to selected bone IDs, and optionally
    /// descendants. Includes the attached slots and meshes. Masks exclude global
    /// draw order and solver channels. Constraints still solve after all tracks.
    pub fn set_mask(
        &mut self,
        track: u32,
        bones: Option<&[BoneId]>,
        descendants: bool,
    ) -> Result<()> {
        let mask = if let Some(bones) = bones {
            let rig = &self.rig;
            let mut ids: BTreeSet<_> = bones.iter().copied().collect();
            for &bone in &ids {
                rig.bone(bone)?;
            }
            if descendants {
                for bone in rig.ordered()? {
                    if bone.parent.is_some_and(|p| ids.contains(&p)) {
                        ids.insert(bone.id);
                    }
                }
            }
            let slots: BTreeSet<_> = rig
                .slots
                .iter()
                .filter(|s| ids.contains(&s.bone))
                .map(|s| s.id)
                .collect();
            let attachments: BTreeSet<_> = rig
                .attachments
                .iter()
                .filter(|a| slots.contains(&a.slot))
                .map(|a| a.id)
                .collect();
            let targets = rig
                .clips
                .iter()
                .flat_map(|c| c.tracks.iter().map(|t| t.target))
                .filter(|target| match target {
                    Target::Bone { bone, .. } => ids.contains(bone),
                    Target::Dark { slot } | Target::Tint { slot } | Target::Attachment { slot } => {
                        slots.contains(slot)
                    }
                    Target::Deform { attachment } | Target::Sequence { attachment } => {
                        attachments.contains(attachment)
                    }
                    Target::Order | Target::Mix { .. } | Target::Parameter { .. } => false,
                })
                .collect();
            Some(Arc::new(targets))
        } else {
            None
        };
        self.track_mut(track)?.mask = mask;
        Ok(())
    }
    /// Report omitted targets that would otherwise keep a lower layer hidden.
    pub fn held_targets(&self, track: u32) -> Result<Vec<Target>> {
        let s = self.tracks.get(&track).ok_or("Missing track")?;
        let incoming = self.rig.clip(s.current.id)?;
        let owned = if s.fade.as_ref().is_some_and(|f| f.rule.hold_previous) {
            s.sample(&self.rig)?
        } else {
            (*s.held).clone()
        };
        let active: BTreeSet<_> = incoming
            .tracks
            .iter()
            .filter(|t| t.keys.first().is_some_and(|k| k.tick <= s.current.at))
            .map(|t| t.target)
            .collect();
        Ok(owned
            .into_keys()
            .filter(|t| !active.contains(t) && s.mask.as_ref().is_none_or(|m| m.contains(t)))
            .collect())
    }
    pub fn release_held(&mut self, track: u32) -> Result<()> {
        let s = self.track_mut(track)?;
        s.held = Default::default();
        if let Some(f) = &mut s.fade {
            f.rule.hold_previous = false;
        }
        Ok(())
    }
    pub fn pose(&self) -> Result<Pose> {
        let mut channels = BTreeMap::new();
        for s in self.tracks.values() {
            let alpha = s.alpha
                * s.release
                    .map_or(1., |(at, end)| 1. - at as f64 / end as f64);
            if alpha == 0. {
                continue;
            }
            // Unmixed clips can be streamed straight into the layer accumulator.
            if s.fade.is_none() && s.held.is_empty() {
                for track in &self.rig.clip(s.current.id)?.tracks {
                    if s.mask.as_ref().is_none_or(|m| m.contains(&track.target))
                        && let Some(value) = self.rig.sample_track(track, s.current.at)?
                    {
                        self.rig.apply_channel(
                            &mut channels,
                            track.target,
                            value,
                            alpha,
                            s.additive,
                        )?;
                    }
                }
                continue;
            }
            for (target, (value, coverage)) in s.sample(&self.rig)? {
                if s.mask.as_ref().is_none_or(|m| m.contains(&target)) {
                    self.rig.apply_channel(
                        &mut channels,
                        target,
                        value,
                        alpha * coverage,
                        s.additive,
                    )?;
                }
            }
        }
        let tick = self.tracks.values().next().map_or(0, |s| s.current.at);
        self.rig.evaluate_channels(
            channels,
            &self.skins,
            tick,
            &self.controls,
            physics::Motion::Player(self),
        )
    }
}
