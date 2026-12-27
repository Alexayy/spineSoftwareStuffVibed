use crate::*;

/// Timed sequence keys are anchored at their own authored tick.
/// Reverse modes start on the given frame and travel backwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceMode {
    Hold,
    Once,
    Loop,
    PingPong,
    ReverseOnce,
    ReverseLoop,
    ReversePingPong,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequencePlayback {
    pub start: u32,
    pub ticks_per_frame: i64,
    pub mode: SequenceMode,
}
impl SequencePlayback {
    pub fn frame(self, elapsed: i64, count: usize) -> Result<u32> {
        use SequenceMode::*;
        if self.start as usize >= count
            || count > u32::MAX as usize
            || self.ticks_per_frame <= 0
            || elapsed < 0
        {
            return Err("Invalid sequence start, count, time or frame delay".into());
        }
        if count == 1 || self.mode == Hold {
            return Ok(self.start);
        }
        let delta = i128::from(elapsed / self.ticks_per_frame);
        let pos = i128::from(self.start)
            + if matches!(self.mode, ReverseOnce | ReverseLoop | ReversePingPong) {
                -delta
            } else {
                delta
            };
        let n = count as i128;
        Ok(match self.mode {
            Hold => self.start,
            Once | ReverseOnce => pos.clamp(0, n - 1) as u32,
            Loop | ReverseLoop => pos.rem_euclid(n) as u32,
            PingPong | ReversePingPong => {
                let period = 2 * (n - 1);
                let a = pos.rem_euclid(period);
                a.min(period - a) as u32
            }
        })
    }
}

impl Rig {
    /// Resolve dynamic keys using the referenced definition. The raw curve
    /// sampler keeps timed key parameters available for editor inspection.
    pub fn sample_track(&self, t: &Track, tick: i64) -> Result<Option<Value>> {
        let value = t.sample(tick);
        let Some(Value::Sequence(config)) = value else {
            return Ok(value);
        };
        let Target::Sequence { attachment } = t.target else {
            return Err("Invalid sequence key target".into());
        };
        let Some(Shape::Sequence { assets, .. }) = self
            .attachments
            .iter()
            .find(|a| a.id == attachment)
            .map(|a| &a.shape)
        else {
            return Err("Missing sequence definition".into());
        };
        let start = t.keys[t.keys.partition_point(|k| k.tick <= tick) - 1].tick;
        Ok(Some(Value::Index(
            config.frame(tick - start, assets.len())?,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_modes_respect_start_index_boundaries_and_singletons() {
        use SequenceMode::*;
        for (mode, expected) in [
            (Hold, [1, 1, 1, 1, 1, 1]),
            (Once, [1, 2, 3, 3, 3, 3]),
            (Loop, [1, 2, 3, 0, 1, 2]),
            (PingPong, [1, 2, 3, 2, 1, 0]),
            (ReverseOnce, [1, 0, 0, 0, 0, 0]),
            (ReverseLoop, [1, 0, 3, 2, 1, 0]),
            (ReversePingPong, [1, 0, 1, 2, 3, 2]),
        ] {
            let mut seq = SequencePlayback {
                mode,
                ticks_per_frame: 33,
                start: 1,
            };
            for (i, want) in expected.into_iter().enumerate() {
                for t in [33 * i as i64, 33 * i as i64 + 32] {
                    assert_eq!(seq.frame(t, 4), Ok(want));
                }
            }
            assert!(seq.frame(0, 1).is_err());
            seq.start = 0;
            assert_eq!(seq.frame(i64::MAX, 1), Ok(0));
            assert!(seq.frame(-1, 4).is_err());
            seq.ticks_per_frame = 0;
            assert!(seq.frame(5, 4).is_err());
        }
    }
}
