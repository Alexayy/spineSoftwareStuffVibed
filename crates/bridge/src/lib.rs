//! Versioned UTF-8 interface shared by Godot, Unity and other native hosts.
//! All editor dependencies stay outside the game process.
use luma_core::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    panic::catch_unwind,
    path::Path,
    ptr, slice,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

mod godot;
const MAX_REQUEST: usize = 1 << 20;
const MAX_REPLY: usize = 64 << 20;
const MAX_ACTORS: usize = 4096;
static NEXT: AtomicU32 = AtomicU32::new(1);
static ACTORS: Mutex<BTreeMap<u32, Arc<Mutex<Actor>>>> = Mutex::new(BTreeMap::new());

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    id: u32,
    #[serde(flatten)]
    op: Op,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Open {
        path: String,
        #[serde(default)]
        rig: String,
    },
    Close,
    Play {
        track: u32,
        clip: String,
        #[serde(default)]
        looping: bool,
        #[serde(default)]
        fade: i64,
        #[serde(default)]
        direction: Direction,
        #[serde(default)]
        delay: Option<i64>,
    },
    Mix {
        track: u32,
        alpha: f64,
        #[serde(default)]
        additive: bool,
    },
    Mask {
        track: u32,
        bones: Option<Vec<String>>,
        #[serde(default)]
        descendants: bool,
    },
    Speed {
        track: u32,
        speed: f64,
    },
    Hold {
        track: u32,
    },
    Resume {
        track: u32,
    },
    Stop {
        track: u32,
        #[serde(default)]
        fade: i64,
    },
    Seek {
        track: u32,
        tick: i64,
    },
    Skins {
        skins: Vec<String>,
    },
    Control {
        bone: String,
        transform: Option<Transform>,
    },
    Target {
        bone: String,
        point: Point,
    },
    Advance {
        ticks: i64,
    },
    ResetPhysics,
}

#[derive(Clone)]
struct Actor {
    player: Player,
    assets: Arc<Vec<Asset>>,
    targets: BTreeMap<BoneId, Point>,
}

fn actor(id: u32) -> Result<Arc<Mutex<Actor>>> {
    ACTORS
        .lock()
        .map_err(|_| "Runtime unavailable")?
        .get(&id)
        .cloned()
        .ok_or("Invalid or closed actor".into())
}

fn resolve<'a, T: Copy + std::fmt::Display>(
    kind: &str,
    name: &str,
    items: impl Iterator<Item = (T, &'a str)>,
) -> Result<T> {
    let mut matches = items.filter(|(id, n)| *n == name || id.to_string() == name);
    let (id, _) = matches
        .next()
        .ok_or_else(|| format!("Unknown {kind} {name:?}"))?;
    if matches.next().is_some() {
        return Err(format!("Ambiguous {kind} {name:?}"));
    }
    Ok(id)
}

