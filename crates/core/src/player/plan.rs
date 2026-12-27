//! Portable setup for a new runtime instance. Save this separately from the rig.
use super::*;

pub(super) const MAX_TRANSITIONS: usize = 4096;
/// Ordered pair rules use stable clip identifiers. A list keeps this format
/// serializable with JSON, including when a pair maps a clip to itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipTransition {
    pub from: ClipId,
    pub to: ClipId,
    pub rule: Transition,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaybackPlan {
    pub version: u32,
    pub rig: RigId,
    pub skins: Vec<SkinId>,
    pub tracks: BTreeMap<u32, TrackPlan>,
    #[serde(default, skip_serializing_if = "Transition::is_default")]
    pub default_transition: Transition,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<ClipTransition>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackPlan {
    pub speed: f64,
    pub alpha: f64,
    pub additive: bool,
    pub mask: Option<BoneId>,
    pub entries: Vec<PlayEntry>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayEntry {
    pub clip: ClipId,
    pub options: PlayOptions,
    pub delay: i64,
}

impl PlaybackPlan {
    pub fn new(rig: RigId) -> Self {
        Self {
            version: 1,
            rig,
            skins: vec![],
            tracks: BTreeMap::new(),
            default_transition: Transition::default(),
            transitions: Vec::new(),
        }
    }
    pub fn instantiate(&self, rig: Arc<Rig>) -> Result<Player> {
        if self.version != 1 || self.rig != rig.id || self.tracks.len() > 256 {
            return Err("Unsupported playback plan, wrong rig or too many tracks".into());
        }
        let mut player = Player::new(rig);
        player.set_skins(&self.skins)?;
        player.set_default_transition(self.default_transition)?;
        if self.transitions.len() > MAX_TRANSITIONS {
            return Err("Too many clip transitions".into());
        }
        let mut pairs = BTreeSet::new();
        for t in &self.transitions {
            if !pairs.insert((t.from, t.to)) {
                return Err("Duplicate clip pair".into());
            }
            player.set_transition(t.from, t.to, Some(t.rule))?;
        }
        let mut budget = 16384usize;
        for (&index, track) in &self.tracks {
            budget = budget
                .checked_sub(track.entries.len())
                .ok_or("Too many playback entries")?;
            let (first, queue) = track.entries.split_first().ok_or("Empty playback track")?;
            if first.delay != 0 {
                return Err("The first entry may not be delayed".into());
            }
            player.play_with(index, first.clip, first.options)?;
            track.configure(&mut player, index)?;
            for e in queue {
                player.enqueue_with(index, e.clip, e.delay, e.options)?;
            }
        }
        Ok(player)
    }
}

impl TrackPlan {
    pub fn configure(&self, p: &mut Player, index: u32) -> Result<()> {
        if !(0.001..=16.).contains(&self.speed) || !(0. ..=1.).contains(&self.alpha) {
            return Err("Invalid speed or alpha".into());
        }
        p.set_mask(index, self.mask.as_ref().map(std::slice::from_ref), true)?;
        p.configure(index, self.alpha, self.additive)?;
        p.set_speed(index, self.speed)
    }
}
