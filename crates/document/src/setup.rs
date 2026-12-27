//! Plan rest-pose edits against the original bind skeleton, never a solved
//! pose. The resulting commands use the normal preview, history and save path.
use super::*;

#[derive(Default, Clone, Copy)]
pub struct Compensation {
    pub children: bool,
    pub artwork: bool,
}

impl Compensation {
    /// Explicitly edited joints win. Unedited children keep their world
    /// matrices if requested. This also works for disjoint selected chains.
    pub fn plan(self, rig: &Rig, mut updates: BTreeMap<BoneId, Bone>) -> Result<Vec<Command>> {
        let id = rig.id;
        let mut edits = vec![];
        if !self.children && !self.artwork {
            return Ok(updates
                .into_values()
                .map(|bone| Command::UpdateBone { rig: id, bone })
                .collect());
        }
        let original = rig.setup_world()?;
        let mut next = BTreeMap::<BoneId, Affine>::new();
        for bone in rig.ordered()? {
            let parent = bone.parent.map(|p| next[&p]).unwrap_or_default();
            let mut edited = updates.remove(&bone.id);
            if let Some(b) = &edited {
                if b.id != bone.id || b.parent != bone.parent {
                    return Err("Compensation requires the same bone and parent".into());
                }
            } else if self.children && bone.parent.is_some_and(|p| parent != original[&p]) {
                let mut b = bone.clone();
                b.rest = local_preserving_turns(parent, original[&bone.id], bone.inherit, b.rest)?;
                edited = Some(b);
                // The next generation can keep its original locals. Do not
                // propagate decomposition roundoff down an unchanged subtree.
                next.insert(bone.id, original[&bone.id]);
            }
            let b = edited.as_ref().unwrap_or(bone);
            next.entry(b.id)
                .or_insert_with(|| parent.compose(b.rest, b.inherit));
            if let Some(bone) = edited {
                edits.push(Command::UpdateBone { rig: id, bone });
            }
        }
        if !updates.is_empty() {
            return Err("Missing joint in setup edit".into());
        }
        if self.artwork {
            let owners = rig
                .slots
                .iter()
                .map(|s| (s.id, s.bone))
                .collect::<BTreeMap<_, _>>();
            for a in &rig.attachments {
                let owner = *owners.get(&a.slot).ok_or("Missing slot")?;
                if next[&owner] == original[&owner] {
                    continue;
                }
                let mut attachment = a.clone();
                attachment.transform = local_preserving_turns(
                    next[&owner],
                    original[&owner] * a.transform.matrix(),
                    Inherit::Full,
                    a.transform,
                )?;
                edits.push(Command::PutAttachment {
                    rig: id,
                    attachment,
                });
            }
        }
        Ok(edits)
    }
}

/// Preserve the X reflection and keep rotation and shear close to the original
/// authored turns when changing basis. A change of handedness belongs on Y.
pub fn local_preserving_turns(
    parent: Affine,
    world: Affine,
    mode: Inherit,
    old: Transform,
) -> Result<Transform> {
    let mut t = parent.to_local(world, mode)?;
    if old.scale_x.is_sign_negative() {
        t.scale_x = -t.scale_x;
        t.scale_y = -t.scale_y;
        t.rotation += 180.;
    }
    t.shear_x = old.shear_x;
    t.rotation -= t.shear_x;
    t.shear_y += t.shear_x;
    let nearest = |v: f64, start: f64| v + 360. * ((start - v) / 360.).round();
    t.rotation = nearest(t.rotation, old.rotation);
    t.shear_y = nearest(t.shear_y, old.shear_y);
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reflected_controls_preserve_authored_turns_under_each_inheritance_mode() -> Result<()> {
        let old = Transform {
            x: 13.,
            y: 10.,
            rotation: 807.,
            shear_x: 18.,
            shear_y: -1.,
            scale_x: -2.,
            scale_y: 1.25,
        };
        let a = Transform {
            rotation: 100.,
            scale_y: -0.8,
            shear_y: 10.,
            ..Default::default()
        }
        .matrix();
        let b = Affine {
            x: 95.,
            y: -12.,
            ..a
        };
        for mode in [
            Inherit::Full,
            Inherit::Translation,
            Inherit::NoScale,
            Inherit::NoRotation,
            Inherit::NoReflection,
        ] {
            let t = local_preserving_turns(b, a.compose(old, mode), mode, old)?;
            for c in Channel::ALL.into_iter().skip(2) {
                assert!((t.get(c) - old.get(c)).abs() < 1e-8, "{c:?} {t:?} {mode:?}");
            }
        }
        Ok(())
    }
}
