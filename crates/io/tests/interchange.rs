//! Fictitious geometry and motion assembled solely for the conversion tests.
//! No fixtures, binaries or exported characters from a commercial product.
use luma_core::*;
use luma_io::{Conversion, import_skeleton_bytes};
use serde_json::{Value as Json, json};

fn fixture() -> Json {
    json!({
        "skeleton":{"spine":"3.8.24","images":"../../must_not_be_used","fps":24},
        "bones":[{"name":"anchor"},{"name":"hinge","parent":"anchor","x":2.0,"length":4}],
        "slots":[{"name":"plate","bone":"hinge","attachment":"badge"}],
        "skins":[
            {"name":"Other","attachments":{"plate":{"badge":{"path":"sky","width":3,"height":4}}}},
            {"name":"default","attachments":{"plate":{"badge":{"path":"red","width":2,"height":4}}}}
        ],
        "events":{"click":{}},
        "animations":{"Lift":{
            "bones":{"hinge":{
                "translate":[{"time":0,"x":0,"y":-1},{"time":1,"x":6,"y":1}],
                "rotate":[{"angle":30,"curve":"stepped"},{"time":1,"angle":-20}],
                "scale":[{"x":1,"curve":0.2,"c2":0,"c3":0.8,"c4":1},{"time":1,"x":3}]
            }},
            "slots":{"plate":{"color":[{"color":"FFFFFFFF"},{"time":1,"color":"00FFFFFF"}],
            "attachment":[{"time":0.8,"name":null}]}},
            "events":[{"name":"click","time":0.25}]
        }}
    })
}
fn read(input: &Json) -> Result<Conversion> {
    import_skeleton_bytes(&serde_json::to_vec(input).unwrap(), "Test", |key| {
        if !matches!(key, "red" | "sky") {
            return Err("Missing test art".into());
        }
        Ok(Asset {
            id: AssetId::new(),
            width: 2,
            height: 4,
            name: format!("{key}.png"),
            pixels: [255, 0, 0, 255].repeat(8).into(),
        })
    })
}

#[test]
fn documented_3824_subset_preserves_local_offsets_switches_and_curves() -> Result<()> {
    let c = read(&fixture())?;
    assert_eq!(c.report.source_version, "3.8.24");
    assert_eq!(c.report.assets, 2);
    assert!(c.report.warnings.iter().any(|w| w.contains("images")));
    let r = &c.project.rigs[0];
    let id = r.bones[1].id;
    let clip = &r.clips[0];
    assert_eq!(clip.duration, TICKS_PER_SECOND);
    assert_eq!(clip.events[0].tick, 30_000);
    let pose = r.sample(Some(clip.id), 60_000, None)?;
    assert_eq!(pose.locals[&id].x, 5.);
    assert_eq!(pose.locals[&id].rotation, 30.);
    assert!((pose.locals[&id].scale_x - 2.).abs() < 1e-10);
    assert_eq!(pose.draws[0].color, [0.5, 1., 1., 1.]);
    let alternate = r.sample(Some(clip.id), 60_000, Some(r.skins[0].id))?;
    assert_ne!(alternate.draws[0].asset, pose.draws[0].asset);
    assert!(r.sample(Some(clip.id), 96_000, None)?.draws.is_empty());
    Ok(())
}

#[test]
fn mesh_binding_converts_only_if_all_influences_share_a_bind_point() -> Result<()> {
    let mut input = fixture();
    input["skins"][1]["attachments"]["plate"]["badge"] = json!({"type":"mesh","path":"red",
        "uvs":[0,0,1,0,0,1],"triangles":[0,1,2],
        "vertices":[2,0,2,0,0.25,1,0,0,0.75, 1,0,4,0,1, 1,1,0,3,1]});
    let c = read(&input)?;
    let rig = &c.project.rigs[0];
    let pose = rig.sample(None, 0, None)?;
    for (point, goal) in pose.draws[0]
        .vertices
        .iter()
        .zip([[2., 0.], [4., 0.], [2., 3.]])
    {
        assert!((point[0] - goal[0]).hypot(point[1] - goal[1]) < 1e-9);
    }
    input["skins"][1]["attachments"]["plate"]["badge"]["vertices"][2] = json!(12);
    let error = read(&input).err().unwrap();
    assert!(error.contains("bind points"));
    assert!(error.contains("default/plate/badge"));
    Ok(())
}

