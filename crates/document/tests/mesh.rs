use luma_core::*;
use luma_document::{
    Command, Document, blank, demo,
    mesh::{self, Brush, Edit, Stroke, WeightOp},
};
use std::collections::{BTreeMap, BTreeSet};

fn art(alpha: impl Fn(u32, u32) -> u8) -> Result<Document> {
    let mut p = blank("Synthetic image");
    let r = &mut p.rigs[0];
    let mut data = vec![];
    for row in 0..12 {
        for col in 0..12 {
            data.extend([col as u8 * 20, row as u8 * 20, 237, alpha(col, row)])
        }
    }
    let image = Asset {
        id: AssetId::new(),
        name: "alpha.png".into(),
        width: 12,
        height: 12,
        pixels: data.into(),
    };
    let slot = SlotId::new();
    let id = AttachmentId::new();
    r.slots.push(Slot {
        dark: [0.; 4],
        id: slot,
        name: "Panel".into(),
        bone: r.bones[0].id,
        attachment: Some(id),
        color: WHITE,
        blend: Blend::Normal,
    });
    r.attachments.push(Attachment {
        id,
        name: "Surface".into(),
        slot,
        transform: Transform {
            scale_x: -1.,
            ..Default::default()
        },
        shape: Shape::Region {
            asset: image.id,
            width: 12.,
            height: 12.,
        },
    });
    p.assets.push(image);
    Document::new(p, 0)
}
fn edit(d: &mut Document, id: AttachmentId, edit: Edit) -> Result<()> {
    let cmd = Command::EditMesh {
        rig: d.project().rigs[0].id,
        attachment: id,
        edit,
    };
    let encoded = serde_json::to_vec(&cmd).unwrap();
    let cmd: Command = serde_json::from_slice(&encoded).unwrap();
    d.apply(d.revision(), &[cmd], false)?;
    Ok(())
}
fn mesh_of(d: &Document, id: AttachmentId) -> (&[Vertex], &[u32]) {
    let a = d.project().rigs[0]
        .attachments
        .iter()
        .find(|a| a.id == id)
        .unwrap();
    let Shape::Mesh {
        vertices, indices, ..
    } = &a.shape
    else {
        panic!()
    };
    (vertices, indices)
}
fn quad() -> Result<(Document, AttachmentId)> {
    let mut d = art(|_, _| 255)?;
    let rig = d.project().rigs[0].id;
    let id = d.project().rigs[0].attachments[0].id;
    d.apply(
        0,
        &[Command::MeshGrid {
            rig,
            attachment: id,
            columns: 1,
            rows: 1,
        }],
        false,
    )?;
    Ok((d, id))
}
fn render(d: &Document) -> Result<image::RgbaImage> {
    let p = d.project();
    let pose = p.rigs[0].sample(None, 0, None)?;
    luma_io::render(
        p,
        &pose,
        luma_io::Camera {
            width: 48,
            height: 48,
            center: [0., 0.],
            zoom: 4.,
        },
    )
}
fn trace(limit: u16) -> Edit {
    Edit::Trace {
        threshold: 1,
        padding: 0,
        tolerance: 0.,
        limit,
    }
}

#[test]
fn trace_matches_concavity_transparent_hole_and_disjoint_art_under_reflection() -> Result<()> {
    let mut d = art(|x, y| {
        if (x < 5 || y < 4) && !(x == 1 && y == 1) || x > 8 && y > 8 {
            173
        } else {
            0
        }
    })?;
    let id = d.project().rigs[0].attachments[0].id;
    let original = render(&d)?;
    assert!(edit(&mut d, id, trace(4)).is_err());
    assert_eq!(d.revision(), 0);
    edit(&mut d, id, trace(20))?;
    assert_eq!(mesh_of(&d, id).0.len(), 10);
    assert_eq!(original, render(&d)?);
    d.undo(1)?;
    assert_eq!(original, render(&d)?);
    assert!(!d.dirty());
    Ok(())
}

#[test]
fn trace_threshold_dilation_and_no_coverage() -> Result<()> {
    let mut d = art(|x, y| if x == 4 && y == 5 { 128 } else { 0 })?;
    let id = d.project().rigs[0].attachments[0].id;
    for (threshold, expected) in [(129, false), (128, true)] {
        let res = edit(
            &mut d,
            id,
            Edit::Trace {
                threshold,
                padding: 2,
                tolerance: 0.2,
                limit: 4,
            },
        );
        assert_eq!(res.is_ok(), expected);
    }
    let (v, _) = mesh_of(&d, id);
    assert_eq!(v[0].uv, [2. / 12., 3. / 12.]);
    assert_eq!(v[2].uv, [7. / 12., 8. / 12.]);
    Ok(())
}

