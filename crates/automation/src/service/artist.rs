//! Turn artist-facing names into stable references only in a read-only draft.
//! The commit reuses the reviewed commands and checks the original revision.
use super::*;
use crate::Selection;
use luma_core::{Bone, BoneId, Clip, ClipId, ProjectId, Rig, RigId};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

mod animation;
mod rig;

pub const GUIDE_URI: &str = "luma://guide/animation";
pub const GUIDE: &str = include_str!("../../../../docs/artist-tools.md");
const TTL: Duration = Duration::from_secs(600);
const MAX_DRAFT: usize = 2 << 20;

fn items<'a>(a: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    a[k].as_array().into_iter().flatten()
}

// UUIDs win over display names. Names are exact and scoped to one entity type.
fn resolve<'a, T: 'a>(
    kind: &str,
    query: &str,
    candidates: impl Iterator<Item = (&'a T, Uuid, &'a str)>,
) -> Result<&'a T> {
    let uuid = Uuid::parse_str(query).ok();
    let mut matches = candidates.filter(|(_, id, name)| uuid.map_or(*name == query, |v| v == *id));
    let Some((item, id, _)) = matches.next() else {
        return Err(format!(
            "ENTITY_NOT_FOUND: No {kind} matches {query:?}. Use get_animation_context for exact names and IDs."
        ));
    };
    if let Some((_, other, _)) = matches.next() {
        return Err(format!(
            "NAME_AMBIGUOUS: Multiple {kind} entries match {query:?}, including {id} and {other}. Specify one UUID."
        ));
    }
    Ok(item)
}
fn selected<'a>(s: &'a Snapshot, a: &Value) -> Result<&'a Rig> {
    match a["rig"].as_str() {
        Some(name) => resolve(
            "rig",
            name,
            s.project.rigs.iter().map(|r| (r, r.id.0, r.name.as_str())),
        ),
        None => match s.project.rigs.as_slice() {
            [r] => Ok(r),
            [] => Err("ENTITY_NOT_FOUND: This project has no rig".into()),
            _ => Err(
                "NAME_AMBIGUOUS: Multiple rigs. Call get_status and provide rig by name or ID."
                    .into(),
            ),
        },
    }
}
fn bone<'a>(bones: &'a [Bone], query: &str) -> Result<&'a Bone> {
    if let Some(role) = query.strip_prefix("role:") {
        let mut found = bones.iter().filter(|b| b.role.as_deref() == Some(role));
        let b=found.next().ok_or_else(||format!("ENTITY_NOT_FOUND: No bone has role {role:?}. Check get_animation_context or assign it with draft_rig."))?;
        if let Some(other) = found.next() {
            return Err(format!(
                "NAME_AMBIGUOUS: Role {role:?} belongs to {} and {}. Use a bone UUID.",
                b.id, other.id
            ));
        }
        Ok(b)
    } else {
        resolve(
            "bone",
            query,
            bones.iter().map(|b| (b, b.id.0, b.name.as_str())),
        )
    }
}
fn clip<'a>(r: &'a Rig, query: &str) -> Result<&'a Clip> {
    resolve(
        "clip",
        query,
        r.clips.iter().map(|c| (c, c.id.0, c.name.as_str())),
    )
}
fn slot<'a>(r: &'a Rig, query: &str) -> Result<&'a luma_core::Slot> {
    resolve(
        "slot",
        query,
        r.slots.iter().map(|s| (s, s.id.0, s.name.as_str())),
    )
}
fn key_count(c: &Clip) -> usize {
    c.tracks.iter().map(|t| t.keys.len()).sum()
}

