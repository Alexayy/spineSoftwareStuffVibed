//! A member of one or more skins is enabled by their union. Unlisted objects
//! are shared. Mapping precedence remains last-wins and is independent of this
//! union. Check dependencies once at the document boundary for every stack.
use super::*;

type Membership = BTreeSet<SkinId>;
impl Rig {
    pub(crate) fn inactive_members(
        &self,
        active: &[&Skin],
    ) -> (BTreeSet<BoneId>, BTreeSet<ConstraintId>) {
        let mut bones: BTreeSet<_> = self
            .skins
            .iter()
            .flat_map(|s| s.bones.iter().copied())
            .collect();
        let mut constraints: BTreeSet<_> = self
            .skins
            .iter()
            .flat_map(|s| s.constraints.iter().copied())
            .collect();
        for skin in active {
            for id in &skin.bones {
                bones.remove(id);
            }
            for id in &skin.constraints {
                constraints.remove(id);
            }
        }
        (bones, constraints)
    }

    /// A shared child cannot depend on a conditional parent. Selecting a
    /// whole branch avoids transient invalid states while editing a skin.
    pub fn skin_branch(&self, root: BoneId) -> Result<BTreeSet<BoneId>> {
        if self.bone(root)?.parent.is_none() {
            return Err("Keep the rig root shared by all skins".into());
        }
        let mut branch = BTreeSet::from([root]);
        for b in self.ordered()? {
            if b.parent.is_some_and(|p| branch.contains(&p)) {
                branch.insert(b.id);
            }
        }
        Ok(branch)
    }

    pub(crate) fn validate_skin_members(&self) -> Result<()> {
        if self
            .skins
            .iter()
            .all(|s| s.bones.is_empty() && s.constraints.is_empty())
        {
            return Ok(());
        }
        let mut bones: BTreeMap<BoneId, Membership> = BTreeMap::new();
        let mut solvers: BTreeMap<ConstraintId, Membership> = BTreeMap::new();
        let by_id = self
            .bones
            .iter()
            .map(|b| (b.id, b))
            .collect::<BTreeMap<_, _>>();
        let constraints = self
            .constraints
            .iter()
            .map(|c| c.id)
            .collect::<BTreeSet<_>>();
        let mut budget = 4_000_000usize;
        for s in &self.skins {
            budget = budget
                .checked_sub(s.bones.len() + s.constraints.len())
                .ok_or("Too many skin memberships")?;
            for &id in &s.bones {
                let b = by_id
                    .get(&id)
                    .ok_or_else(|| format!("Skin {} references missing bone {id}", s.name))?;
                if b.parent.is_none() {
                    return Err("Keep the rig root shared by all skins".into());
                }
                bones.entry(id).or_default().insert(s.id);
            }
            for &id in &s.constraints {
                if !constraints.contains(&id) {
                    return Err(format!(
                        "Skin {} references missing constraint {id}",
                        s.name
                    ));
                }
                solvers.entry(id).or_default().insert(s.id);
            }
        }
        if bones.is_empty() {
            return Ok(());
        }
        // If the source is conditional, every skin that can activate its
        // consumer must also activate the source. A shared consumer can be
        // active with no skins, so it cannot require a conditional source.
        let mut require = |source: BoneId, users: Option<&Membership>, name: &str| -> Result<()> {
            if let Some(required) = bones.get(&source) {
                budget = budget
                    .checked_sub(users.map_or(1, Membership::len))
                    .ok_or("Skin dependency work limit")?;
                if users.is_none_or(|u| !u.is_subset(required)) {
                    return Err(format!(
                        "Skin dependency: {name} requires {}. Include both in the same skins or make the required bone shared.",
                        by_id[&source].name
                    ));
                }
            }
            Ok(())
        };
        for b in &self.bones {
            if let Some(parent) = b.parent {
                require(parent, bones.get(&b.id), &b.name)?;
            }
        }
        let attachments = self
            .attachments
            .iter()
            .map(|a| (a.id, a))
            .collect::<BTreeMap<_, _>>();
        let owners = self
            .slots
            .iter()
            .map(|s| (s.id, s.bone))
            .collect::<BTreeMap<_, _>>();
        for c in &self.constraints {
            let users = solvers.get(&c.id);
            let mut need = |b| require(b, users, &c.name);
            match c.solver {
                Solver::IkChain {
                    bone, tip, target, ..
                } => {
                    need(bone)?;
                    need(tip)?;
                    need(target)?;
                }
                Solver::Transform { bone, target, .. } | Solver::Copy { bone, target, .. } => {
                    need(bone)?;
                    need(target)?;
                }
                Solver::Ik {
                    bone,
                    child,
                    target,
                    ..
                } => {
                    need(bone)?;
                    need(target)?;
                    if let Some(id) = child {
                        need(id)?;
                    }
                }
                Solver::Follow { bone, path, .. } | Solver::PathChain { bone, path, .. } => {
                    need(bone)?;
                    if let Solver::PathChain { tip, .. } = c.solver {
                        need(tip)?;
                    }
                    need(owners[&attachments[&path].slot])?;
                }
                Solver::Spring { bone, .. } => need(bone)?,
                Solver::Physics {
                    bone, force_bone, ..
                }
                | Solver::Dynamics {
                    bone, force_bone, ..
                } => {
                    need(bone)?;
                    if let Some(id) = force_bone {
                        need(id)?;
                    }
                }
                Solver::Slider { source, clip, .. } | Solver::Driver { source, clip, .. } => {
                    need(source)?;
                    for t in &self.clip(clip)?.tracks {
                        if let Target::Bone { bone, .. } = t.target {
                            need(bone)?;
                        }
                    }
                }
            }
        }
        let mut logical = self
            .slots
            .iter()
            .filter_map(|s| s.attachment)
            .collect::<BTreeSet<_>>();
        for track in self.clips.iter().flat_map(|c| &c.tracks) {
            if matches!(track.target, Target::Attachment { .. }) {
                for key in &track.keys {
                    if let Value::Attachment(Some(id)) = key.value {
                        logical.insert(id);
                    }
                }
            }
        }
        // Index positive influences once per canonical surface. Skin-only
        // replacements may rely on controls brought in by their own skin.
        let mut needed = BTreeMap::new();
        for a in &self.attachments {
            let mut ids = BTreeSet::new();
            let mut inspect = |map: &Influences| {
                ids.extend(
                    map.iter()
                        .filter_map(|(&b, &w)| (w > 0. && bones.contains_key(&b)).then_some(b)),
                );
            };
            match &a.shape {
                Shape::Mesh { vertices, .. } => vertices.iter().for_each(|v| inspect(&v.weights)),
                shape => {
                    if let Some((_, weights)) = shape.control_points() {
                        weights.iter().for_each(inspect);
                    }
                }
            }
            if !ids.is_empty() {
                needed.insert(a.id, ids);
            }
        }
        let mut surface = |id: AttachmentId, skin: Option<&Skin>| -> Result<()> {
            let a = attachments[&id];
            let base = if let Shape::Linked { source, .. } = a.shape {
                source
            } else {
                id
            };
            if let Some(list) = needed.get(&base) {
                for &bone in list {
                    if skin.is_some_and(|s| s.bones.contains(&bone)) {
                        continue;
                    }
                    require(bone, bones.get(&owners[&a.slot]), &a.name)?;
                }
            }
            Ok(())
        };
        for &id in &logical {
            surface(id, None)?;
        }
        for s in &self.skins {
            for (&src, &dst) in &s.mappings {
                if logical.contains(&src) {
                    surface(dst, Some(s))?;
                }
            }
        }
        Ok(())
    }
}
