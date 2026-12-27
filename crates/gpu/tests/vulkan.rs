use luma_core::*;
use luma_document::demo;
use luma_gpu::Renderer;
use luma_io::{Camera, render};

#[test]
#[ignore = "requires a Vulkan 1.1+ adapter, including Mesa lavapipe"]
fn tiled_renderer_matches_reference() -> Result<()> {
    let mut gpu = Renderer::new(true)?;
    eprintln!("Vulkan adapter {}", gpu.name);
    let mut p = demo();
    let mut changed = 0usize;
    let mut pixels = 0usize;
    for (i, c) in p.rigs[0].clips.iter().enumerate() {
        let pose = p.rigs[0].sample(Some(c.id), c.duration / 3, None)?;
        let cam = Camera::fit(&pose, 480 + i as u32, 370);
        let expected = render(&p, &pose, cam)?.into_raw();
        let actual = gpu.render(&p, &pose, cam)?;
        assert_eq!(actual.len(), expected.len());
        let mismatch = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a.iter().zip(*b).any(|(&x, &y)| x.abs_diff(y) > 1))
            .count();
        // f32 interpolation can land on the neighboring texel at a texel boundary.
        assert!(mismatch < 32, "{} mismatches for {}", mismatch, c.name);
        changed += mismatch;
        pixels += expected.len() / 4;
    }
    eprintln!("Pixels with any channel differing by more than one unit: {changed}/{pixels}");
    let mut pose = p.rigs[0].sample(None, 0, None)?;
    pose.draws.truncate(1);
    let draw = &mut pose.draws[0];
    draw.vertices = vec![[-16., -16.], [16., -16.], [16., 16.], [-16., 16.]];
    draw.uvs = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    draw.indices = vec![0, 1, 2, 0, 2, 3];
    let asset = draw.asset;
    let cam = Camera {
        width: 39,
        height: 39,
        zoom: 1.,
        center: [0., 0.],
    };
    let base = draw.clone();
    for blend in [Blend::Normal, Blend::Add, Blend::Multiply, Blend::Screen] {
        let mut top = base.clone();
        top.blend = blend;
        top.dark = [0.8, 0.4, 0.3, 0.7];
        top.color = [0.2, 0.4, 0.6, 0.8];
        top.indices.reverse();
        top.clips = vec![
            vec![[-22., -10.], [0., 1.], [22., -10.], [22., 12.], [-22., 12.]],
            vec![[-11., -11.], [12., -11.], [12., 12.], [-11., 12.]],
        ];
        pose.draws = vec![base.clone(), top];
        for rgba in [[81, 172, 98, 113], [204, 62, 30, 245]] {
            let a = p.assets.iter_mut().find(|a| a.id == asset).unwrap();
            a.pixels = std::sync::Arc::new(rgba.repeat((a.width * a.height) as usize));
            let expected = render(&p, &pose, cam)?.into_raw();
            let actual = gpu.render(&p, &pose, cam)?;
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(&x, y)| x.abs_diff(y) <= 1)
            );
        }
    }
    assert!(gpu.render(&p, &pose, Camera { width: 0, ..cam }).is_err());
    assert!(
        gpu.render(
            &p,
            &pose,
            Camera {
                center: [f64::NAN, 0.],
                ..cam
            }
        )
        .is_err()
    );
    assert_eq!(gpu.render(&p, &Pose::default(), cam)?, vec![0; 39 * 39 * 4]);
    Ok(())
}