#[test]
fn no_guessing_for_unknown_versions_missing_references_and_unsupported_fields() {
    for (field, value) in [
        ("/skeleton/spine", json!("4.2.1")),
        ("/bones/1/parent", json!("bad parent")),
        ("/skins/1/attachments/plate/badge/path", json!("../unsafe")),
        ("/skins/1/attachments/plate/badge/path", json!("missing")),
        ("/skins/1/attachments/plate/badge", json!({"type":"path"})),
        ("/animations/Lift/bones/hinge", json!({"unknown":[]})),
        (
            "/animations/Lift/bones/hinge/translate/1/time",
            json!(0.00000001),
        ),
        ("/animations/Lift/bones/hinge/rotate/1/angle", json!(270)),
        ("/animations/Lift/events/0/name", json!("unknown")),
        (
            "/animations/Lift/slots/plate/attachment/0/name",
            json!("unknown"),
        ),
    ] {
        let mut input = fixture();
        *input.pointer_mut(field).unwrap() = value;
        assert!(read(&input).is_err(), "Unexpected success at {field}");
    }
}

#[test]
fn atlas_restores_quarter_turns_bottom_origin_offsets_and_pma() -> Result<()> {
    let source=b"art.png\nsize: 3, 2\nformat: RGBA8888\npma: true\nimage\nrotate: true\nbounds: 0,0,2,3\noffsets: 1,1,5,6\nindex: -1\n\nother.png\nsize: 3,2\nsecond\nxy: 1,0\nsize: 2,2\norig: 2,3\noffset: 0,0\nindex: 0\n";
    let atlas = luma_io::unpack_atlas_bytes(source, |page| {
        Ok(Asset {
            id: AssetId::new(),
            name: page.to_owned(),
            width: 3,
            height: 2,
            pixels: [2u8, 4, 6, 1, 3, 5]
                .into_iter()
                .flat_map(|n| [n * 10, 30, 0, 85])
                .collect::<Vec<_>>()
                .into(),
        })
    })?;
    assert_eq!(atlas.regions.len(), 2);
    let r = &atlas.regions[0];
    assert_eq!(r.degrees, 90);
    assert_eq!(r.page, "art.png");
    assert_eq!(r.asset.height, 6);
    assert_eq!(r.asset.width, 5);
    for j in 0..3 {
        for i in 0..2 {
            let start = ((j + 2) * 5 + i + 1) * 4;
            assert_eq!(
                r.asset.pixels[start..start + 4],
                [30 * (j as u8 * 2 + i as u8 + 1), 90, 0, 85]
            );
        }
    }
    assert_eq!(r.asset.pixels[0], 0);
    assert_eq!(atlas.regions[1].index, 0);
    assert_eq!(atlas.regions[1].asset.pixels[8], 40);
    assert!(atlas.warnings.iter().any(|s| s.contains("Unpremultiplied")));
    Ok(())
}

#[test]
fn atlas_limits_and_ambiguous_regions_reject_before_publication() {
    for desc in [
        "art.png\nsize: 4, 2\nbadge\nbounds: 0,0,1,1",
        "art.png\nbadge\nbounds: 1,0,2,2",
        "art.png\nbadge\nbounds: 0,0,2,2\nrotate: 33",
        "art.png\nbadge\nbounds: 0,0,2,2\noffsets: 0,4,2,3",
        "art.png\nbadge\nbounds: 0,0,2,2\nBadge\nbounds: 0,0,2,2",
        "art.png\nbadge\nbounds: 0,0,2,2\nunsupported: 1",
        "../art.png\nbadge\nbounds: 0,0,2,2",
    ] {
        let result = luma_io::unpack_atlas_bytes(desc.as_bytes(), |name| {
            assert_eq!(name, "art.png");
            Ok(Asset {
                id: AssetId::new(),
                name: name.into(),
                width: 2,
                height: 2,
                pixels: vec![255; 16].into(),
            })
        });
        assert!(result.is_err(), "Unexpected atlas success: {desc}");
    }
}

