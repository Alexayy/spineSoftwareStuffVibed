//! Shared cue planning for CLI and headless MCP. Each transport supplies
//! its own bounded reader after validating the destination and revision.
use crate::Selection;
use luma_core::{AudioCue, ClipId, Event, KeyId, Project, Result, RigId};
use luma_document::Command;

pub(crate) struct CueEdit {
    pub rig: RigId,
    pub clip: ClipId,
    pub event: Event,
    replace: bool,
}
impl CueEdit {
    pub fn command(self) -> Command {
        let Self {
            rig,
            clip,
            event,
            replace,
        } = self;
        if replace {
            Command::ReplaceEvent { rig, clip, event }
        } else {
            Command::AddEvent { rig, clip, event }
        }
    }
}

pub(crate) struct CueInput {
    pub event: Option<KeyId>,
    pub name: Option<String>,
    pub tick: Option<i64>,
    pub gain: Option<f64>,
    pub balance: Option<f64>,
}

impl CueInput {
    pub fn plan(
        self,
        p: &Project,
        sel: &Selection,
        decode: impl FnOnce() -> Result<AudioCue>,
    ) -> Result<CueEdit> {
        let rig = sel.rig(p)?;
        let clip = rig.clip(sel.animation(rig)?)?;
        let mut event = match (self.event, self.name, self.tick) {
            (Some(id), None, None) => clip
                .events
                .iter()
                .find(|e| e.id == id)
                .cloned()
                .ok_or("Unknown event")?,
            (Some(_), _, _) => return Err("Relink with event alone. Omit name and tick".into()),
            (None, Some(name), Some(tick)) => Event {
                id: KeyId::new(),
                name,
                tick,
                audio: None,
            },
            _ => return Err("New audio requires an event name and tick".into()),
        };
        if !(0..=clip.duration).contains(&event.tick) {
            return Err("Event outside clip duration".into());
        }
        if self.gain.is_some_and(|v| !(0.0..=4.).contains(&v))
            || self.balance.is_some_and(|v| !(-1.0..=1.).contains(&v))
        {
            return Err("Use gain from 0 to 4 and balance from -1 to 1".into());
        }
        let mut cue = decode()?;
        let old = event.audio.as_ref();
        cue.gain = self
            .gain
            .map(|v| v as f32)
            .unwrap_or_else(|| old.map_or(1., |c| c.gain));
        cue.balance = self
            .balance
            .map(|v| v as f32)
            .unwrap_or_else(|| old.map_or(0., |c| c.balance));
        event.audio = Some(cue);
        Ok(CueEdit {
            rig: rig.id,
            clip: clip.id,
            event,
            replace: self.event.is_some(),
        })
    }
}
