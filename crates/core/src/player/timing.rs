//! Integer track clocks and half-open event crossings.
use super::*;
use NotificationKind::*;

impl Cursor {
    pub(super) fn remaining(self) -> i64 {
        if self.direction == Direction::Forward {
            self.end - self.at
        } else {
            self.at - self.start
        }
    }
    fn restart(&mut self) {
        self.at = if self.direction == Direction::Forward {
            self.start
        } else {
            self.end
        };
        self.finished = false;
    }
    fn move_by(&mut self, dt: i64) {
        debug_assert!((0..=self.remaining()).contains(&dt));
        if self.direction == Direction::Forward {
            self.at += dt
        } else {
            self.at -= dt
        }
    }
}

pub(super) struct Pending {
    pub(super) items: Vec<(i64, Notification)>,
    pub(super) track: u32,
    pub(super) rate: i128,
    pub(super) carry: i128,
    budget: usize,
}
impl Pending {
    pub(super) fn new(track: u32) -> Self {
        Self {
            items: vec![],
            track,
            rate: 1000,
            carry: 0,
            budget: 65536,
        }
    }
    fn spend(&mut self) -> Result<()> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("Too many transitions, advance by a smaller delta")?;
        Ok(())
    }
    fn push(&mut self, time: i64, cursor: Cursor, kind: NotificationKind) -> Result<()> {
        if self.items.len() >= MAX_EVENTS {
            return Err("Too many events in one update".into());
        }
        // Earliest integral player tick at which the local event has been crossed.
        let elapsed = ((i128::from(time) * 1000 - self.carry).max(0) + self.rate - 1) / self.rate;
        self.items.push((
            elapsed as i64,
            Notification {
                sequence: 0,
                track: self.track,
                clip: cursor.id,
                tick: cursor.at,
                kind,
            },
        ));
        Ok(())
    }
    fn activation(&mut self, rig: &Rig, time: i64, c: Cursor) -> Result<()> {
        if c.direction == Direction::Reverse {
            return Ok(());
        }
        let clip = rig.clip(c.id)?;
        let first = clip.events.partition_point(|e| e.tick < c.at);
        for e in clip.events[first..].iter().take_while(|e| e.tick == c.at) {
            self.push(time, c, Authored(e.clone()))?;
        }
        Ok(())
    }
    fn cross(&mut self, rig: &Rig, time: i64, c: &mut Cursor, dt: i64) -> Result<()> {
        if dt == 0 {
            return Ok(());
        }
        let previous = c.at;
        c.move_by(dt);
        if c.direction == Direction::Reverse {
            return Ok(());
        }
        let events = &rig.clip(c.id)?.events;
        let mut emit = |e: &Event| {
            self.push(
                time + (e.tick - previous).abs(),
                Cursor { at: e.tick, ..*c },
                Authored(e.clone()),
            )
        };
        if c.direction == Direction::Forward {
            let first = events.partition_point(|e| e.tick <= previous);
            for e in events[first..].iter().take_while(|e| e.tick <= c.at) {
                emit(e)?
            }
        } else {
            let first = events.partition_point(|e| e.tick < c.at);
            let last = events.partition_point(|e| e.tick < previous);
            // Reverse the sequence of timestamps, keeping insertion order
            // within each group of simultaneous keys.
            for group in events[first..last].chunk_by(|a, b| a.tick == b.tick).rev() {
                for e in group {
                    emit(e)?
                }
            }
        }
        Ok(())
    }
}