impl Actor {
    fn new(mut project: Project, selected: &str) -> Result<Self> {
        let index = if selected.is_empty() {
            0
        } else {
            let rig = resolve(
                "rig",
                selected,
                project.rigs.iter().map(|r| (r.id, r.name.as_str())),
            )?;
            project
                .rigs
                .iter()
                .position(|r| r.id == rig)
                .ok_or("Missing rig")?
        };
        if project.rigs.is_empty() {
            return Err("Empty bundle".into());
        }
        Ok(Self {
            player: Player::new(Arc::new(project.rigs.swap_remove(index))),
            assets: Arc::new(project.assets),
            targets: BTreeMap::new(),
        })
    }
    fn bone(&self, name: &str) -> Result<BoneId> {
        resolve(
            "bone",
            name,
            self.player
                .rig()
                .bones
                .iter()
                .map(|b| (b.id, b.name.as_str())),
        )
    }
    fn apply(&mut self, op: Op) -> Result<()> {
        match op {
            Op::Play {
                track,
                clip,
                looping,
                fade,
                direction,
                delay,
            } => {
                let id = resolve(
                    "clip",
                    &clip,
                    self.player
                        .rig()
                        .clips
                        .iter()
                        .map(|c| (c.id, c.name.as_str())),
                )?;
                let opts = PlayOptions {
                    looping,
                    direction,
                    transition: Some(Transition::linear(fade)),
                    ..Default::default()
                };
                if let Some(delay) = delay {
                    self.player.enqueue_with(track, id, delay, opts)
                } else {
                    self.player.play_with(track, id, opts)
                }
            }
            Op::Mix {
                track,
                alpha,
                additive,
            } => self.player.configure(track, alpha, additive),
            Op::Mask {
                track,
                bones,
                descendants,
            } => {
                let ids = bones
                    .map(|items| {
                        items
                            .iter()
                            .map(|name| self.bone(name))
                            .collect::<Result<Vec<_>>>()
                    })
                    .transpose()?;
                self.player.set_mask(track, ids.as_deref(), descendants)
            }
            Op::Speed { track, speed } => self.player.set_speed(track, speed),
            Op::Hold { track } => self.player.stop(track, StopMode::Hold),
            Op::Resume { track } => self.player.resume(track),
            Op::Stop { track, fade } => self.player.stop(
                track,
                if fade == 0 {
                    StopMode::Clear
                } else {
                    StopMode::Fade(fade)
                },
            ),
            Op::Seek { track, tick } => self.player.seek(track, tick),
            Op::Skins { skins } => {
                let ids = skins
                    .iter()
                    .map(|name| {
                        resolve(
                            "skin",
                            name,
                            self.player
                                .rig()
                                .skins
                                .iter()
                                .map(|s| (s.id, s.name.as_str())),
                        )
                    })
                    .collect::<Result<Vec<_>>>()?;
                self.player.set_skins(&ids)
            }
            Op::Control { bone, transform } => {
                let id = self.bone(&bone)?;
                self.targets.remove(&id);
                if let Some(t) = transform {
                    self.player.set_control(id, t)
                } else {
                    self.player.clear_control(id);
                    Ok(())
                }
            }
            Op::Target { bone, point } => {
                let id = self.bone(&bone)?;
                self.targets.insert(id, point);
                if self.targets.len() > 64 {
                    return Err("Too many procedural targets".into());
                }
                Ok(())
            }
            Op::Advance { ticks } => self.player.advance(ticks),
            Op::ResetPhysics => self.player.reset_physics(),
            _ => Err("Invalid actor operation".into()),
        }
    }