pub(super) fn context(s: &Snapshot, a: &Value) -> Result<Value> {
    let r = selected(s, a)?;
    let offset = a["offset"].as_u64().unwrap_or(0) as usize;
    let limit = a["limit"].as_u64().unwrap_or(48) as usize;
    let world = r.setup_world()?;
    let names = r
        .bones
        .iter()
        .map(|b| (b.id, b.name.as_str()))
        .collect::<BTreeMap<_, _>>();
    let bones=r.bones.iter().skip(offset).take(limit).map(|b|{
        let m=world[&b.id];
        json!({"id":b.id,"name":b.name,"parent":b.parent.map(|p|names[&p]),"parent_id":b.parent,
        "role":b.role,"length":b.length,"rest":b.rest,"origin":m.point([0.,0.]),"tip":m.point([b.length,0.])})
    }).collect::<Vec<_>>();
    let slots=r.slots.iter().skip(offset).take(limit).map(|v| {
        let active=v.attachment.and_then(|id|r.attachments.iter().find(|a|a.id==id));
        json!({"id":v.id,"name":v.name,"bone":names[&v.bone],"attachment":v.attachment,"art":active.map(|a|&a.name)})
    }).collect::<Vec<_>>();
    let clips=r.clips.iter().skip(offset).take(limit).map(|c| json!({"name":c.name,"id":c.id,"seconds":c.duration as f64/TICKS_PER_SECOND as f64,"ticks":c.duration,"keys":key_count(c),"events":c.events.len()})).collect::<Vec<_>>();
    let skins = r
        .skins
        .iter()
        .skip(offset)
        .take(limit)
        .map(|v| json!({"id":v.id,"name":v.name}))
        .collect::<Vec<_>>();
    let constraints = r
        .constraints
        .iter()
        .skip(offset)
        .take(limit)
        .map(|v| {
            let parameters = v
                .solver
                .parameters()
                .into_iter()
                .map(|(parameter, value)| {
                    let (min, max) = parameter.range();
                    json!({"parameter":parameter,"setup":value,"min":min,"max":max})
                })
                .collect::<Vec<_>>();
            json!({"id":v.id,"name":v.name,"mix":v.mix,"parameters":parameters})
        })
        .collect::<Vec<_>>();
    let recipes = crate::review::recipes(Some(s), &json!({"rig":r.id}))?;
    let ready = items(&recipes, "recipes")
        .filter(|v| v["roles_ready"] == true)
        .map(|v| v["motion"].clone())
        .collect::<Vec<_>>();
    Ok(
        json!({"document_id":s.project.id,"revision":s.revision,"rig":r.id,"name":r.name,
        "guard":{"document_id":s.project.id,"expected_revision":s.revision},
        "offset":offset,"limit":limit,"totals":{"bones":r.bones.len(),"slots":r.slots.len(),"clips":r.clips.len(),"skins":r.skins.len(),"constraints":r.constraints.len()},
        "bones":bones,"slots":slots,"clips":clips,"skins":skins,"constraints":constraints,"ready_recipes":ready,
        "coordinates":"Setup origins and tips are world pixels. Keys use local offsets, Y up, rotation in degrees and scale factors.",
        "guide":GUIDE_URI,"next_step":"Use draft_animation for new motion, draft_rig for setup, or review_animation to inspect an existing clip."}),
    )
}