#[test]
fn constrained_concave_polygon_rejects_crossings_and_exterior_diagonals() -> Result<()> {
    let hull = [[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]];
    for reverse in [false, true] {
        let mut points = hull;
        if reverse {
            points.reverse();
        }
        let [a, b] = if reverse { [5, 2] } else { [0, 3] };
        let indices = mesh::triangulate(&points, &[[a, b]])?;
        assert_eq!(indices.len(), 12);
        assert_eq!(
            indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|f| f.contains(&a) && f.contains(&b))
                .count(),
            2
        );
        let mut area = 0.;
        for t in indices.as_chunks::<3>().0 {
            let [[x, y], [u, v], [s, t]] = t.map(|i| points[i as usize]);
            let twice = (u - x) * (t - y) - (v - y) * (s - x);
            assert_eq!(twice < 0., reverse);
            assert!((x + u + s) / 3. <= 2. || (y + v + t) / 3. <= 2.);
            area += twice.abs() / 2.;
        }
        assert_eq!(area, 20.);
    }
    assert!(mesh::triangulate(&hull, &[[2, 4]]).is_err());
    assert!(mesh::triangulate(&hull, &[[0, 3], [1, 5]]).is_err());
    assert!(mesh::triangulate(&hull, &[[0, 3], [3, 0]]).is_err());
    assert!(mesh::triangulate(&[[0., 0.], [3., 3.], [0., 3.], [3., 0.]], &[]).is_err());
    assert!(mesh::triangulate(&[[0., 0.], [1., 1.], [1., 1.]], &[]).is_err());
    Ok(())
}

#[test]
fn edge_flip_face_insert_vertex_removal_and_hull_rebuild_preserve_art() -> Result<()> {
    let (mut d, id) = quad()?;
    let expected = render(&d)?;
    let v = mesh_of(&d, id).0.iter().map(|v| v.id).collect::<Vec<_>>();
    edit(&mut d, id, Edit::Flip { edge: [v[0], v[3]] })?;
    assert_eq!(render(&d)?, expected);
    assert!(edit(&mut d, id, Edit::Flip { edge: [v[0], v[3]] }).is_err());
    let vertex = VertexId::new();
    edit(
        &mut d,
        id,
        Edit::Insert {
            face: [v[0], v[1], v[2]],
            vertex,
        },
    )?;
    assert_eq!(mesh_of(&d, id).0.len(), 5);
    assert_eq!(render(&d)?, expected);
    edit(
        &mut d,
        id,
        Edit::Delete {
            vertex,
            discard_data: false,
        },
    )?;
    assert_eq!(mesh_of(&d, id).0.len(), 4);
    edit(
        &mut d,
        id,
        Edit::Rebuild {
            hull: vec![v[0], v[1], v[3], v[2]],
            constraints: vec![[v[0], v[3]]],
        },
    )?;
    assert_eq!(render(&d)?, expected);
    assert!(
        mesh_of(&d, id)
            .1
            .as_chunks::<3>()
            .0
            .iter()
            .all(|f| f.contains(&0) && f.contains(&3))
    );
    Ok(())
}

#[test]
fn uv_and_bind_edits_are_independent() -> Result<()> {
    let (mut d, id) = quad()?;
    let rig = d.project().rigs[0].id;
    let pose = |d: &Document| {
        d.project().rigs[0]
            .sample(None, 0, None)
            .unwrap()
            .draws
            .remove(0)
    };
    let original = pose(&d);
    let mut a = d.project().rigs[0].attachments[0].clone();
    let Shape::Mesh { vertices, .. } = &mut a.shape else {
        unreachable!()
    };
    vertices[1].uv = [0.8, 0.1];
    d.apply(
        1,
        &[Command::PutAttachment {
            rig,
            attachment: a.clone(),
        }],
        false,
    )?;
    let second = pose(&d);
    assert_eq!(original.vertices, second.vertices);
    assert_ne!(original.uvs, second.uvs);
    let Shape::Mesh { vertices, .. } = &mut a.shape else {
        unreachable!()
    };
    vertices[1].position = [7., 7.];
    d.apply(2, &[Command::PutAttachment { rig, attachment: a }], false)?;
    assert_eq!(pose(&d).uvs, second.uvs);
    assert_ne!(pose(&d).vertices, second.vertices);
    assert_eq!(mesh_of(&d, id).0.len(), 4);
    Ok(())
}

