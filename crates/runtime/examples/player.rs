//! Load an exported package and advance two game-side actors. No editor or GPU.
use luma_runtime::{core::*, load, load_binary};
use std::{env, path::Path, sync::Arc};

fn main() -> Result<()> {
    let path = env::args_os()
        .nth(1)
        .ok_or("Usage: player BUNDLE_DIRECTORY [CLIP_NAME]")?;
    let path = Path::new(&path);
    let project = load(path)?;
    if load_binary(path)? != project {
        return Err("Runtime variants disagree".into());
    }
    let rig = Arc::new(project.rigs.into_iter().next().ok_or("No rigs")?);
    let clip = match env::args().nth(2) {
        Some(name) => rig
            .clips
            .iter()
            .find(|c| c.name == name)
            .ok_or("Unknown clip name")?,
        None => rig.clips.first().ok_or("No animation clips")?,
    };
    let mut actor = Player::new(Arc::clone(&rig));
    let mut observer = Player::new(Arc::clone(&rig));
    actor.play(0, clip.id, true, 0)?;
    observer.play(0, clip.id, false, 0)?;
    observer.seek(0, clip.duration / 2)?;
    observer.set_skin(rig.skins.first().map(|s| s.id))?;
    let still = observer.pose()?;
    let mut events = 0;
    println!("{} / {} at 60 Hz", rig.name, clip.name);
    for i in 0..120 {
        let pose = actor.pose()?;
        let tick = actor.time(0).ok_or("No track")?;
        if pose != rig.sample(Some(clip.id), tick, None)? {
            return Err("Player diverged from direct sampling".into());
        }
        if i % 30 == 0 {
            let triangles: usize = pose.draws.iter().map(|d| d.indices.len() / 3).sum();
            println!(
                "Frame {i}: {tick} ticks, {} batches, {triangles} triangles",
                pose.draws.len()
            );
        }
        actor.advance(TICKS_PER_SECOND / 60)?;
        for e in actor.drain_events() {
            events += 1;
            println!("Event {} at {} ticks", e.event.name, e.event.tick);
        }
    }
    if observer.pose()? != still {
        return Err("Observer pose changed unexpectedly".into());
    }
    println!(
        "{events} events. JSON, binary, direct sampling and independent instance checks passed."
    );
    Ok(())
}