    fn frame(&mut self, id: u32, first: bool) -> Result<Vec<u8>> {
        // Convert persistent rig-space goals at the *current* parent pose.
        // Re-evaluating after a parent goal also handles nested controllers.
        if !self.targets.is_empty() {
            let order: Vec<_> = self
                .player
                .rig()
                .ordered()?
                .into_iter()
                .filter(|b| self.targets.contains_key(&b.id))
                .map(|b| (b.id, b.parent))
                .collect();
            // Discard coordinates derived at the previous clock before
            // evaluating parents at this clock, especially after a seek.
            for &(bone, _) in &order {
                self.player.clear_control(bone);
            }
            for (bone, parent) in order {
                let mut p = self.targets[&bone];
                if let Some(parent) = parent {
                    p = self.player.pose()?.world[&parent].inverse()?.point(p);
                }
                self.player.set_position_control(bone, p)?;
            }
        }
        let mut pose = self.player.pose()?;
        let mut budget = 64_000_000;
        for d in &mut pose.draws {
            luma_runtime::clipping::bake(d, &mut budget)?;
        }
        pose.draws.retain(|d| !d.indices.is_empty());
        let notices = self.player.drain_notifications();
        let p = &self.player;
        let r = p.rig();
        let hits: BTreeMap<_, _> = r
            .attachments
            .iter()
            .filter(|a| matches!(a.shape, Shape::Hit { .. }))
            .filter_map(|a| pose.auxiliary.get(&a.id).map(|points| (a.id, points)))
            .collect();
        let tracks=p.active_tracks().map(|track|json!({"track":track,"clip":p.current(track),"tick":p.time(track),"queued":p.queue_len(track)})).collect::<Vec<_>>();
        let mut meta = json!({"id":id,"tracks":tracks,"notifications":notices});
        if first {
            meta["bundle"] = json!({"protocol":1,"runtime_version":env!("CARGO_PKG_VERSION"),"rig":r.id,"ticks_per_second":TICKS_PER_SECOND,"assets":*self.assets,
                "bones":r.bones.iter().map(|b| &b.name).collect::<Vec<_>>(),
                "clips":r.clips.iter().map(|c|json!({"id":c.id,"name":c.name,"duration":c.duration})).collect::<Vec<_>>(),
                "skins":r.skins.iter().map(|s|json!({"id":s.id,"name":s.name})).collect::<Vec<_>>()});
        }
        #[derive(Serialize)]
        struct Frame<'a> {
            #[serde(flatten)]
            meta: serde_json::Value,
            transforms: Vec<[f64; 6]>,
            inactive: Vec<usize>,
            hits: BTreeMap<AttachmentId, &'a Vec<Point>>,
            draws: Vec<Draw>,
        }
        encode(&Frame {
            meta,
            hits,
            draws: pose.draws,
            transforms: r
                .bones
                .iter()
                .map(|b| {
                    let m = pose.world[&b.id];
                    [m.a, m.b, m.c, m.d, m.x, m.y]
                })
                .collect(),
            inactive: r
                .bones
                .iter()
                .enumerate()
                .filter_map(|(i, b)| pose.inactive_bones.contains(&b.id).then_some(i))
                .collect(),
        })
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    struct Writer(Vec<u8>);
    impl std::io::Write for Writer {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.0.len() + b.len() > MAX_REPLY {
                return Err(std::io::Error::other("Frame exceeds 64 MiB"));
            }
            self.0.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut w = Writer(vec![]);
    serde_json::to_writer(&mut w, value).map_err(|e| e.to_string())?;
    Ok(w.0)
}

fn execute(input: &[u8]) -> Result<Vec<u8>> {
    if input.len() > MAX_REQUEST {
        return Err("Request exceeds 1 MiB".into());
    }
    let Request { id, op } = serde_json::from_slice(input).map_err(|e| e.to_string())?;
    match op {
        Op::Open { path, rig } => {
            if id != 0 {
                return Err("Open expects no actor".into());
            }
            let mut state = Actor::new(luma_runtime::load_binary(Path::new(&path))?, &rig)?;
            let id = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| "Actor handle space exhausted")?;
            let frame = state.frame(id, true)?;
            let mut registry = ACTORS.lock().map_err(|_| "Runtime unavailable")?;
            if registry.len() >= MAX_ACTORS {
                return Err("Too many live actors".into());
            }
            registry.insert(id, Arc::new(Mutex::new(state)));
            Ok(frame)
        }
        Op::Close => {
            ACTORS
                .lock()
                .map_err(|_| "Runtime unavailable")?
                .remove(&id)
                .ok_or("Invalid or closed actor")?;
            Ok(b"{}".to_vec())
        }
        _ => {
            let handle = actor(id)?;
            let mut original = handle.lock().map_err(|_| "Actor unavailable")?;
            let mut next = original.clone();
            next.apply(op)?;
            let frame = next.frame(id, false)?;
            *original = next;
            Ok(frame)
        }
    }
}

fn request(input: &[u8]) -> Vec<u8> {
    match catch_unwind(|| execute(input)) {
        Ok(Ok(buf)) => buf,
        Ok(Err(error)) => json!({"error":error}).to_string().into_bytes(),
        Err(_) => br#"{"error":"Runtime panic"}"#.to_vec(),
    }
}

/// # Safety
/// Input must point to len readable bytes. Pass the returned NUL-terminated
/// UTF-8 string once to luma_free_v1. No engine object is borrowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn luma_request_v1(input: *const u8, len: usize) -> *mut std::ffi::c_char {
    if input.is_null() || len > MAX_REQUEST {
        return ptr::null_mut();
    }
    let reply = request(unsafe { slice::from_raw_parts(input, len) });
    std::ffi::CString::new(reply).map_or(ptr::null_mut(), std::ffi::CString::into_raw)
}