#[test]
fn split_migrates_link_channels_and_weights_with_guarded_delete_and_undo() -> Result<()> {
    let mut d = Document::new(demo(), 0)?;
    let r = &d.project().rigs[0];
    let rig = r.id;
    let clip = r.clips[0].id;
    let id = r.attachments[0].id;
    let asset = d.project().assets[1].id;
    let shared = AttachmentId::new();
    let separate = AttachmentId::new();
    for (n, link) in [shared, separate].into_iter().enumerate() {
        edit(
            &mut d,
            id,
            Edit::Link {
                id: link,
                asset,
                name: format!("Linked {n}"),
                share_deform: n == 0,
                activate: n == 0,
            },
        )?;
    }
    let n = mesh_of(&d, id).0.len();
    for (target, scale) in [(id, 2.), (separate, 4.)] {
        for tick in [0, FRAME] {
            let mut offsets = vec![[0., 0.]; n];
            if tick == FRAME {
                offsets[1] = [scale, 1.];
            }
            d.apply(
                d.revision(),
                &[Command::Key {
                    rig,
                    clip,
                    target: Target::Deform { attachment: target },
                    tick,
                    value: Value::Deform(offsets),
                    curve: Curve::Linear,
                }],
                false,
            )?;
        }
    }
    let before = d.project().clone();
    let old = mesh_of(&d, id).0.to_vec();
    let vertex = VertexId::new();
    edit(
        &mut d,
        id,
        Edit::Split {
            edge: [old[0].id, old[1].id],
            fraction: 0.5,
            vertex,
        },
    )?;
    let (vertices, _) = mesh_of(&d, id);
    let added = &vertices[n];
    assert_eq!(added.id, vertex);
    assert_eq!(added.uv[0], old[1].uv[0] * 0.5);
    for (&bone, value) in &added.weights {
        assert!((value - (old[0].weights[&bone] + old[1].weights[&bone]) / 2.).abs() < 1e-9);
    }
    for (target, scale) in [(id, 2.), (separate, 4.)] {
        let t = d.project().rigs[0].clips[0]
            .tracks
            .iter()
            .find(|t| t.target == Target::Deform { attachment: target })
            .unwrap();
        let Some(Value::Deform(points)) = t.sample(FRAME / 2) else {
            panic!()
        };
        assert_eq!(points[n], [scale / 4., 0.25]);
    }
    let split = d.project().clone();
    let message = edit(
        &mut d,
        id,
        Edit::Delete {
            vertex,
            discard_data: false,
        },
    )
    .unwrap_err();
    assert!(message.contains("2 links, 4 deformation keys"));
    assert_eq!(&split, d.project());
    edit(
        &mut d,
        id,
        Edit::Delete {
            vertex,
            discard_data: true,
        },
    )?;
    assert_eq!(mesh_of(&d, id).0, old);
    d.undo(d.revision())?;
    assert_eq!(&split, d.project());
    d.undo(d.revision())?;
    assert_eq!(&before, d.project());
    let pose = before.rigs[0].sample(Some(clip), FRAME / 2, None)?;
    edit(&mut d, shared, Edit::Detach)?;
    assert_eq!(
        pose,
        d.project().rigs[0].sample(Some(clip), FRAME / 2, None)?
    );
    let ids = mesh_of(&d, shared)
        .0
        .iter()
        .map(|v| v.id)
        .collect::<BTreeSet<_>>();
    assert!(old.iter().all(|v| !ids.contains(&v.id)));
    Ok(())
}