#[test]
fn polygon_metadata_and_sparse_draworder_offsets_rebuild_the_setup_order() -> Result<()> {
    let mut input = json!({
        "skeleton":{"spine":"3.8.24"},
        "bones":[{"name":"root"}],
        "slots":[
            {"name":"mask","bone":"root","attachment":"gate"},
            {"name":"west","bone":"root","attachment":"west"},
            {"name":"middle","bone":"root","attachment":"flag"},
            {"name":"east","bone":"root","attachment":"east"}
        ],
        "skins":[{"name":"default","attachments":{
            "mask":{"gate":{"type":"clipping","end":"east","vertexCount":3,"vertices":[0,0,10,0,0,10]}},
            "west":{"west":{"path":"red","width":1,"height":2}},
            "east":{"east":{"path":"sky","width":1,"height":2}},
            "middle":{"flag":{"type":"boundingbox","color":"00ff00ff","vertexCount":3,"vertices":[1,1,2,1,1,2]}}
        }}],
        "animations":{"Order":{"draworder":[{"offsets":[{"slot":"east","offset":-2}]},{"time":1}]}}
    });
    let converted = read(&input)?;
    assert!(
        converted
            .report
            .warnings
            .iter()
            .any(|w| w.contains("display colors"))
    );
    let r = &converted.project.rigs[0];
    let setup = r.slots.iter().map(|s| s.id).collect::<Vec<_>>();
    let clip = &r.clips[0];
    let keys = &clip.tracks[0].keys;
    assert_eq!(
        keys[0].value,
        Value::Order(vec![setup[0], setup[3], setup[1], setup[2]])
    );
    assert_eq!(keys[1].value, Value::Order(setup));
    assert_ne!(
        r.sample(Some(clip.id), 0, None)?.draws[0].asset,
        r.sample(None, 0, None)?.draws[0].asset
    );
    let edits = &mut input["animations"]["Order"]["draworder"][0];
    edits["offsets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"slot":"west","offset":0}));
    assert!(read(&input).is_err());
    input["animations"]["Order"]["draworder"][0] = json!({"offsets":[{"slot":"mask","offset":3}]});
    assert!(read(&input).is_err());
    input["animations"]["Order"]["draworder"][0] = json!({});
    input["skins"][0]["attachments"]["middle"]["flag"]["vertexCount"] = json!(4);
    assert!(read(&input).is_err());
    Ok(())
}

#[test]
fn two_color_keys_split_light_and_dark_with_matching_handles() -> Result<()> {
    let mut input = fixture();
    input["slots"][0]["dark"] = json!("ff00ff");
    input["animations"]["Lift"]["slots"]["plate"] = json!({"twoColor":[
        {"light":"ffffffff","dark":"000000ff","curve":[0.2,0,0.8,1]},
        {"time":1,"light":"00ff00ff","dark":"ff0000"}
    ]});
    let out = read(&input)?;
    runtime_poses(&out.project)?;
    let rig = &out.project.rigs[0];
    assert_eq!(rig.sample(None, 0, None)?.draws[0].dark, [1., 0., 1., 1.]);
    let pose = rig.sample(Some(rig.clips[0].id), 60_000, None)?;
    let draw = &pose.draws[0];
    assert!((draw.color[0] - 0.5).abs() < 1e-10);
    assert!((draw.dark[0] - 0.5).abs() < 1e-10);
    assert_eq!(draw.dark[3], 1.);
    let slot = &mut input["animations"]["Lift"]["slots"]["plate"];
    slot["color"] = json!([{"color":"ff0000ff"}]);
    assert!(read(&input).err().unwrap().contains("Overlapping"));
    let slot = &mut input["animations"]["Lift"]["slots"]["plate"];
    slot.as_object_mut().unwrap().remove("color");
    slot["twoColor"][0]["curve"] = json!([0, 1]);
    assert!(read(&input).is_err());
    input["animations"]["Lift"]["slots"]["plate"]["twoColor"][0] = json!({"light":"ff0000ff"});
    assert!(read(&input).is_err());
    Ok(())
}

fn links() -> Json {
    json!({
        "skeleton":{"spine":"3.8.24"},
        "bones":[{"name":"root","x":4}],
        "slots":[{"name":"art","bone":"root","attachment":"copy"}],
        "skins":[
            {"name":"Other","attachments":{"art":{"copy":{"type":"linkedmesh","path":"sky","parent":"shape","deform":false}}}},
            {"name":"default","attachments":{"art":{
                "copy":{"type":"linkedmesh","path":"red","parent":"shape"},
                "shape":{"type":"mesh","path":"red","uvs":[0,0,1,0,0,1],
                "vertices":[0,0,2,0,0,2],"triangles":[0,1,2]}
            }}}
        ],
        "animations":{"Pull":{"deform":{
            "default":{"art":{"shape":[{"curve":[0.25,0,0.75,1]},{"time":1,"offset":2,"vertices":[2,6]}]}},
            "Other":{"art":{"copy":[{"vertices":[0,1]}]}}
        }}}
    })
}
#[test]
fn forward_linked_mesh_inherits_parent_or_uses_skin_deforms() -> Result<()> {
    let input = links();
    let out = read(&input)?;
    runtime_poses(&out.project)?;
    let rig = &out.project.rigs[0];
    let clip = Some(rig.clips[0].id);
    let pose = rig.sample(clip, 60_000, None)?;
    for (p, q) in pose.draws[0]
        .vertices
        .iter()
        .zip([[4., 0.], [7., 3.], [4., 2.]])
    {
        assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-10);
    }
    let other = rig.sample(clip, 60_000, Some(rig.skins[0].id))?;
    assert_ne!(pose.draws[0].asset, other.draws[0].asset);
    assert_eq!(other.draws[0].vertices, [[4., 1.], [6., 0.], [4., 2.]]);
    let mut cross = input;
    let mesh = cross["skins"][1]["attachments"]["art"]["shape"].clone();
    cross["skins"][0]["attachments"]["art"]["shape"] = mesh;
    let link = &mut cross["skins"][0]["attachments"]["art"]["copy"];
    link["skin"] = json!("Other");
    link["deform"] = json!(true);
    cross["animations"]["Pull"]["deform"]["Other"]["art"] = json!({"shape":[{"vertices":[-1,0]}]});
    let converted = read(&cross)?;
    let r = &converted.project.rigs[0];
    let pose = r.sample(Some(r.clips[0].id), 0, Some(r.skins[0].id))?;
    assert_eq!(pose.draws[0].vertices[0], [3., 0.]);
    Ok(())
}