impl State {
    pub(super) fn start(&mut self, rig: &Rig, time: i64, p: &mut Pending) -> Result<()> {
        p.push(time, self.current, Started)?;
        p.activation(rig, time, self.current)?;
        if self.current.remaining() == 0 {
            p.push(time, self.current, Finished)?;
            self.current.finished = true;
        }
        Ok(())
    }
    pub(super) fn remove(&self, time: i64, p: &mut Pending) -> Result<()> {
        if let Some(f) = &self.fade {
            p.push(time, f.from, Removed)?;
        }
        if !self.current.finished {
            p.push(time, self.current, Interrupted)?;
        }
        p.push(time, self.current, Removed)
    }
    pub(super) fn replace(
        &mut self,
        rig: &Rig,
        next: Queued,
        time: i64,
        p: &mut Pending,
        interrupt: bool,
    ) -> Result<()> {
        let rule = next.transition;
        let mut old = self.current;
        let mut frozen = None;
        if let Some(f) = &self.fade {
            // Freeze the interrupted *sparse local contribution*, never the
            // lower tracks or final world geometry.
            if rule.duration > 0 || rule.hold_previous {
                frozen = Some(Arc::new(self.sample(rig)?));
            }
            p.push(time, f.from, Removed)?;
        }
        if interrupt && !old.finished {
            p.push(time, old, Interrupted)?;
        }
        if !interrupt {
            old.looping = false;
        }
        if rule.duration > 0 {
            self.fade = Some(Fade {
                from: old,
                elapsed: 0,
                rule,
                frozen,
            });
        } else {
            self.fade = None;
            self.held = if rule.hold_previous {
                match frozen {
                    Some(sample) => sample,
                    None => Arc::new(self.source(rig, old)?),
                }
            } else {
                Default::default()
            };
            p.push(time, old, Removed)?;
        }
        self.release = None;
        self.physics_start = None;
        self.current = next.cursor;
        Ok(())
    }
    fn update_fade(&mut self, rig: &Rig, time: i64, dt: i64, p: &mut Pending) -> Result<()> {
        let Some(f) = &mut self.fade else {
            return Ok(());
        };
        let span = dt.min(f.rule.duration - f.elapsed);
        let mut rest = span;
        while rest > 0 {
            p.spend()?;
            let c = &mut f.from;
            let part = c.remaining().min(rest);
            let passed = span - rest;
            let cutoff = (f.rule.duration as f64 * f.rule.outgoing_events_until).floor() as i64;
            let audible = part.min((cutoff - (f.elapsed + passed)).max(0));
            if audible > 0 {
                p.cross(rig, time + passed, c, audible)?;
            }
            c.move_by(part - audible);
            rest -= part;
            if c.remaining() == 0 {
                if c.looping && c.start < c.end {
                    c.restart();
                    if f.elapsed + (span - rest) <= cutoff && cutoff > 0 {
                        p.activation(rig, time + (span - rest), *c)?;
                    }
                } else {
                    break;
                }
            }
        }
        f.elapsed += span;
        if f.elapsed == f.rule.duration {
            let f = self.fade.take().unwrap();
            p.push(time + span, f.from, Removed)?;
            self.held = if f.rule.hold_previous {
                match f.frozen {
                    Some(sample) => sample,
                    None => Arc::new(self.source(rig, f.from)?),
                }
            } else {
                Default::default()
            };
        }
        Ok(())
    }

    /// Returns true when a release has crossed its end.
    pub(super) fn advance(&mut self, rig: &Rig, delta: i64, p: &mut Pending) -> Result<bool> {
        let delta = self.release.map_or(delta, |(at, end)| delta.min(end - at));
        let mut time = 0;
        loop {
            p.spend()?;
            let dt = self.current.remaining().min(delta - time);
            self.update_fade(rig, time, dt, p)?;
            p.cross(rig, time, &mut self.current, dt)?;
            time += dt;
            if self.current.remaining() > 0 {
                break;
            }
            if self.queue.is_empty()
                && self.current.looping
                && self.current.start < self.current.end
            {
                if dt == 0 && time == delta {
                    break;
                }
                p.push(time, self.current, LoopCompleted)?;
                self.physics_start = None;
                self.current.restart();
                p.activation(rig, time, self.current)?;
                if time == delta {
                    break;
                }
                continue;
            }
            if !self.current.finished {
                self.current.finished = true;
                p.push(time, self.current, Finished)?;
            }
            let Some(next) = self.queue.front_mut() else {
                self.update_fade(rig, time, delta - time, p)?;
                break;
            };
            let wait = next.delay.min(delta - time);
            next.delay -= wait;
            let ready = next.delay == 0;
            self.update_fade(rig, time, wait, p)?;
            if !ready {
                break;
            }
            time += wait;
            let entry = self.queue.pop_front().ok_or("Missing queued entry")?;
            self.replace(rig, entry, time, p, false)?;
            self.start(rig, time, p)?;
            if time == delta && self.current.start != self.current.end {
                break;
            }
        }
        if let Some((elapsed, end)) = &mut self.release {
            *elapsed += delta;
            if elapsed == end {
                self.remove(delta, p)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