#[test]
fn brush_lock_subtract_replace_smooth_and_atomic_failure() -> Result<()> {
    let [a, b, c] = [BoneId::new(), BoneId::new(), BoneId::new()];
    let locks = BTreeSet::from([a]);
    let mut vertices = vec![
        Vertex {
            id: VertexId::new(),
            position: [0., 0.],
            uv: [0., 0.],
            weights: BTreeMap::from([(a, 0.25), (b, 0.5), (c, 0.25)])
        };
        3
    ];
    let stroke = |mode, bone| mesh::Stroke {
        bone,
        owner: c,
        mode,
        locks: &locks,
        strength: 1.,
        value: 0.2,
        coverage: &[1., 0., 0.],
    };
    let original = vertices.clone();
    assert!(mesh::paint(&mut vertices, &[0, 1, 2], stroke(Brush::Add, a)).is_err());
    assert_eq!(vertices, original);
    mesh::paint(&mut vertices, &[0, 1, 2], stroke(Brush::Subtract, b))?;
    assert_eq!(vertices[0].weights, BTreeMap::from([(a, 0.25), (c, 0.75)]));
    mesh::paint(&mut vertices, &[0, 1, 2], stroke(Brush::Replace, b))?;
    assert_eq!(vertices[0].weights[&b], 0.2);
    mesh::paint(&mut vertices, &[0, 1, 2], stroke(Brush::Smooth, c))?;
    assert_eq!(vertices, original);
    mesh::paint(&mut vertices, &[0, 1, 2], stroke(Brush::Add, b))?;
    assert_eq!(vertices[0].weights[&a], 0.25);
    assert_eq!(vertices[0].weights[&b], 0.75);
    Ok(())
}

#[test]
fn prune_lock_copy_mirror_and_transfer_between_surfaces() -> Result<()> {
    let mut p = demo();
    let r = &mut p.rigs[0];
    let id = r.attachments[0].id;
    let [a, b, c] = [r.bones[0].id, r.bones[1].id, r.bones[2].id];
    let mut other = r.attachments[0].clone();
    other.id = AttachmentId::new();
    other.name = "Seam".into();
    let source = other.id;
    let Shape::Mesh { vertices, .. } = &mut other.shape else {
        unreachable!()
    };
    for v in vertices {
        v.id = VertexId::new();
        v.weights = BTreeMap::from([(b, 1.)]);
    }
    r.attachments.push(other);
    let mut d = Document::new(p, 0)?;
    let v = mesh_of(&d, id).0[0].id;
    let mirrored = mesh_of(&d, id).0[8].id;
    let cmd = |v, op, locked| Edit::Weights {
        vertices: BTreeSet::from([v]),
        locked,
        operation: op,
    };
    let op = |v, op| cmd(v, op, BTreeSet::new());
    edit(
        &mut d,
        id,
        op(
            v,
            WeightOp::Transfer {
                source,
                distance: 0.,
            },
        ),
    )?;
    assert_eq!(mesh_of(&d, id).0[0].weights, BTreeMap::from([(b, 1.)]));
    edit(
        &mut d,
        id,
        op(
            v,
            WeightOp::Set {
                bone: a,
                value: 0.25,
            },
        ),
    )?;
    let locks = BTreeSet::from([a]);
    edit(
        &mut d,
        id,
        cmd(
            v,
            WeightOp::Set {
                bone: c,
                value: 0.015,
            },
            locks.clone(),
        ),
    )?;
    assert_eq!(mesh_of(&d, id).0[0].weights[&a], 0.25);
    edit(
        &mut d,
        id,
        cmd(
            v,
            WeightOp::Prune {
                epsilon: 0.02,
                max: 3,
            },
            locks,
        ),
    )?;
    assert_eq!(
        mesh_of(&d, id).0[0].weights,
        BTreeMap::from([(a, 0.25), (b, 0.75)])
    );
    edit(
        &mut d,
        id,
        op(
            mirrored,
            WeightOp::Mirror {
                first: b,
                second: c,
                distance: 0.001,
            },
        ),
    )?;
    assert_eq!(
        mesh_of(&d, id).0[8].weights,
        BTreeMap::from([(a, 0.25), (c, 0.75)])
    );
    edit(&mut d, id, op(v, WeightOp::Copy { vertex: mirrored }))?;
    assert_eq!(mesh_of(&d, id).0[0].weights, mesh_of(&d, id).0[8].weights);
    edit(
        &mut d,
        id,
        op(
            v,
            WeightOp::Weld {
                source,
                distance: 0.,
            },
        ),
    )?;
    assert_eq!(
        mesh_of(&d, id).0[0].weights,
        BTreeMap::from([(a, 0.125), (b, 0.5), (c, 0.375)])
    );
    assert_eq!(
        mesh_of(&d, id).0[0].weights,
        mesh_of(&d, source).0[0].weights
    );
    Ok(())
}