#[test]
fn invalid_links_and_excessive_sparse_animation_are_rejected() {
    for (pointer, replacement) in [
        ("/skins/1/attachments/art/copy/parent", json!("copy")),
        ("/skins/0/attachments/art/copy/parent", json!("missing")),
        ("/skins/0/attachments/art/copy/deform", json!(true)),
        (
            "/animations/Pull/deform/default/art/shape/1/offset",
            json!(5),
        ),
        (
            "/animations/Pull/deform/default/art/shape/1/offset",
            json!(-1),
        ),
        (
            "/animations/Pull/deform/default/art/shape/1/offset",
            json!(u64::MAX),
        ),
        (
            "/animations/Pull/deform/default/art/shape/1/vertices",
            json!(["1"]),
        ),
        ("/animations/Pull/deform/Other", json!({"unknown":{}})),
    ] {
        let mut input = links();
        *input.pointer_mut(pointer).unwrap() = replacement;
        assert!(read(&input).is_err(), "Unexpected success at {pointer}");
    }
    let mut input = links();
    let mesh = &mut input["skins"][1]["attachments"]["art"]["shape"];
    mesh["uvs"] = json!(vec![0; 4096]);
    mesh["vertices"] = json!(vec![0; 4096]);
    input["animations"]["Pull"]["deform"]["default"]["art"]["shape"] = json!(vec![json!({}); 513]);
    assert!(read(&input).err().unwrap().contains("expanded deform"));
}

#[test]
fn weighted_polygon_deforms_convert_vectors_in_source_bone_order() -> Result<()> {
    // The first corner is bound to both a translated, rotated bone and its
    // parent. A local offset (2, 0) on the child is (0, 2) on the parent.
    let polygon = json!({"type":"clipping","vertexCount":3,"vertices":[
        2,1,0,0,0.75,0,4,0,0.25, 1,0,7,0,1, 1,1,4,0,1
    ]});
    let mut hit = polygon.clone();
    hit["type"] = json!("boundingbox");
    let mut input = json!({
        "skeleton":{"spine":"3.8.24"},
        "bones":[{"name":"root"},{"name":"arm","parent":"root","x":4,"rotation":90}],
        "slots":[{"name":"mask","bone":"arm","attachment":"mask"},{"name":"hit","bone":"root","attachment":"hit"}],
        "skins":[{"name":"default","attachments":{"mask":{"mask":polygon},"hit":{"hit":hit}}}],
        "animations":{"Flex":{"deform":{"default":{
            "mask":{"mask":[{"vertices":[2,0,0,2]}]},
            "hit":{"hit":[{"vertices":[2,0,0,2]}]}
        }}}}
    });
    let out = read(&input)?;
    let r = &out.project.rigs[0];
    let pose = r.sample(Some(r.clips[0].id), 0, None)?;
    for slot in &r.slots {
        let points = &pose.auxiliary[&slot.attachment.unwrap()];
        for (p, q) in points.iter().zip([[4., 2.], [7., 0.], [4., 4.]]) {
            assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-10);
        }
    }
    input["animations"]["Flex"]["deform"]["default"]["mask"]["mask"][0]["vertices"][0] = json!(1);
    assert!(read(&input).err().unwrap().contains("deform offsets"));
    input["skins"][0]["attachments"]["mask"]["mask"]["vertexCount"] = json!(u64::MAX);
    assert!(read(&input).err().unwrap().contains("polygon count"));
    Ok(())
}