struct Proposal {
    commands: Vec<Command>,
    clip: Option<ClipId>,
    details: Value,
}
struct Draft {
    id: Uuid,
    at: Instant,
    document: ProjectId,
    revision: u64,
    rig: RigId,
    proposal: Proposal,
}
#[derive(Default)]
pub(crate) struct Drafts(VecDeque<Draft>);
impl Drafts {
    pub(crate) fn forget(&mut self, closed: &Value) {
        self.0.retain(|d| json!(d.document) != *closed);
    }
    fn prune(&mut self) {
        self.0.retain(|v| v.at.elapsed() < TTL)
    }
    fn store(&mut self, proposal: Proposal, out: &mut Output) -> Result<()> {
        let data = &mut out.data;
        let draft = Draft {
            id: Uuid::new_v4(),
            at: Instant::now(),
            document: field(data, "document_id")?,
            revision: field(data, "revision")?,
            rig: field(data, "rig")?,
            proposal,
        };
        data["draft_id"] = json!(draft.id);
        data["commit"] = json!({"document_id":draft.document,"expected_revision":draft.revision,"draft_id":draft.id});
        data["draft_ttl_seconds"] = json!(TTL.as_secs());
        data["command_count"] = json!(draft.proposal.commands.len());
        data["dry_run"] = json!(true);
        data["next_step"] = json!(
            "Review the preview and diagnostics. To apply one undoable edit, pass the commit object unchanged to commit_draft. To revise, request another draft."
        );
        self.prune();
        if self.0.len() >= 8 {
            self.0.pop_front();
        }
        self.0.push_back(draft);
        Ok(())
    }
    pub(crate) fn recipe(&mut self, out: &mut Output) -> Result<()> {
        let commands = vec![field::<Command>(&out.data, "command")?];
        if serde_json::to_vec(&commands).map_err(err)?.len() <= MAX_DRAFT {
            self.store(
                Proposal {
                    commands,
                    clip: Some(field(&out.data, "clip")?),
                    details: json!({}),
                },
                out,
            )?;
        }
        Ok(())
    }
    pub(crate) fn prepare(&mut self, host: &mut Host, tool: &str, a: &Value) -> Result<Output> {
        let s = host.read()?;
        let guard = if a.get("document_id").is_some() || a.get("expected_revision").is_some() {
            let given = guard(a)?;
            if given.document_id != s.project.id || given.expected_revision != s.revision {
                return Err(format!(
                    "REVISION_CONFLICT: active document {} revision {}",
                    s.project.id, s.revision
                ));
            }
            given
        } else {
            Guard {
                document_id: s.project.id,
                expected_revision: s.revision,
            }
        };
        let r = selected(&s, a)?;
        let proposal = if tool == "draft_rig" {
            rig::propose(r, a)?
        } else {
            animation::propose(r, a)?
        };
        if proposal.commands.is_empty() {
            return Err("Provide at least one edit to preview".into());
        }
        if proposal.commands.len() > 256
            || serde_json::to_vec(&proposal.commands).map_err(err)?.len() > MAX_DRAFT
        {
            return Err("Draft exceeds 256 edits or 2 MiB. Split into smaller drafts.".into());
        }
        let id = r.id;
        drop(s);
        let draft = host.dispatch(Request::Edit(
            guard,
            Edit::Apply {
                commands: proposal.commands.clone(),
                dry_run: true,
            },
        ))?;
        let rig = draft.project.rig(id)?;
        let mut out = if let Some(clip) = proposal.clip {
            animation::review(&draft, rig, rig.clip(clip)?, a)?
        } else if a["preview"] != false {
            let mut opts = a.clone();
            if opts.get("overlays").is_none() {
                opts["overlays"] = json!(["bones"]);
            }
            crate::preview::preview(
                &draft,
                &opts,
                Selection {
                    rig: Some(id),
                    setup: true,
                    ..Default::default()
                },
                false,
            )?
        } else {
            json!({"document_id":draft.project.id,"revision":draft.revision,"rig":id}).into()
        };
        out.data["changes"] = proposal.details.clone();
        out.data["validation"] = crate::review::validate(&draft);
        self.store(proposal, &mut out)?;
        Ok(out)
    }
    pub(crate) fn commit(&mut self, host: &mut Host, a: &Value) -> Result<Output> {
        self.prune();
        let id: Uuid = field(a, "draft_id")?;
        let draft = self.0.iter().find(|d| d.id == id).ok_or(
            "DRAFT_UNAVAILABLE: Draft not found in this session or expired. Preview again.",
        )?;
        let guard = guard(a)?;
        if guard.document_id != draft.document || guard.expected_revision != draft.revision {
            return Err("REVISION_CONFLICT: Commit must use the exact document and revision returned by the draft".into());
        }
        let s = host.dispatch(Request::Edit(
            guard,
            Edit::Apply {
                commands: draft.proposal.commands.clone(),
                dry_run: false,
            },
        ))?;
        let mut data = json!({"document_id":s.project.id,"base_revision":draft.revision,"revision":s.revision,
            "dirty":s.dirty,"dry_run":false,"draft_id":id,"command_count":draft.proposal.commands.len(),
            "rig":draft.rig,"changes":draft.proposal.details,"undo":{"document_id":s.project.id,"expected_revision":s.revision},
            "next_step":"Inspect with get_animation_context or review_animation. This edit is in memory. Save or export separately when requested."});
        if let Some(clip) = draft.proposal.clip {
            data["clip"] = json!(clip);
        }
        Ok(data.into())
    }
}

pub(super) fn review(s: &Snapshot, a: &Value) -> Result<Output> {
    let r = selected(s, a)?;
    animation::review(s, r, clip(r, a["clip"].as_str().ok_or("Missing clip")?)?, a)
}

#[cfg(any(target_os = "linux", windows))]
pub(super) fn show(s: &Snapshot, a: &Value) -> Result<crate::PlaybackView> {
    let r = selected(s, a)?;
    let c = clip(r, a["clip"].as_str().ok_or("Choose a clip by name or ID")?)?;
    let tick = animation::Timing::new(a)?.at(a.get("at").unwrap_or(&json!(0)), c.duration)?;
    Ok(crate::PlaybackView {
        rig: r.id,
        clip: c.id,
        tick,
        play: a["play"] == true,
    })
}