#[test]
fn nested_alpha_islands_are_rendered_once_and_pivot_changes_preserve_pixels() -> Result<()> {
    let mut d = art(|x, y| {
        if x == 0 || y == 0 || x == 11 || y == 11 || x == 5 && y == 5 {
            128
        } else {
            0
        }
    })?;
    let original = render(&d)?;
    let id = d.project().rigs[0].attachments[0].id;
    edit(&mut d, id, trace(4))?;
    assert_eq!(render(&d)?, original);
    let asset = d.project().assets[0].id;
    let link = AttachmentId::new();
    edit(
        &mut d,
        id,
        Edit::Link {
            id: link,
            asset,
            name: "Link".into(),
            share_deform: true,
            activate: true,
        },
    )?;
    edit(&mut d, id, Edit::Pivot { position: [6., 6.] })?;
    assert_eq!(render(&d)?, original);
    assert_eq!(mesh_of(&d, id).0[1].position, [0., 0.]);
    assert_eq!(d.project().rigs[0].attachments[1].transform.x, -6.);
    Ok(())
}

#[test]
fn bind_edit_rejects_an_inverted_face_atomically() -> Result<()> {
    let (mut d, id) = quad()?;
    let r = &d.project().rigs[0];
    let mut attachment = r.attachments[0].clone();
    let Shape::Mesh { vertices, .. } = &mut attachment.shape else {
        unreachable!()
    };
    vertices[1].position = [-6., -5.];
    let cmd = Command::PutAttachment {
        rig: r.id,
        attachment,
    };
    let e = d.apply(1, &[cmd], false).unwrap_err();
    assert!(e.contains("reverse triangle"), "{e}");
    assert_eq!(d.revision(), 1);
    assert_eq!(mesh_of(&d, id).0[1].position, [6., 6.]);
    Ok(())
}

#[test]
fn full_surface_weld_preserves_off_seam_vertices() -> Result<()> {
    let (mut d, id) = quad()?;
    let rig = d.project().rigs[0].id;
    let mut other = d.project().rigs[0].attachments[0].clone();
    let source = AttachmentId::new();
    other.id = source;
    other.transform.x = 12.;
    other.name = "Neighbor".into();
    let Shape::Mesh { vertices, .. } = &mut other.shape else {
        unreachable!()
    };
    for v in vertices {
        v.id = VertexId::new()
    }
    d.apply(
        d.revision(),
        &[Command::PutAttachment {
            rig,
            attachment: other,
        }],
        false,
    )?;
    edit(
        &mut d,
        id,
        Edit::Weights {
            vertices: BTreeSet::new(),
            locked: BTreeSet::new(),
            operation: WeightOp::Weld {
                source,
                distance: 0.,
            },
        },
    )?;
    // The quad has a reflected X axis.
    assert!(!mesh_of(&d, id).0[0].weights.is_empty());
    assert!(mesh_of(&d, id).0[1].weights.is_empty());
    assert_eq!(
        mesh_of(&d, id).0[0].weights,
        mesh_of(&d, source).0[1].weights
    );
    assert!(mesh_of(&d, source).0[0].weights.is_empty());
    Ok(())
}

#[test]
fn auxiliary_weight_locks_and_smoothing_follow_open_or_closed_adjacency() -> Result<()> {
    let owner = BoneId::new();
    let control = BoneId::new();
    let mut open = Shape::Path {
        points: vec![[0., 0.], [1., 0.], [2., 1.], [3., 0.]],
        weights: Vec::new(),
        closed: false,
    };
    let locked = BTreeSet::from([control]);
    mesh::set_point_weight(&mut open, 3, owner, control, 1., &BTreeSet::new())?;
    let old = open.clone();
    assert!(mesh::set_point_weight(&mut open, 3, owner, control, 0.5, &locked).is_err());
    assert_eq!(old, open);
    let (points, weights) = open.control_points().unwrap();
    let mut hit = Shape::Hit {
        points: points.to_vec(),
        weights: weights.to_vec(),
    };
    for (mut shape, expected) in [(open, 0.), (hit.clone(), 0.5)] {
        mesh::paint_points(
            &mut shape,
            Stroke {
                bone: control,
                owner,
                mode: Brush::Smooth,
                locks: &BTreeSet::new(),
                strength: 1.,
                value: 0.,
                coverage: &[1., 0., 0., 0.],
            },
        )?;
        let result = &shape.control_points().unwrap().1[0];
        assert_eq!(result.get(&control).copied().unwrap_or(0.), expected);
    }
    mesh::paint_points(
        &mut hit,
        Stroke {
            bone: owner,
            owner,
            mode: Brush::Smooth,
            locks: &locked,
            strength: 1.,
            value: 0.,
            coverage: &[1.; 4],
        },
    )?;
    assert_eq!(hit.control_points().unwrap().1[3][&control], 1.);
    Ok(())
}

