//! Deliberately measures CPU pose evaluation only, excluding validation, asset
//! loading, GPU upload, rasterization and presentation.
use super::*;
use std::{hint::black_box, time::Instant};

fn stress_fixture(rows: usize) -> Rig {
    let mut r = rig();
    for i in 3..64 {
        r.bones
            .push(bone(&format!("link {i}"), Some(r.bones[i - 1].id), 1.));
    }
    let mut c = Clip::new("stress", 1024 * FRAME);
    for b in &r.bones {
        let keys = (0..1024)
            .map(|i| key(i * FRAME, Value::Scalar((i as f64 * 0.1).sin())))
            .collect();
        c.tracks.push(track(
            Target::Bone {
                bone: b.id,
                channel: Channel::Rotation,
            },
            keys,
        ));
    }
    r.clips.push(c);
    let image = asset();
    let cloth = slot("cloth", r.bones[0].id);
    let mut vertices = vec![];
    let mut indices = vec![];
    for y in 0..rows {
        let id = 62 * y / rows;
        let weights = BTreeMap::from([(r.bones[id].id, 0.6), (r.bones[id + 1].id, 0.4)]);
        for x in 0..10 {
            vertices.push(Vertex {
                id: VertexId::new(),
                position: [x as f64, y as f64],
                uv: [x as f64 / 9., y as f64 / (rows - 1) as f64],
                weights: weights.clone(),
            });
            if x < 9 && y + 1 < rows {
                let i = (10 * y + x) as u32;
                indices.extend([i, i + 1, i + 10, i + 10, i + 1, i + 11]);
            }
        }
    }
    r.attachments.push(attachment(
        &cloth,
        Shape::Mesh {
            asset: image.id,
            vertices,
            indices,
        },
    ));
    r.slots.push(cloth);
    r.validate(&[image]).unwrap();
    r
}

#[test]
#[ignore = "manual release benchmark"]
fn benchmark_player() {
    for rows in [10, 100, 1000] {
        let r = Arc::new(stress_fixture(rows));
        for count in [1, 10, 50] {
            let mut instances = (0..count)
                .map(|i| {
                    let mut player = Player::new(r.clone());
                    player.play(0, r.clips[0].id, true, 0).unwrap();
                    player.seek(0, 1000 * i).unwrap();
                    player
                })
                .collect::<Vec<_>>();
            let mut timing = vec![];
            for i in 0..105 {
                let start = Instant::now();
                for p in &mut instances {
                    p.advance(TICKS_PER_SECOND / 60).unwrap();
                    black_box(p.pose().unwrap());
                }
                let elapsed = start.elapsed().as_micros();
                if i >= 5 {
                    timing.push(elapsed);
                }
            }
            timing.sort_unstable();
            println!(
                "Vertices {:5}, actors {count:2}, p50 {:6} us, p95 {:6} us",
                rows * 10,
                timing[49],
                timing[94]
            );
        }
    }
}