#[test]
fn skin_gated_ik_activates_with_its_chain_and_mix() -> Result<()> {
    let mut input = fixture();
    input["bones"][1]["skin"] = json!(true);
    input["bones"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"goal","parent":"anchor","x":2,"y":4}));
    input["ik"] = json!([{"name":"Aim","bones":["hinge"],"target":"goal","skin":true,"mix":0.75}]);
    input["skins"][0]["bones"] = json!(["hinge"]);
    input["skins"][0]["ik"] = json!(["Aim"]);
    input["animations"] = json!({"Raise":{"ik":{"Aim":[{"mix":0},{"time":1}]}}});
    let out = read(&input)?;
    runtime_poses(&out.project)?;
    let r = &out.project.rigs[0];
    let clip = Some(r.clips[0].id);
    assert!(r.sample(clip, 60_000, None)?.draws.is_empty());
    let pose = r.sample(clip, 60_000, Some(r.skins[0].id))?;
    assert_eq!(pose.draws.len(), 1);
    assert!((pose.locals[&r.bones[1].id].rotation - 45.).abs() < 1e-8);
    input["animations"]["Raise"]["ik"]["Aim"][0]["stretch"] = json!(true);
    assert!(read(&input).err().unwrap().contains("Only the IK mix"));
    input["skins"][0]["ik"] = json!([]);
    assert!(read(&input).err().unwrap().contains("no assigned skin"));
    input["skins"][0]["ik"] = json!(["Unknown"]);
    assert!(read(&input).err().unwrap().contains("Unknown skin IK"));
    Ok(())
}

#[test]
fn skin_only_keys_are_invisible_until_resolved_and_still_animate() -> Result<()> {
    let mut input = fixture();
    input["skins"][1] = json!({"name":"Warm","attachments":{"plate":{
        "badge":{"path":"red","width":2,"height":4},
        "button":{"path":"sky","width":2,"height":2}
    }}});
    input["animations"] = json!({"Swap":{"slots":{"plate":{"attachment":[
        {"time":0.5,"name":"button"},{"time":1,"name":null}
    ]}}}});
    let out = read(&input)?;
    runtime_poses(&out.project)?;
    assert!(
        out.report
            .warnings
            .iter()
            .any(|m| m.contains("2 non-rendering point placeholders"))
    );
    let r = &out.project.rigs[0];
    let clip = Some(r.clips[0].id);
    let cool = Some(r.skins[0].id);
    let warm = Some(r.skins[1].id);
    let base = r.sample(clip, 0, None)?;
    assert!(base.draws.is_empty());
    assert_eq!(base.auxiliary[&r.slots[0].attachment.unwrap()][0], [2., 0.]);
    let blue = r.sample(clip, 0, cool)?.draws[0].asset;
    assert_ne!(blue, r.sample(clip, 0, warm)?.draws[0].asset);
    assert_eq!(blue, r.sample(clip, 60_000, warm)?.draws[0].asset);
    assert!(r.sample(clip, 60_000, cool)?.draws.is_empty());
    assert!(r.sample(clip, 120_000, warm)?.draws.is_empty());
    input["slots"][0]["attachment"] = json!("nonexistent");
    assert!(read(&input).err().unwrap().contains("Unknown attachment"));
    Ok(())
}