// Two independent triangles with duplicated endpoints along the diagonal.
// One copy precedes unrelated vertices so compaction must also shift indices.
fn seam() -> Result<(Project, AttachmentId)> {
    let (d, id) = quad()?;
    let mut p = d.project().clone();
    let r = &mut p.rigs[0];
    let a = &mut r.attachments[0];
    let Shape::Mesh {
        vertices,
        indices,
        asset,
    } = &mut a.shape
    else {
        panic!()
    };
    let asset = *asset;
    for v in vertices.iter_mut() {
        v.weights.insert(r.bones[0].id, 1.);
    }
    vertices.push(Vertex {
        id: VertexId::new(),
        ..vertices[3].clone()
    });
    vertices.insert(
        1,
        Vertex {
            id: VertexId::new(),
            ..vertices[0].clone()
        },
    );
    *indices = vec![0, 2, 4, 1, 5, 3];
    let independent = AttachmentId::new();
    let template = a.clone();
    for (link, share_deform) in [(independent, false), (AttachmentId::new(), true)] {
        r.attachments.push(Attachment {
            id: link,
            name: format!("Link {share_deform}"),
            shape: Shape::Linked {
                source: id,
                asset,
                share_deform,
            },
            ..template.clone()
        });
    }
    let mut clip = Clip {
        id: ClipId::new(),
        name: "Seam".into(),
        duration: FRAME,
        events: vec![],
        tracks: vec![],
    };
    for (attachment, scale) in [(id, 1.), (independent, 2.)] {
        clip.tracks.push(Track {
            id: TrackId::new(),
            target: Target::Deform { attachment },
            keys: [0, FRAME]
                .map(|tick| Key {
                    automatic: Default::default(),
                    components: Default::default(),
                    id: KeyId::new(),
                    tick,
                    curve: Curve::Linear,
                    value: Value::Deform(
                        [1., 1., 2., 3., 4., 4.]
                            .map(|n| [if tick == 0 { 0. } else { n * scale }, 0.])
                            .to_vec(),
                    ),
                })
                .to_vec(),
        });
    }
    r.clips.push(clip);
    Ok((p, id))
}

#[test]
fn geometric_weld_compacts_shared_and_independent_keys_and_preserves_pixels() -> Result<()> {
    let (p, id) = seam()?;
    let mut d = Document::new(p.clone(), 0)?;
    let before = render(&d)?;
    let old = mesh_of(&d, id).0.to_vec();
    edit(&mut d, id, Edit::Weld { distance: 0. })?;
    let (vertices, indices) = mesh_of(&d, id);
    assert_eq!(indices, [0, 1, 3, 0, 3, 2]);
    assert_eq!(vertices, [0, 2, 3, 4].map(|i| old[i].clone()));
    assert_eq!(render(&d)?, before);
    for (track, scale) in d.project().rigs[0].clips[0].tracks.iter().zip([1., 2.]) {
        assert_eq!(
            track.sample(FRAME / 2),
            Some(Value::Deform(
                [1., 2., 3., 4.].map(|n| [n * scale / 2., 0.]).to_vec()
            ))
        );
    }
    let after = d.project().clone();
    d.undo(1)?;
    assert_eq!(d.project(), &p);
    d.redo(2)?;
    assert_eq!(d.project(), &after);
    Ok(())
}