/// # Safety
/// Pass null or a live string obtained from luma_request_v1. Do not modify it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn luma_free_v1(value: *mut std::ffi::c_char) {
    if !value.is_null() {
        drop(unsafe { std::ffi::CString::from_raw(value) });
    }
}

/// # Safety
/// Output must be writable for exactly len bytes, in RGBA8 row order, top first.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn luma_rgba_v1(id: u32, index: u32, output: *mut u8, len: usize) -> u8 {
    catch_unwind(|| {
        let Ok(handle) = actor(id) else { return 0 };
        let Ok(state) = handle.lock() else { return 0 };
        let Some(asset) = state.assets.get(index as usize) else {
            return 0;
        };
        if output.is_null() || asset.pixels.len() != len {
            return 0;
        }
        unsafe { ptr::copy_nonoverlapping(asset.pixels.as_ptr(), output, len) };
        1
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    fn fixture() -> u32 {
        let project: Project = serde_json::from_value(json!({
            "id": ProjectId::new(), "name": "Control test", "assets": [],
            "rigs":[{"id": RigId::new(), "name":"Actor",
              "bones":[{"id":BoneId::new(),"name":"Root","length":12}],
              "clips":[Clip::new("Ångström",TICKS_PER_SECOND)]}]
        }))
        .unwrap();
        register(project)
    }

    fn register(project: Project) -> u32 {
        let state = Actor::new(project, "Actor").unwrap();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        ACTORS
            .lock()
            .unwrap()
            .insert(id, Arc::new(Mutex::new(state)));
        id
    }

    fn invoke(value: serde_json::Value) -> serde_json::Value {
        let input = serde_json::to_vec(&value).unwrap();
        unsafe {
            let response = luma_request_v1(input.as_ptr(), input.len());
            assert!(!response.is_null());
            let result = serde_json::from_slice(CStr::from_ptr(response).to_bytes());
            luma_free_v1(response);
            result.unwrap()
        }
    }

    #[test]
    fn pinning_an_animated_bone_keeps_its_basis_as_the_parent_moves() -> Result<()> {
        let root = BoneId::new();
        let arm = BoneId::new();
        let mut clip = Clip::new("Walk", TICKS_PER_SECOND);
        for (bone, channel, end) in [
            (root, Channel::Rotation, 45.),
            (root, Channel::X, 18.),
            (arm, Channel::Rotation, 90.),
            (arm, Channel::ScaleX, 1.5),
            (arm, Channel::ScaleY, 0.5),
            (arm, Channel::ShearX, 10.),
            (arm, Channel::ShearY, -15.),
        ] {
            clip.tracks.push(Track {
                id: TrackId::new(),
                target: Target::Bone { bone, channel },
                keys: [(0, channel.identity()), (TICKS_PER_SECOND, end)]
                    .into_iter()
                    .map(|(tick, value)| Key {
                        id: KeyId::new(),
                        tick,
                        value: Value::Scalar(value),
                        curve: Curve::Linear,
                        automatic: Default::default(),
                        components: Default::default(),
                    })
                    .collect(),
            });
        }
        // A partial solver mix detects accidentally feeding already-constrained
        // rotation back into the next evaluation as a fresh local override.
        let constraint = Constraint {
            id: ConstraintId::new(),
            name: "Drive".into(),
            mix: 0.25,
            solver: Solver::Copy {
                bone: arm,
                target: root,
                channel: Channel::Rotation,
                offset: 30.,
            },
        };
        let project: Project = serde_json::from_value(json!({
            "id":ProjectId::new(),"name":"Test","assets":[],
            "rigs":[{"id":RigId::new(),"name":"Actor",
                "bones":[{"id":root,"name":"Root","length":12},
                         {"id":arm,"name":"Arm","length":8,"parent":root,"rest":{"x":12}}],
                "constraints":[constraint],"clips":[clip]}]
        }))
        .unwrap();
        project.validate()?;
        let id = register(project);
        let matrix = |op| -> [f64; 6] {
            let reply = invoke(op);
            serde_json::from_value(reply["transforms"][1].clone())
                .unwrap_or_else(|_| panic!("Missing arm matrix in {reply}"))
        };
        matrix(json!({"op":"play","id":id,"track":0,"clip":"Walk"}));
        let before = matrix(json!({"op":"advance","id":id,"ticks":45000}));
        let goal = [before[4], before[5]];
        let pinned = matrix(json!({"op":"target","id":id,"bone":"Arm","point":goal}));
        for (x, y) in pinned.into_iter().zip(before) {
            assert!((x - y).abs() < 1e-9);
        }
        let later = matrix(json!({"op":"advance","id":id,"ticks":30000}));
        let free = matrix(json!({"op":"control","id":id,"bone":"Arm"}));
        assert_ne!(later[..4], before[..4]);
        assert_eq!(later[..4], free[..4]);
        assert_ne!(later[4..], free[4..]);
        for (x, y) in later[4..].iter().zip(goal) {
            assert!((x - y).abs() < 1e-9);
        }
        invoke(json!({"op":"close","id":id}));
        Ok(())
    }

    #[test]
    fn transactions_handles_and_utf8() {
        let id = fixture();
        let start = invoke(json!({"op":"play","id":id,"clip":"Ångström","track":2}));
        assert_eq!(start["notifications"][0]["kind"]["type"], "started");
        let key = invoke(json!({"op":"target","id":id,"bone":"Root","point":[14,-6]}));
        assert_eq!(key["transforms"][0][4], 14.);
        for bad in [
            json!({"op":"advance","id":id,"ticks":-4}),
            json!({"op":"seek","id":id,"track":2,"tick":800000}),
            json!({"op":"control","id":id,"bone":"Root","transform":{"x":1e38}}),
            json!({"op":"target","id":id,"bone":"Root","point":[1,2],"typo":11}),
        ] {
            let result = invoke(bad.clone());
            assert!(result["error"].is_string(), "{bad} returned {result}");
        }
        let next = invoke(json!({"op":"advance","id":id,"ticks":103}));
        assert_eq!(next["tracks"][0]["tick"], 103);
        assert_eq!(next["transforms"][0][4], 14.);
        assert_eq!(next["notifications"], json!([]));
        assert_eq!(invoke(json!({"op":"close","id":id})), json!({}));
        assert!(invoke(json!({"op":"advance","id":id,"ticks":1}))["error"].is_string());
    }

    #[test]
    fn concurrent_updates_have_no_lost_ticks() {
        let id = fixture();
        invoke(json!({"op":"play","id":id,"clip":"Ångström","track":0}));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        let result = invoke(json!({"op":"advance","id":id,"ticks":7}));
                        assert_eq!(result["id"], id);
                    }
                });
            }
        });
        let frame = invoke(json!({"op":"advance","id":id,"ticks":0}));
        assert_eq!(frame["tracks"][0]["tick"], 560);
        invoke(json!({"op":"close","id":id}));
    }

    #[test]
    fn malformed_inputs_and_bad_texture_requests_fail_closed() {
        let id = fixture();
        let mut scratch = [42_u8; 4];
        unsafe {
            assert!(luma_request_v1(ptr::null(), 1).is_null());
            assert_eq!(luma_rgba_v1(id, 12, scratch.as_mut_ptr(), 4), 0);
            luma_free_v1(ptr::null_mut());
        }
        assert_eq!(scratch, [42; 4]);
        assert!(
            std::str::from_utf8(&request(&[0xff]))
                .unwrap()
                .contains("error")
        );
        assert!(
            std::str::from_utf8(&request(&vec![0; MAX_REQUEST + 1]))
                .unwrap()
                .contains("error")
        );
        invoke(json!({"op":"close","id":id}));
    }
}
