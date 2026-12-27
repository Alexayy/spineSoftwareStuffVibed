use luma_core::*;
use serde_json::json;

#[test]
fn softness_chooses_a_chain_even_if_the_setup_value_is_zero() -> Result<()> {
    for version in ["3.8.99", "4.2.33"] {
        let fixture = json!({"skeleton":{"spine":version},
            "bones":[{"name":"root"},{"name":"a","parent":"root","length":4},{"name":"b","parent":"a","length":4,"x":4},{"name":"pin","parent":"root","x":7,"y":1}],
            "ik":[{"name":"Arm","bones":["a","b"],"target":"pin"}],
            "animations":{"Bend":{"ik":{"Arm":[{"bendPositive":true},{"time":1,"bendPositive":true,"softness":3}]}}}});
        let c = luma_io::import_skeleton_bytes(
            &serde_json::to_vec(&fixture).unwrap(),
            "Arm test",
            |_| unreachable!(),
        )?;
        let rig = &c.project.rigs[0];
        let clip = &rig.clips[0];
        let param = clip
            .tracks
            .iter()
            .find(|t| {
                matches!(
                    t.target,
                    Target::Parameter {
                        parameter: Parameter::Softness,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(param.sample(TICKS_PER_SECOND / 2), Some(Value::Scalar(1.5)));
        assert_ne!(
            rig.sample(Some(clip.id), 0, None)?,
            rig.sample(Some(clip.id), TICKS_PER_SECOND, None)?
        );
    }
    Ok(())
}