#[test]
fn geometric_weld_rejects_seams_with_distinct_data_atomically() -> Result<()> {
    let (original, id) = seam()?;
    for conflict in ["uv", "weights", "owner", "link"] {
        let mut p = original.clone();
        let r = &mut p.rigs[0];
        let Shape::Mesh { vertices, .. } = &mut r.attachments[0].shape else {
            panic!()
        };
        match conflict {
            "uv" => vertices[1].uv[0] = 0.25,
            "weights" => vertices[5].weights.clear(),
            _ => {
                let t = usize::from(conflict == "link");
                let Value::Deform(points) = &mut r.clips[0].tracks[t].keys[1].value else {
                    panic!()
                };
                points[5][0] += 1.;
            }
        }
        let mut d = Document::new(p.clone(), 0)?;
        let err = edit(&mut d, id, Edit::Weld { distance: 0. }).unwrap_err();
        assert!(err.contains("distinct"), "{conflict}: {err}");
        assert_eq!(d.project(), &p);
        assert_eq!(d.revision(), 0);
    }
    Ok(())
}

#[test]
fn geometric_weld_respects_radius_and_rejects_unsafe_topology() -> Result<()> {
    let (mut p, id) = seam()?;
    let Shape::Mesh { vertices, .. } = &mut p.rigs[0].attachments[0].shape else {
        panic!()
    };
    vertices[1].position[0] -= 0.25;
    vertices[5].position[0] += 0.25;
    let mut d = Document::new(p.clone(), 0)?;
    for distance in [-1., 0., 0.249] {
        assert!(edit(&mut d, id, Edit::Weld { distance }).is_err());
        assert_eq!(d.project(), &p);
    }
    edit(&mut d, id, Edit::Weld { distance: 0.25 })?;
    assert_eq!(mesh_of(&d, id).0.len(), 4);
    for reason in ["collapse", "disconnected", "nonmanifold", "invert"] {
        let (mut p, id) = seam()?;
        let Shape::Mesh {
            vertices, indices, ..
        } = &mut p.rigs[0].attachments[0].shape
        else {
            panic!()
        };
        let mut distance = 0.;
        match reason {
            "collapse" => {
                vertices[2].position = [-5.875, 6.];
                vertices[2].uv = vertices[0].uv;
                distance = 0.25;
            }
            "disconnected" => vertices[5].position[0] += 1.,
            "nonmanifold" => indices.extend([1, 2, 5]),
            _ => {
                vertices[0].position = [0., -5.875];
                vertices[1].position = [0., -6.125];
                distance = 0.25;
            }
        }
        let mut d = Document::new(p.clone(), 0)?;
        let err = edit(&mut d, id, Edit::Weld { distance }).unwrap_err();
        assert!(err.contains(reason), "{reason}: {err}");
        assert_eq!(d.project(), &p);
    }
    Ok(())
}

#[test]
fn geometric_weld_checks_keyed_winding_on_independent_links() -> Result<()> {
    let (mut p, id) = seam()?;
    let r = &mut p.rigs[0];
    let Shape::Mesh { vertices, .. } = &mut r.attachments[0].shape else {
        panic!()
    };
    vertices[1].position[1] += 0.25;
    let Value::Deform(points) = &mut r.clips[0].tracks[1].keys[1].value else {
        panic!()
    };
    points[0][1] = -12.125;
    points[1][1] = -12.125;
    let mut d = Document::new(p.clone(), 0)?;
    let err = edit(&mut d, id, Edit::Weld { distance: 0.25 }).unwrap_err();
    assert!(
        err.contains("invert a triangle at deformation key"),
        "{err}"
    );
    assert_eq!(d.project(), &p);
    Ok(())
}

#[test]
fn weld_preserves_component_indices_and_rejects_distinct_curves() -> Result<()> {
    let (mut p, id) = seam()?;
    let k = &mut p.rigs[0].clips[0].tracks[0].keys[0];
    k.components.insert(6, Curve::Step);
    let mut d = Document::new(p.clone(), 0)?;
    edit(&mut d, id, Edit::Weld { distance: 0. })?;
    let t = &d.project().rigs[0].clips[0].tracks[0];
    assert_eq!(t.keys[0].curve_for(4), Curve::Step);
    assert_eq!(t.sample_component(FRAME / 2, 4), Some(0.));
    assert_eq!(t.sample_component(FRAME / 2, 6), Some(2.));
    p.rigs[0].clips[0].tracks[0].keys[0]
        .components
        .insert(2, Curve::Step);
    let mut d = Document::new(p.clone(), 0)?;
    assert!(edit(&mut d, id, Edit::Weld { distance: 0. }).is_err());
    assert_eq!(d.project(), &p);
    Ok(())
}
