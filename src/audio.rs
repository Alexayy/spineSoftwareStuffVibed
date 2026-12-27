//! Forward-only sound monitoring. Arbitrary pose queries and scrubs stay silent.
use crate::{
    Shared,
    panels::*,
    session::{Request, State},
};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::Command;
use std::{
    io::Write,
    process::{Child, Command as Process, Stdio},
};

pub struct Monitor {
    children: Vec<Child>,
    master: f32,
    mute: bool,
    device: String,
}
impl Default for Monitor {
    fn default() -> Self {
        Self {
            children: vec![],
            master: 1.,
            mute: false,
            device: String::new(),
        }
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Monitor {
    pub fn stop(&mut self) {
        for mut child in self.children.drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    pub fn reap(&mut self) -> Result<()> {
        let mut failed = false;
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                failed |= !status.success();
                false
            }
            Err(_) => {
                failed = true;
                let _ = child.kill();
                let _ = child.wait();
                false
            }
        });
        if failed {
            Err("Audio output failed. Check the selected PulseAudio or PipeWire sink".into())
        } else {
            Ok(())
        }
    }
    fn play(&mut self, cue: &AudioCue) -> Result<()> {
        if self.mute || self.master == 0. || cue.gain == 0. {
            return Ok(());
        }
        if cue.pcm.is_empty() {
            return Err("Audio data unavailable. Relink the event".into());
        }
        self.reap()?;
        if self.children.len() >= 8 {
            return Err("Eight simultaneous audio voices are already active".into());
        }
        let mut cmd = Process::new("/usr/bin/paplay");
        if !self.device.is_empty() {
            cmd.arg(format!("--device={}", self.device));
        }
        let mut child = cmd
            .args([
                "--raw",
                "--format=s16le",
                "--rate=48000",
                "--channels=2",
                "--latency-msec=25",
                "--client-name=Luma Studio",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Install paplay to monitor event audio. {e}"))?;
        let mut pipe = child.stdin.take().ok_or("Audio output missing")?;
        let cue = cue.clone();
        let master = self.master;
        std::thread::spawn(move || {
            for bytes in cue.pcm.chunks(8192) {
                let samples = luma_io::audio::scale(bytes, cue.gain, cue.balance, master);
                if pipe.write_all(&samples).is_err() {
                    break;
                }
            }
        });
        self.children.push(child);
        Ok(())
    }
}
fn crossed(
    c: &Clip,
    mut from: i64,
    mut to: i64,
    wrap: bool,
    start: i64,
    end: i64,
) -> Vec<AudioCue> {
    let mut list = vec![];
    // A stalled UI must never replay an unbounded backlog.
    for _ in 0..8 {
        let first = c.events.partition_point(|e| e.tick <= from);
        let last = c.events.partition_point(|e| e.tick <= to.min(end));
        if first < last {
            list.extend(
                c.events[first..last]
                    .iter()
                    .filter_map(|e| e.audio.clone())
                    .take(8 - list.len()),
            );
        }
        if list.len() == 8 || !wrap || to < end || start >= end {
            break;
        }
        to = start + (to - end);
        from = start - 1;
    }
    list
}
impl State {
    pub fn trigger_audio(&mut self, from: i64, to: i64, wrap: bool, start: i64, end: i64) {
        if !self.audio.mute
            && let Some(c) = self.clip()
        {
            for cue in crossed(c, from, to, wrap, start, end) {
                if let Err(e) = self.audio.play(&cue) {
                    self.status = e;
                    break;
                }
            }
        }
    }
}
pub fn edit(rig: RigId, clip: ClipId, event: Event, replace: bool) -> Vec<Command> {
    vec![if replace {
        Command::ReplaceEvent { rig, clip, event }
    } else {
        Command::AddEvent { rig, clip, event }
    }]
}
fn change(s: &mut State, id: KeyId, update: impl FnOnce(&mut Event)) -> Result<()> {
    let c = s.clip().ok_or("Select a clip")?;
    let mut e = c
        .events
        .iter()
        .find(|e| e.id == id)
        .ok_or("Select an event")?
        .clone();
    update(&mut e);
    s.apply(&edit(s.rig, c.id, e, true))?;
    s.select_keys([id]);
    Ok(())
}
fn value(s: &str) -> Result<f32> {
    s.parse().map_err(|_| "Enter a number".to_string())
}
pub fn panel(panel: &Panel, st: &Shared, s: &State) {
    let Some(c) = s.clip() else { return };
    title(panel, "EVENT AUDIO");
    let active = c
        .events
        .iter()
        .find(|e| s.timing.selection.contains(&e.id))
        .or_else(|| c.events.iter().find(|e| e.tick == s.tick));
    let line = row();
    button(&line, st, "New cue", |s| {
        s.request = Some(Request::ImportAudio(None));
        Ok(())
    });
    crate::timing::toggle(&line, st, "Mute", s.audio.mute, |s| {
        s.audio.stop();
        s.audio.mute = !s.audio.mute;
    });
    button(&line, st, "Stop", |s| {
        s.audio.stop();
        Ok(())
    });
    panel.append(&line);
    field(panel, st, "Master", &s.audio.master.to_string(), |s, v| {
        let gain = value(v)?;
        if !(0.0..=2.).contains(&gain) {
            return Err("Master gain must be in 0 to 2".into());
        }
        s.audio.stop();
        s.audio.master = gain;
        s.refresh();
        Ok(())
    });
    field(panel, st, "Sink", &s.audio.device, |s, v| {
        if v.len() > 256 || v.contains(char::is_control) {
            return Err("Invalid output sink".into());
        }
        s.audio.stop();
        s.audio.device = v.to_owned();
        s.refresh();
        Ok(())
    });
    let around = c
        .events
        .partition_point(|e| e.tick < s.tick)
        .saturating_sub(2);
    for e in c.events.iter().skip(around).take(6) {
        let (id, tick) = (e.id, e.tick);
        let b = button(
            panel,
            st,
            &format!(
                "{}   {:.2}    {}",
                if e.audio.is_some() { "♪" } else { "◇" },
                s.timing.rate.frames(tick),
                e.name.chars().take(14).collect::<String>()
            ),
            move |s| {
                s.seek(tick);
                s.select_keys([id]);
                Ok(())
            },
        );
        if active.is_some_and(|e| e.id == id) {
            b.add_css_class("chosen")
        }
    }
    let Some(event) = active else { return };
    let id = event.id;
    field(panel, st, "Event", &event.name, move |s, v| {
        change(s, id, |e| e.name = v.to_owned())
    });
    let line = row();
    button(&line, st, "Link sound", move |s| {
        s.request = Some(Request::ImportAudio(Some(id)));
        Ok(())
    });
    panel.append(&line);
    let Some(a) = &event.audio else { return };
    let cue = a.clone();
    button(&line, st, "Audition", move |s| s.audio.play(&cue));
    button(&line, st, "Unlink", move |s| {
        change(s, id, |e| e.audio = None)
    });
    panel.append(&text(&format!(
        "{:.3} s   •   Stereo 48 kHz",
        a.frames as f64 / 48000.
    )));
    for (key, balance, current) in [("Gain", false, a.gain), ("Balance", true, a.balance)] {
        field(panel, st, key, &current.to_string(), move |s, v| {
            let f = value(v)?;
            change(s, id, |e| {
                if let Some(a) = e.audio.as_mut() {
                    if balance { a.balance = f } else { a.gain = f }
                }
            })
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing_and_wrap_are_bounded_and_exclude_previous_tick() {
        let mut c = Clip::new("Test", 100);
        for i in [0, 25, 100] {
            let a = luma_io::audio::from_pcm(vec![i as u8, 0, 0, 0]).unwrap();
            c.events.push(Event {
                id: KeyId::new(),
                name: "tick".into(),
                tick: i,
                audio: Some(a),
            });
        }
        let run = |a, b| {
            crossed(&c, a, b, true, 0, 100)
                .iter()
                .map(|c| c.pcm[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(run(-1, 0), [0]);
        assert!(run(25, 25).is_empty());
        assert_eq!(run(20, 25), [25]);
        assert_eq!(run(99, 125), [100, 0, 25]);
        assert_eq!(run(1, 100000).len(), 8);
    }
}