// Verify evaluated results of converted projects after package serialization.
// The data in these tests is entirely synthetic, including all image pixels.
fn runtime_poses(p: &Project) -> Result<()> {
    let parent = std::env::temp_dir().join(format!("luma-interchange-{}", p.id));
    std::fs::create_dir(&parent).map_err(|e| e.to_string())?;
    let dir = parent.join("runtime");
    let results = luma_io::export(&dir, p)
        .map(|_| [luma_runtime::load(&dir), luma_runtime::load_binary(&dir)]);
    std::fs::remove_dir_all(&parent).map_err(|e| e.to_string())?;
    let r = &p.rigs[0];
    for loaded in results? {
        let q = loaded?;
        for skin in std::iter::once(None).chain(r.skins.iter().map(|s| Some(s.id))) {
            for clip in &r.clips {
                for tick in [0, clip.duration / 2, clip.duration] {
                    let expected = r.sample(Some(clip.id), tick, skin)?;
                    let actual = q.rigs[0].sample(Some(clip.id), tick, skin)?;
                    assert_eq!(actual, expected);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn ordered_transform_mix_drives_two_link_ik_and_rejects_independent_channels() -> Result<()> {
    let mut input = json!({
        "skeleton":{"spine":"3.8.24"},
        "bones":[{"name":"root"},{"name":"upper","parent":"root","length":3},
                 {"name":"lower","parent":"upper","length":3,"x":3},
                 {"name":"goal","parent":"root","y":4},{"name":"driver","parent":"root","x":1,"y":2}],
        "ik":[{"name":"Reach","order":1,"bones":["upper","lower"],"target":"goal"}],
        "transform":[{"name":"Move","bones":["goal"],"target":"driver","local":true,
                      "x":2,"y":1,"translateMix":0.25,"rotateMix":0,"scaleMix":0,"shearMix":0}],
        "animations":{"Go":{
            "ik":{"Reach":[{"bendPositive":true}]},
            "transform":{"Move":[
                {"translateMix":0,"rotateMix":0,"scaleMix":0,"shearMix":0},
                {"time":1,"translateMix":0.5,"rotateMix":0,"scaleMix":0,"shearMix":0}
            ]}
        }}
    });
    let converted = read(&input)?;
    let rig = &converted.project.rigs[0];
    assert_eq!(rig.constraints[0].name, "Move");
    assert_eq!(rig.constraints[1].name, "Reach");
    let pose = rig.sample(Some(rig.clips[0].id), TICKS_PER_SECOND, None)?;
    let tip = pose.world[&rig.bones[2].id].point([3., 0.]);
    assert!((tip[0] - 1.5).hypot(tip[1] - 3.5) < 1e-9);
    let setup = rig.sample(None, 0, None)?;
    assert_eq!(setup.locals[&rig.bones[3].id].x, 0.75);
    for (pointer, replacement) in [
        ("/ik/0/order", json!(0)),
        ("/ik/0/bones", json!(["upper", "driver"])),
        ("/ik/0/target", json!("lower")),
        ("/transform/0/bones", json!(["driver", "goal"])),
        ("/transform/0/translateMix", json!(2.0)),
        ("/animations/Go/ik/Reach/0", json!({})),
        ("/animations/Go/transform/Move/1/scaleMix", json!(1)),
    ] {
        let mut invalid = input.clone();
        *invalid.pointer_mut(pointer).unwrap() = replacement;
        assert!(read(&invalid).is_err(), "Unexpected success at {pointer}");
    }
    input["ik"][0]["softness"] = json!(0.25);
    input["animations"]["Go"]["ik"]["Reach"][0]["softness"] = json!(0.25);
    let soft = read(&input)?;
    assert!(matches!(
        soft.project.rigs[0].constraints[1].solver,
        Solver::IkChain { softness: 0.25, .. }
    ));
    Ok(())
}

#[test]
fn repeated_version_or_escaped_attachment_keys_fail_before_image_resolution() {
    for bytes in [
        r#"{"skeleton":{"spine":"4","spine":"3.8.24"},"bones":[{"name":"root"}]}"#,
        r#"{"skeleton":{"spine":"3.8.24"},"skins":[{"name":"default","attachments":{"slot":{"a":{},"\u0061":{}}}}]}"#,
    ] {
        let err = import_skeleton_bytes(bytes.as_bytes(), "Test", |_| {
            panic!("No texture should load")
        })
        .err()
        .unwrap();
        assert!(err.contains("Duplicate JSON field"), "{err}");
    }
}

#[test]
fn versioned_exports_have_independent_handles_and_preserve_turns() -> Result<()> {
    let mut v = fixture();
    v["skeleton"]["spine"] = json!("3.8.99");
    assert_eq!(read(&v)?.report.source_version, "3.8.99");
    v["bones"][1]["inherit"] = json!("onlyTranslation");
    v["skeleton"]["referenceScale"] = json!(100);
    v["animations"]["Lift"] = json!({
        "bones":{"hinge":{
            "translate":[{"time":1,"x":10,"y":10,"curve":[1.5,10,2.5,10,1.5,20,2.5,20]},{"time":3,"x":20,"y":20}],
            "rotate":[{"value":0},{"time":3,"value":720}],
            "scalex":[{"value":2},{"time":3,"value":5}]
        }},
        "slots":{"plate":{"rgba":[
            {"color":"000000ff","curve":[0.5,0,1.5,0,0.5,1,1.5,1,0.5,0,1.5,1,0.5,1,1.5,1]},
            {"time":2,"color":"ffffffff"}]}},
        "drawOrder":[{"time":1}],"events":[{"time":2.5,"name":"click"}]
    });
    for version in ["4.1.15", "4.2.1", "4.2.99"] {
        v["skeleton"]["spine"] = json!(version);
        let c = read(&v)?;
        assert_eq!(c.report.source_version, version);
        let rig = &c.project.rigs[0];
        let b = &rig.bones[1];
        assert_eq!(b.inherit, Inherit::Translation);
        let clip = &rig.clips[0];
        let t = 2 * TICKS_PER_SECOND;
        for (channel, expected) in [
            (Channel::X, 11.25),
            (Channel::Y, 18.75),
            (Channel::Rotation, 480.),
            (Channel::ScaleX, 4.),
        ] {
            assert!((clip.sample(b.id, channel, t).unwrap() - expected).abs() < 1e-6);
        }
        let pose = rig.sample(Some(clip.id), TICKS_PER_SECOND, None)?;
        for (a, b) in pose.draws[0].color.into_iter().zip([0.125, 0.875, 0.5, 1.]) {
            assert!((a - b).abs() < 1e-6)
        }
        assert_eq!(clip.events[0].tick, 5 * TICKS_PER_SECOND / 2);
    }
    for bad in [
        json!([0, 0, 1, 1]),
        json!([1, 1, 1, 1, 2, 1, 1, 2]),
        json!([1.5, 0, 2, 0, 2.1, 20, 4, 20]),
    ] {
        v["animations"]["Lift"]["bones"]["hinge"]["translate"][0]["curve"] = bad;
        assert!(read(&v).is_err());
    }
    for bad in [
        "4",
        "4.2",
        "3.8.1-beta",
        "4.2.+1",
        "4.0.0",
        "4.3.0",
        "4.2.3.4",
    ] {
        assert!(!luma_io::supports_skeleton_version(bad));
    }
    Ok(())
}

#[test]
fn newer_exports_preserve_tint_channels_and_deform_offsets() -> Result<()> {
    let mut v = fixture();
    v["skeleton"]["spine"] = json!("4.2.13");
    v["slots"][0]["color"] = json!("ffff0080");
    v["skins"][1]["attachments"]["plate"]["badge"] = json!({
        "path":"red","type":"mesh","vertices":[0,0,2,0,0,2],"uvs":[0,0,1,0,0,1],"triangles":[0,1,2]
    });
    v["animations"]["Lift"] = json!({
        "slots":{"plate":{"alpha":[{"value":0.25},{"time":1,"value":0.75}]}},
        "attachments":{"default":{"plate":{"badge":{"deform":[{"curve":[0.25,0,0.75,1]},{"time":1,"vertices":[2,4]}]}}}}
    });
    let c = read(&v)?;
    let rig = &c.project.rigs[0];
    let pose = rig.sample(Some(rig.clips[0].id), TICKS_PER_SECOND / 2, None)?;
    assert_eq!(pose.draws[0].color, [1., 1., 0., 0.5]);
    assert!((pose.draws[0].vertices[0][0] - 3.).abs() < 1e-6);
    assert!((pose.draws[0].vertices[0][1] - 2.).abs() < 1e-6);
    v["animations"]["Lift"]["slots"]["plate"] =
        json!({"rgb2":[{"color":"bad","dark":"ffeedd","light":"ffffff"}]});
    assert!(read(&v).is_err());
    v["animations"]["Lift"]["slots"]["plate"] =
        json!({"rgb2":[{"dark":"ffeedd","light":"ffffff"}]});
    let c = read(&v)?;
    let rig = &c.project.rigs[0];
    let pose = rig.sample(Some(rig.clips[0].id), 0, None)?;
    assert_eq!(pose.draws[0].color[3], 128. / 255.);
    assert_eq!(pose.draws[0].dark[1], 238. / 255.);
    Ok(())
}

#[test]
fn split_rgb_alpha_preserves_all_curves_and_dark_color() -> Result<()> {
    let mut v = fixture();
    v["skeleton"]["spine"] = json!("4.2.1");
    for mode in ["rgb", "rgb2"] {
        let light = if mode == "rgb2" { "light" } else { "color" };
        let mut rgb = json!([
            {(light):"000000","curve":[0.25,0,0.75,0, 0.25,1,0.75,1, 0.25,0,0.75,1]},
            {(light):"ffffff","time":1}
        ]);
        if mode == "rgb2" {
            rgb[0]["dark"] = json!("000000");
            rgb[1]["dark"] = json!("ffffff");
            rgb[0]["curve"]
                .as_array_mut()
                .unwrap()
                .extend([0.25, 0., 0.75, 1.].repeat(3).into_iter().map(Json::from));
        }
        v["animations"]["Lift"] = json!({"slots":{"plate":{
            (mode):rgb,
            "alpha":[{"value":0.2,"curve":"stepped"},{"value":1,"time":1}],
            "attachment":[{"name":"badge"}]
        }}});
        let result = read(&v)?;
        assert!(
            !result
                .report
                .warnings
                .iter()
                .any(|w| w.contains("lower track"))
        );
        let r = &result.project.rigs[0];
        let clip = &r.clips[0];
        assert_eq!(
            clip.tracks
                .iter()
                .filter(|t| matches!(t.target, Target::Tint { .. }))
                .count(),
            1
        );
        let pose = r.sample(Some(clip.id), TICKS_PER_SECOND / 2, None)?;
        for (actual, expected) in pose.draws[0]
            .color
            .into_iter()
            .zip([0.125, 0.875, 0.5, 0.2])
        {
            assert!((actual - expected).abs() < 1e-6);
        }
        if mode == "rgb2" {
            assert!((pose.draws[0].dark[2] - 0.5).abs() < 1e-6);
        }
        let last = r.sample(Some(clip.id), TICKS_PER_SECOND, None)?;
        assert_eq!(last.draws[0].color, [1.; 4]);
        v["animations"]["Lift"]["slots"]["plate"]["alpha"][1]["time"] = json!(0.9);
        let error = read(&v).err().unwrap();
        assert!(
            error.contains("plate") && error.contains("RGB and alpha key times"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn overlapping_tints_and_mixed_transform_aliases_are_rejected() {
    let mut v = fixture();
    v["skeleton"]["spine"] = json!("4.1.15");
    v["animations"]["Lift"] = json!({"slots":{"plate":{
        "alpha":[{"value":0.5}], "rgba":[{"color":"ffffffff"}]
    }}});
    let error = read(&v).err().unwrap();
    assert!(
        error.contains("Overlapping") && error.contains("plate"),
        "{error}"
    );
    v["animations"] = json!({});
    v["transform"] = json!([{"mixY":1,"translateMix":0.25}]);
    assert!(read(&v).err().unwrap().contains("Conflicting transform"));
}

#[test]
fn patch_and_partial_tint_warnings_are_specific() -> Result<()> {
    for v in ["4.2.01", "4.2.00000000", "3.8.65536", "4.1.1\n", "3.8. 1"] {
        assert!(!luma_io::supports_skeleton_version(v), "{v}");
    }
    for v in ["4.2.0", "4.2.65535", "3.8.24", "4.1.9"] {
        assert!(luma_io::supports_skeleton_version(v), "{v}");
    }
    let mut v = fixture();
    v["skeleton"]["spine"] = json!("4.2.531");
    v["animations"]["Lift"] = json!({"slots":{"plate":{"alpha":[{"value":0.7}]}}});
    let result = read(&v)?;
    assert!(
        result
            .report
            .warnings
            .iter()
            .any(|s| s.contains("Patch 4.2.531"))
    );
    assert!(
        result
            .report
            .warnings
            .iter()
            .any(|s| s.contains("lower track"))
    );
    v["skeleton"]["spine"] = json!("4.2.1");
    assert!(
        !read(&v)?
            .report
            .warnings
            .iter()
            .any(|s| s.contains("Patch "))
    );
    Ok(())
}

#[test]
fn early_timing_checks_preserve_simultaneous_event_order() -> Result<()> {
    for version in ["3.8.24", "4.1.15", "4.2.1"] {
        let mut v = fixture();
        v["skeleton"]["spine"] = json!(version);
        v["animations"]["Lift"] = json!({"bones":{"hinge":{"translate":[{}, {"time":0.0000001}]}}});
        let error = read(&v).err().unwrap();
        assert!(error.contains("collision at tick 0"), "{error}");
        v["animations"]["Lift"] = json!({"events":[{"name":"click"},{"name":"click"}]});
        assert_eq!(read(&v)?.project.rigs[0].clips[0].events.len(), 2);
    }
    Ok(())
}
