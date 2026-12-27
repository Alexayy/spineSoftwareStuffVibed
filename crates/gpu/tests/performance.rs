//! Local wall-clock baselines. These are not device timestamp queries, and
//! software Vulkan numbers do not predict hardware rendering performance.
#![cfg(not(debug_assertions))]
use luma_core::*;
use luma_document::demo;
use luma_gpu::Renderer;
use luma_io::{Camera, render};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

fn rss() -> Option<u64> {
    let data = std::fs::read_to_string("/proc/self/status").ok()?;
    data.lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}
fn measure(p: &Project, mut gpu: Option<&mut Renderer>) -> Result<()> {
    let r = &p.rigs[0];
    let clip = r.clips.iter().find(|c| c.name == "Walk").unwrap();
    for (width, height) in [(848, 480), (1280, 720)] {
        let cam = Camera::fit(&r.sample(Some(clip.id), 0, None)?, width, height);
        let mut times = Vec::with_capacity(120);
        for i in 0..130 {
            let start = Instant::now();
            let tick = (i * 2000) % clip.duration;
            let pose = r.sample(Some(clip.id), tick, None)?;
            let out = if let Some(g) = gpu.as_mut() {
                g.render(p, &pose, cam)?
            } else {
                render(p, &pose, cam)?.into_raw()
            };
            assert_eq!(black_box(out.len()), (width * height * 4) as usize);
            drop(black_box(out));
            if i >= 10 {
                times.push(start.elapsed());
            }
        }
        times.sort();
        let over = times
            .iter()
            .filter(|&&d| d > Duration::from_secs_f64(1. / 60.))
            .count();
        eprintln!(
            "{} {}x{} median {} us, p95 {} us, over 16.67ms {}/120, process RSS {:?} KiB",
            if gpu.is_some() { "Vulkan" } else { "CPU" },
            width,
            height,
            times[59].as_micros(),
            times[113].as_micros(),
            over,
            rss()
        );
    }
    Ok(())
}

#[test]
#[ignore = "manual release benchmark with Vulkan adapter"]
fn benchmark_viewport() -> Result<()> {
    let p = demo();
    measure(&p, None)?;
    let mut gpu = Renderer::new(true)?;
    eprintln!("Testing {}", gpu.name);
    measure(&p, Some(&mut gpu))
}
