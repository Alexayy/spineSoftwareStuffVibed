//! Graph coordinates in logical pixels. Freeze the range during a drag so
//! fitting the curve never moves the point underneath the pointer.
use crate::model::Scene;
use luma_core::*;
use luma_document::{Command, timeline::Edit};

#[derive(Clone, Copy)]
pub struct Graph {
    pub channel: Channel,
    pub width: f64,
    pub height: f64,
    duration: i64,
    low: f64,
    high: f64,
}
#[derive(Clone, Copy)]
pub enum Hit {
    Insert,
    Key(KeyId, i64, f64),
    Control(KeyId, Point, Point, Curve, bool),
}
impl Graph {
    pub fn new(scene: &Scene, channel: Channel, width: i32, height: i32) -> Self {
        let mut graph = Self {
            channel,
            width: width as f64,
            height: height as f64,
            duration: scene.duration().max(1),
            low: channel.identity(),
            high: channel.identity(),
        };
        if let Some(t) = graph.track(scene) {
            for key in &t.keys {
                if let Value::Scalar(v) = key.value {
                    graph.low = graph.low.min(v);
                    graph.high = graph.high.max(v);
                }
            }
            for (_, p) in graph.handles(scene).iter() {
                graph.low = graph.low.min(p[1]);
                graph.high = graph.high.max(p[1]);
            }
        }
        let pad = ((graph.high - graph.low) * 0.18).max(if channel.is_scale() { 0.25 } else { 5. });
        graph.low -= pad;
        graph.high += pad;
        graph
    }
    pub fn track<'a>(&self, s: &'a Scene) -> Option<&'a Track> {
        s.clip()?.tracks.iter().find(|t| {
            t.target
                == Target::Bone {
                    bone: s.bone().id,
                    channel: self.channel,
                }
        })
    }
    pub fn point(&self, [tick, value]: Point) -> Point {
        [
            tick * self.width / self.duration as f64,
            (self.high - value) / (self.high - self.low) * self.height,
        ]
    }
    pub fn coords(&self, [x, y]: Point) -> (i64, f64) {
        (
            ((x / self.width).clamp(0., 1.) * self.duration as f64).round() as i64,
            self.high - (y / self.height).clamp(0., 1.) * (self.high - self.low),
        )
    }
    pub fn handles(&self, s: &Scene) -> Vec<(Hit, Point)> {
        let Some(t) = self.track(s) else {
            return vec![];
        };
        let i = t.keys.partition_point(|k| k.tick <= s.tick).max(1);
        let Some([a, b]) = t.keys.get(i - 1..=i) else {
            return vec![];
        };
        let (Value::Scalar(v), Value::Scalar(w), Curve::Bezier { outgoing, incoming }) =
            (&a.value, &b.value, a.curve)
        else {
            return vec![];
        };
        if v == w {
            return vec![];
        }
        let start = [a.tick as f64, *v];
        let span = [(b.tick - a.tick) as f64, w - v];
        [(true, outgoing), (false, incoming)]
            .map(|(first, uv)| {
                (
                    Hit::Control(a.id, start, span, a.curve, first),
                    [start[0] + span[0] * uv[0], start[1] + span[1] * uv[1]],
                )
            })
            .to_vec()
    }
    pub fn hit(&self, s: &Scene, [x, y]: Point) -> Hit {
        let distance = |p: Point| {
            let [u, v] = self.point(p);
            (x - u).hypot(y - v)
        };
        let mut nearest = (9., Hit::Insert);
        if let Some(track) = self.track(s) {
            for k in &track.keys {
                if let Value::Scalar(v) = k.value {
                    let d = distance([k.tick as f64, v]);
                    if d < nearest.0 {
                        nearest = (d, Hit::Key(k.id, k.tick, v))
                    }
                }
            }
        }
        for (hit, p) in self.handles(s) {
            let d = distance(p);
            if d < nearest.0 {
                nearest = (d, hit)
            }
        }
        nearest.1
    }
    pub fn commit(&self, s: &mut Scene, hit: Hit, point: Point) -> Result<()> {
        let rig = s.rig().id;
        let clip = s.clip.ok_or("Create a clip before editing its graph")?;
        let (tick, value) = self.coords(point);
        let edit = |id, edit| Command::EditTimeline {
            rig,
            clip,
            keys: vec![id],
            edit,
        };
        match hit {
            Hit::Insert
                if self
                    .track(s)
                    .is_some_and(|t| t.keys.binary_search_by_key(&tick, |k| k.tick).is_ok()) =>
            {
                return Err("A key exists at this time. Drag it or enter a precise value".into());
            }
            Hit::Insert => s.apply(&[Command::SetKey {
                rig,
                clip,
                bone: s.bone().id,
                channel: self.channel,
                tick,
                value,
                curve: s.curve,
            }])?,
            Hit::Key(key, old, v) => {
                let mut ops = vec![];
                if tick != old {
                    ops.push(Command::MoveKeys {
                        rig,
                        clip,
                        keys: vec![key],
                        delta: tick - old,
                        copy: false,
                    })
                }
                if value != v {
                    ops.push(edit(
                        key,
                        Edit::Adjust {
                            multiply: 1.,
                            add: value - v,
                        },
                    ))
                }
                if !ops.is_empty() {
                    s.apply(&ops)?
                }
            }
            Hit::Control(id, start, span, mut curve, first) => {
                let uv = [
                    ((tick as f64 - start[0]) / span[0]).clamp(0., 1.),
                    ((value - start[1]) / span[1]).clamp(-8., 8.),
                ];
                if let Curve::Bezier { outgoing, incoming } = &mut curve {
                    if first {
                        *outgoing = [uv[0].min(incoming[0]), uv[1]]
                    } else {
                        *incoming = [uv[0].max(outgoing[0]), uv[1]]
                    }
                }
                return s.apply(&[edit(id, Edit::Curve { curve })]);
            }
        }
        s.tick = tick;
        Ok(())
    }
    pub fn interpolate(&self, s: &mut Scene, smooth: bool) -> Result<()> {
        let t = self.track(s).ok_or("Choose a keyed component")?;
        let mut keys = vec![];
        let edit = if smooth {
            keys.extend(t.keys.iter().map(|k| k.id));
            Edit::Smooth
        } else {
            keys.push(
                t.keys
                    .iter()
                    .rev()
                    .find(|k| k.tick <= s.tick)
                    .ok_or("Move the playhead to the first key")?
                    .id,
            );
            Edit::Curve { curve: s.curve }
        };
        s.apply(&[Command::EditTimeline {
            rig: s.rig().id,
            clip: s.clip.ok_or("Select a clip")?,
            keys,
            edit,
        }])
    }
}
#[test]
fn graph_handles_retime_collision_and_undo() {
    let mut s = Scene::new(None, true).unwrap();
    s.new_clip(None).unwrap();
    let channel = Channel::Rotation;
    let graph = Graph::new(&s, channel, 500, 210);
    graph
        .commit(&mut s, Hit::Insert, graph.point([0., 1.]))
        .unwrap();
    assert!(
        graph
            .commit(&mut s, Hit::Insert, graph.point([0., -1.]))
            .is_err()
    );
    let end = [s.duration() as f64, 4.];
    graph.commit(&mut s, Hit::Insert, graph.point(end)).unwrap();
    s.tick = 0;
    s.curve = Curve::Bezier {
        outgoing: [0.3, 0.],
        incoming: [0.7, 1.],
    };
    graph.interpolate(&mut s, false).unwrap();
    let h = graph.handles(&s)[0];
    let p = graph.point(h.1);
    let hit = graph.hit(&s, p);
    assert!(matches!(hit, Hit::Control(..)));
    graph.commit(&mut s, hit, [p[0], p[1] - 16.]).unwrap();
    assert_ne!(graph.track(&s).unwrap().keys[0].curve, s.curve);
    let key = graph.hit(&s, graph.point(end));
    let rev = s.doc.revision();
    assert!(graph.commit(&mut s, key, graph.point([0., 2.])).is_err());
    assert_eq!(s.doc.revision(), rev);
    graph
        .commit(&mut s, key, graph.point([end[0] / 2., 2.]))
        .unwrap();
    assert_eq!(s.tick, s.duration() / 2);
    assert!((s.value(channel) - 2.).abs() < 1e-6);
    s.history(false).unwrap();
    assert_eq!(graph.track(&s).unwrap().keys[1].tick, s.duration());
}
