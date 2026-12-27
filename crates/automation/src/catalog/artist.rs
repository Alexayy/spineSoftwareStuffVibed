//! Compact authoring tools. Keep the command union available for advanced
//! operations while documenting the common path directly in tool discovery.
use super::*;

fn list(item: Value, max: usize) -> Value {
    json!({"type":"array","minItems":1,"maxItems":max,"items":item})
}
fn number() -> Value {
    json!({"type":"number","minimum":-1e9,"maximum":1e9})
}
fn time() -> Value {
    json!({"type":"number","minimum":0,"maximum":432000000})
}
fn vector(n: usize) -> Value {
    json!({"type":"array","minItems":n,"maxItems":n,"items":number()})
}
fn keyed(mut fields: Fields) -> Value {
    fields.extend([
        ("at",time()),
        ("ease?",json!({"type":"string","enum":["linear","step","smooth","ease_in","ease_out"],"description":"Interpolation to the next key. Existing curves are kept if omitted."})),
        ("bezier?",vector(4)),
    ]);
    object(fields)
}
fn optional_guard() -> Fields {
    vec![
        ("document_id?", id()),
        ("expected_revision?", count(0, u64::MAX)),
    ]
}
fn review_fields() -> Fields {
    let mut f = vec![
        ("rig?", string()),
        ("skin?", string()),
        ("probe?", string()),
        (
            "unit?",
            json!({"type":"string","enum":["seconds","frames","ticks"],"description":"Applies to duration, at and times. Default seconds, or frames if fps is supplied."}),
        ),
        ("fps?", count(1, 240)),
        ("times?", list(time(), 16)),
        ("looping?", boolean()),
        ("preview?", boolean()),
        ("size?", count(16, 256)),
    ];
    f.extend(viewport());
    f
}

pub(super) fn tools() -> Vec<Value> {
    let mut rig = optional_guard();
    rig.extend([
        ("rig?", string()),
        (
            "bones?",
            list(
                object(vec![
                    ("name", string()),
                    ("parent?", string()),
                    ("role?", string()),
                    ("length", number()),
                    ("x?", number()),
                    ("y?", number()),
                    ("rotation?", number()),
                ]),
                128,
            ),
        ),
        (
            "roles?",
            list(object(vec![("bone", string()), ("role", string())]), 128),
        ),
        (
            "bindings?",
            list(
                object(vec![
                    ("slot", string()),
                    ("bone", string()),
                    ("preserve_world?", boolean()),
                    (
                        "grid?",
                        json!({"type":"array","minItems":2,"maxItems":2,"items":count(1,256)}),
                    ),
                    ("influences?", list(string(), 128)),
                ]),
                128,
            ),
        ),
        ("preview?", boolean()),
        ("size?", count(16, 1024)),
    ]);
    rig.extend(viewport());
    let mut animation = optional_guard();
    animation.extend(review_fields());
    animation.extend([
        ("name", string()),
        ("duration?", time()),
        ("edit?", boolean()),
        ("source?", string()),
        ("reverse?", boolean()),
        ("mirror?", boolean()),
        (
            "keys?",
            list(
                keyed(vec![
                    ("bone", string()),
                    ("x?", number()),
                    ("y?", number()),
                    ("rotation?", number()),
                    ("scale_x?", number()),
                    ("scale_y?", number()),
                    ("shear_x?", number()),
                    ("shear_y?", number()),
                ]),
                256,
            ),
        ),
        (
            "slot_keys?",
            list(
                keyed(vec![
                    ("slot", string()),
                    ("attachment?", string()),
                    ("visible?", boolean()),
                    ("color?", vector(4)),
                    ("dark?", vector(4)),
                ]),
                256,
            ),
        ),
        (
            "parameter_keys?",
            list(keyed(vec![
                ("constraint", string()),
                ("parameter",crate::schema::parameter(json!({"type":"string","enum":["x","y","rotation","scale_x","scale_y","shear_x","shear_y"]}))),
                ("value",number())
            ]),256),
        ),
        (
            "mix_keys?",
            list(
                keyed(vec![("constraint", string()), ("mix", number())]),
                256,
            ),
        ),
        (
            "events?",
            list(object(vec![("at", time()), ("name", string())]), 256),
        ),
    ]);
    for (key, field) in recipe_fields() {
        match key {
            "motion" => animation.push(("motion?", field)),
            "duration?" => (),
            _ => animation.push((key, field)),
        }
    }
    let mut commit = guard();
    commit.extend([("draft_id", id()), ("idempotency_key?", string())]);
    let mut review = review_fields();
    review.push(("clip", string()));
    vec![
        tool(
            "get_animation_context",
            "Start here to animate. Get the active rig's parent hierarchy, setup coordinates, roles, slots, clip timing, ready recipes and write guard. Use exact names, UUIDs or role:root for bones. Optional rig by name or ID. Page each list with offset and limit.",
            vec![
                ("rig?", string()),
                ("offset?", count(0, 2_000_000)),
                ("limit?", count(1, 128)),
            ],
            true,
        ),
        tool(
            "draft_rig",
            "Preview an undoable rig setup. List bones parent first, in parent-local pixels and degrees. Parent defaults to root. Assign existing roles or bind imported region slots by name, preserving setup placement by default. Optional grid [columns,rows] and influences make a weighted mesh. Review PNG, then pass commit to commit_draft.",
            rig,
            true,
        ),
        tool(
            "draft_animation",
            "Preview an editable clip. Supply name, duration and keys such as {at:0,bone:'role:root',y:0}. Use seconds or set fps for frames. Values are local offsets in pixels/degrees or scale factors. Use parameter_keys for IK, path, transform or physics settings. Start from motion recipe, copy source, or set edit=true to patch existing keys. Returns a PNG sheet, seam diagnostics and commit arguments. No document changes.",
            animation,
            true,
        ),
        tool(
            "commit_draft",
            "Apply a reviewed draft_rig, draft_animation or draft_motion exactly once as one undoable transaction. Pass the draft's commit object unchanged. Requires the same document and revision. Does not save or export.",
            commit,
            false,
        ),
        tool(
            "review_animation",
            "Check a clip by exact name or ID. Get a shared-camera contact sheet, sampled joint poses, loop seam, motion and geometry diagnostics. Optional probe is a bone name, ID or role:foot_left. times uses seconds by default or frames with fps. Set looping for seam warnings.",
            review,
            true,
        ),
    ]
}

