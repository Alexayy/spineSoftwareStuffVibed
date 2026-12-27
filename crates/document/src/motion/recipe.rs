use super::*;

#[derive(Clone, Debug, Serialize)]
pub struct RecipeInfo {
    pub version: u32,
    pub motion: Motion,
    pub profile: &'static str,
    pub required: &'static [&'static str],
    pub optional: &'static [&'static str],
    pub looping: bool,
    pub phases: &'static str,
    pub channels: &'static str,
}
impl Motion {
    pub fn describe(self) -> RecipeInfo {
        use Motion::*;
        let (required, phases, channels): (&[&str], _, _) = match self {
            Idle => (
                &["pelvis", "torso", "head"],
                "breath, peak, settle",
                "Y, rotation",
            ),
            Walk | Run => (
                &[
                    "pelvis",
                    "torso",
                    "thigh_left",
                    "shin_left",
                    "thigh_right",
                    "shin_right",
                    "arm_left",
                    "arm_right",
                ],
                "left contact, swing, right contact, swing",
                "X, Y, rotation, steps",
            ),
            Jump => (
                &["pelvis", "torso", "arm_left", "arm_right"],
                "coil, launch, apex, land, recover",
                "Y, rotation, launch, apex, land",
            ),
            Turn => (&["root"], "face, narrow, reverse", "scale X"),
            Wave => (
                &["arm_right", "forearm_right"],
                "raise, wave twice, return",
                "rotation",
            ),
            Attack => (
                &["torso", "arm_right"],
                "prepare, strike, recover",
                "rotation",
            ),
            Recoil => (&["torso"], "kick, overshoot, settle", "rotation"),
            Crouch | Sit | Stand => (
                &[
                    "pelvis",
                    "thigh_left",
                    "shin_left",
                    "thigh_right",
                    "shin_right",
                ],
                "prepare, transfer weight, settle",
                "Y, rotation",
            ),
            Hover => (&["root"], "rise, peak, return", "Y"),
            Look => (&["head"], "look, hold, glance, center", "rotation"),
            Blink => (&["eyes"], "close, open", "scale Y, blink"),
            Reaction => (
                &["head", "torso"],
                "hit, overshoot, recover",
                "rotation, hit",
            ),
            Cast => (
                &["torso", "arm_right", "forearm_right"],
                "prepare, release, recover",
                "rotation, release",
            ),
            Fall => (
                &["pelvis", "torso", "head"],
                "stagger, fall, impact",
                "Y, rotation, impact",
            ),
            Fly => (
                &["root", "wing_left", "wing_right"],
                "downstroke, rise, upstroke, settle",
                "Y, rotation",
            ),
            Tail => (
                &["tail", "tail_tip"],
                "sway, tip follows, return",
                "rotation",
            ),
            Trot => (
                &[
                    "root",
                    "front_left",
                    "front_right",
                    "hind_left",
                    "hind_right",
                ],
                "first diagonal, second diagonal",
                "Y, rotation",
            ),
            Swing => (&["prop"], "left, center, right, center, left", "rotation"),
        };
        RecipeInfo {
            version: 1,
            motion: self,
            profile: match self {
                Trot => "quadruped",
                Fly => "winged",
                Tail => "tail",
                Hover | Turn | Swing => "prop",
                _ => "biped",
            },
            required: if matches!(self, Sit | Stand) {
                &[
                    "pelvis",
                    "torso",
                    "thigh_left",
                    "shin_left",
                    "thigh_right",
                    "shin_right",
                ]
            } else {
                required
            },
            optional: if matches!(self, Walk | Run) {
                &["root", "foot_left", "foot_right"]
            } else {
                &[]
            },
            looping: matches!(self, Idle | Walk | Run | Hover | Fly | Tail | Trot | Swing),
            phases,
            channels,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RecipeOptions {
    pub plant: bool,
    pub stride: Option<f64>,
    pub lift: Option<f64>,
    pub bounce: Option<f64>,
    pub root_motion: bool,
    pub samples: u32,
    pub blink: bool,
    pub mirror: bool,
}

impl Default for RecipeOptions {
    fn default() -> Self {
        Self {
            plant: true,
            stride: None,
            lift: None,
            bounce: None,
            root_motion: false,
            samples: 32,
            blink: false,
            mirror: false,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct RecipeDraft {
    pub clip: Clip,
    pub metrics: RecipeMetrics,
}

#[derive(Debug, Default, Serialize)]
pub struct RecipeMetrics {
    pub max_slip: Option<f64>,
    pub seam_error: Option<f64>,
    pub root_delta: Point,
    pub keys: usize,
    pub warnings: Vec<String>,
}

impl RecipeOptions {
    pub fn validate(self, motion: Motion, duration: i64, amplitude: f64) -> Result<()> {
        if !(8..=TICKS_PER_SECOND * 3600).contains(&duration) || !(-10. ..=10.).contains(&amplitude)
        {
            return Err("Use 8 ticks to 1 hour and a finite amplitude in [-10,10]".into());
        }
        if !(8..=128).contains(&self.samples) || !self.samples.is_multiple_of(4) {
            return Err("Set 8 to 128 samples in multiples of four".into());
        }
        if self.stride.is_some_and(|x| !(-1e6..=1e6).contains(&x))
            || [self.lift, self.bounce]
                .into_iter()
                .flatten()
                .any(|x| !(0. ..=1e6).contains(&x))
        {
            return Err(
                "Use finite distances up to 1,000,000 pixels and nonnegative lift and bounce"
                    .into(),
            );
        }
        if matches!(motion, Motion::Walk | Motion::Run) && self.plant {
            if duration < i64::from(self.samples) {
                return Err("Allow at least one tick per gait sample".into());
            }
        } else if self.root_motion
            || self.stride.is_some()
            || self.lift.is_some()
            || self.bounce.is_some()
        {
            return Err(
                "Stride, root motion, lift and bounce require a planted walk or run".into(),
            );
        }
        Ok(())
    }
}

/// Return an editable, validated candidate without modifying the source rig.
pub fn draft(
    r: &Rig,
    id: ClipId,
    name: String,
    motion: Motion,
    duration: i64,
    amplitude: f64,
    options: RecipeOptions,
) -> Result<RecipeDraft> {
    options.validate(motion, duration, amplitude)?;
    if r.clips.iter().any(|c| c.id == id || c.name == name) {
        return Err("Choose a new clip name and identifier".into());
    }
    let mut clip = generate(r, id, name, motion, duration, amplitude)?;
    let mut metrics = RecipeMetrics::default();
    let gait = matches!(motion, Motion::Walk | Motion::Run);
    if options.mirror {
        mirror_tracks(r, &mut clip)?;
    }
    let mut stride = None;
    if gait && options.plant {
        stride = Some(gait::bake(r, &mut clip, motion, amplitude, options)?);
    }
    if options.blink && motion != Motion::Blink {
        clip.events.push(Event {
            audio: None,
            id: KeyId::new(),
            tick: duration * 3 / 4,
            name: "blink".into(),
        });
        clip.events.sort_by_key(|e| e.tick);
    }
    metrics.keys = clip.tracks.iter().map(|t| t.keys.len()).sum();
    gait::measure(r, &clip, motion, stride, options, &mut metrics)?;
    Ok(RecipeDraft { clip, metrics })
}