pub(super) fn output_schema(name: &str, fields: &mut Value) {
    fields["next_step"] = string();
    if matches!(name, "draft_rig" | "draft_animation" | "draft_motion") {
        let mut commit = guard();
        commit.push(("draft_id", id()));
        fields["commit"] = object(commit);
        fields["draft_id"] = id();
        fields["dry_run"] = boolean();
        fields["command_count"] = count(1, 256);
        fields["draft_ttl_seconds"] = count(1, 600);
    }
    if matches!(name, "draft_animation" | "review_animation") {
        fields["clip"] = id();
        fields["duration_ticks"] = count(1, i64::MAX as u64);
        fields["times"] = list(time(), 16);
        fields["metrics"] =
            json!({"type":"object","required":["seam","root_delta","collapsed_triangles"]});
        fields["samples"] = list(
            json!({"type":"object","required":["tick","at","local","origin","tip"]}),
            16,
        );
    }
    if name == "get_animation_context" {
        fields["guard"] = object(guard());
        for key in [
            "bones",
            "slots",
            "clips",
            "skins",
            "constraints",
            "ready_recipes",
        ] {
            fields[key] = json!({"type":"array"});
        }
    }
    if name == "commit_draft" {
        fields["base_revision"] = count(0, u64::MAX);
        fields["draft_id"] = id();
        fields["command_count"] = count(1, 256);
    }
}

// Inputs below the top level have positional error paths, so a client can
// fix one bad key instead of resubmitting an unexplained invalid batch.
pub(super) fn validate(path: &str, value: &Value, spec: &Value) -> Result<()> {
    let invalid = |why: &str| format!("INVALID_ARGUMENT: {path} {why}");
    match spec["type"].as_str() {
        Some("object") => {
            let fields = value
                .as_object()
                .ok_or_else(|| invalid("must be an object"))?;
            for key in spec["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !fields.contains_key(key) {
                    return Err(invalid(&format!("requires {key}")));
                }
            }
            for (key, v) in fields {
                let inner = spec["properties"]
                    .get(key)
                    .ok_or_else(|| invalid(&format!("has unknown field {key}")))?;
                validate(&format!("{path}.{key}"), v, inner)?;
            }
        }
        Some("array") => {
            let items = value
                .as_array()
                .ok_or_else(|| invalid("must be an array"))?;
            if items.len() < spec["minItems"].as_u64().unwrap_or(1) as usize
                || items.len() > spec["maxItems"].as_u64().unwrap_or(256) as usize
            {
                return Err(invalid("has an invalid item count"));
            }
            for (i, v) in items.iter().enumerate() {
                validate(&format!("{path}[{i}]"), v, &spec["items"])?;
            }
        }
        Some("number" | "integer") => {
            let v = value.as_f64().ok_or_else(|| invalid("must be numeric"))?;
            if !v.is_finite()
                || (spec["type"] == "integer" && !value.is_u64())
                || spec["minimum"].as_f64().is_some_and(|m| v < m)
                || spec["maximum"].as_f64().is_some_and(|m| v > m)
                || spec["multipleOf"].as_f64().is_some_and(|m| v % m != 0.)
            {
                return Err(invalid("is outside the permitted range or increment"));
            }
        }
        Some("string")
            if !value
                .as_str()
                .is_some_and(|v| !v.trim().is_empty() && v.len() <= 256) =>
        {
            return Err(invalid("must be a nonempty string up to 256 bytes"));
        }
        Some("boolean") if !value.is_boolean() => return Err(invalid("must be true or false")),
        _ => (),
    }
    if let Some(options) = spec["enum"].as_array()
        && !options.contains(value)
    {
        return Err(invalid(&format!("must be one of {}", spec["enum"])));
    }
    Ok(())
}
