//! Read the newer public export layout. Keep absolute time/value handles
//! separate from the legacy relative curves until the endpoints are known.
use super::*;
fn rename(v: &mut Json, old: &str, new: &str) -> Result<()> {
    let fields = v.as_object_mut().ok_or("Expected object")?;
    if let Some(value) = fields.remove(old)
        && fields.insert(new.into(), value).is_some()
    {
        return Err(format!("Conflicting fields '{old}' and '{new}'"));
    }
    Ok(())
}
fn entries(v: &mut Json) -> Result<impl Iterator<Item = &mut Json>> {
    Ok(v.as_object_mut().ok_or("Expected object map")?.values_mut())
}
fn mixes(value: &mut Json) -> Result<()> {
    for (x, y, legacy) in [
        ("mixX", "mixY", "translateMix"),
        ("mixScaleX", "mixScaleY", "scaleMix"),
    ] {
        if value.get(y).is_some() && value.get(legacy).is_some() {
            return Err(format!("Conflicting transform fields '{y}' and '{legacy}'"));
        }
        let base = number(value, x, 1.)?;
        if number(value, y, base)? != base {
            return Err("Independent transform X/Y mixes are unsupported".into());
        }
        value.as_object_mut().ok_or("Invalid transform")?.remove(y);
    }
    for (a, b) in [
        ("mixRotate", "rotateMix"),
        ("mixX", "translateMix"),
        ("mixScaleX", "scaleMix"),
        ("mixShearY", "shearMix"),
    ] {
        rename(value, a, b)?
    }
    Ok(())
}
pub(super) fn prepare(root: &mut Json) -> Result<BTreeMap<String, Json>> {
    let mut all = BTreeMap::new();
    if let Some(bones) = root.get_mut("bones").and_then(Json::as_array_mut) {
        for b in bones {
            rename(b, "inherit", "transform")?
        }
    }
    if let Some(skins) = root.get_mut("skins").and_then(Json::as_array_mut) {
        for skin in skins {
            if let Some(slots) = skin.get_mut("attachments") {
                for slot in entries(slots)? {
                    for a in entries(slot)? {
                        if a["type"] == "linkedmesh" {
                            rename(a, "timelines", "deform")?
                        }
                    }
                }
            }
        }
    }
    if let Some(constraints) = root.get_mut("transform").and_then(Json::as_array_mut) {
        for c in constraints {
            mixes(c)?;
        }
    }
    let Some(animations) = root.get_mut("animations") else {
        return Ok(all);
    };
    for (name, animation) in animations.as_object_mut().ok_or("Invalid animation map")? {
        rename(animation, "drawOrder", "draworder")?;
        // Keep common fields in the validated 3.8 reader. Move the newer
        // timeline maps out without duplicating the input allocation.
        let mut tracks = Map::new();
        let a = animation.as_object_mut().ok_or("Invalid animation")?;
        for section in ["bones", "slots"] {
            if let Some(values) = a.remove(section) {
                tracks.insert(section.into(), values);
            }
        }
        if let Some(mut skins) = a.remove("attachments") {
            for slots in entries(&mut skins)? {
                for attachments in entries(slots)? {
                    for t in entries(attachments)? {
                        object(t, &["deform"])?;
                        let mut deform = t
                            .get_mut("deform")
                            .ok_or("Expected deformation timeline")?
                            .take();
                        relative_deform(&mut deform)?;
                        *t = deform;
                    }
                }
            }
            if a.insert("deform".into(), skins).is_some() {
                return Err("Ambiguous deformation layout".into());
            }
        } else if let Some(skins) = a.get_mut("deform") {
            for slots in entries(skins)? {
                for attachments in entries(slots)? {
                    for t in entries(attachments)? {
                        relative_deform(t)?
                    }
                }
            }
        }
        for k in ["ik", "transform"] {
            if let Some(constraints) = a.get_mut(k) {
                for keys in entries(constraints)? {
                    let mut previous = -1;
                    for key in keys.as_array_mut().ok_or("Invalid constraint timeline")? {
                        next_tick(key, &mut previous)?;
                        if k == "transform" {
                            mixes(key)?
                        } else if !key.is_object() {
                            return Err("Invalid IK key".into());
                        } else if key.get("bendPositive").is_none() {
                            key["bendPositive"] = true.into();
                        }
                        if key.get("curve").is_some_and(|v| v != "stepped") {
                            return Err("Use linear or stepped keys for 4.x constraints".into());
                        }
                    }
                }
            }
        }
        all.insert(name.clone(), Json::Object(tracks));
    }
    Ok(all)
}
fn relative_deform(v: &mut Json) -> Result<()> {
    let frames = v.as_array_mut().ok_or("Invalid deform timeline")?;
    for i in 0..frames.len() {
        if frames[i].get("curve").is_none() {
            continue;
        }
        let c = absolute(frames, i, 0, 1, [0., 1.])?;
        if let Curve::Bezier {
            outgoing: [x, y],
            incoming: [u, v],
        } = c
        {
            frames[i]["curve"] = Json::from([x, y, u, v]);
        }
    }
    Ok(())
}
fn absolute(
    frames: &[Json],
    i: usize,
    component: usize,
    width: usize,
    range: [f64; 2],
) -> Result<Curve> {
    let Some(c) = frames[i].get("curve") else {
        return Ok(Curve::Linear);
    };
    if c == "stepped" {
        return Ok(Curve::Step);
    }
    let controls = c
        .as_array()
        .filter(|v| v.len() == 4 * width)
        .ok_or("Expected four absolute curve coordinates per component")?;
    let t = number(&frames[i], "time", 0.)?;
    let dt = number(frames.get(i + 1).ok_or("Curve on final key")?, "time", 0.)? - t;
    if dt <= 0. {
        return Err("Non-increasing curve times".into());
    }
    let mut values = [0.; 4];
    for (a, b) in values.iter_mut().zip(&controls[component * 4..]) {
        *a = b.as_f64().ok_or("Invalid curve number")?
    }
    let [x, y, u, v] = values;
    if !(t..=t + dt).contains(&x) || u < x || u > t + dt {
        return Err("Non-monotone curve time".into());
    }
    let [start, end] = range;
    if start == end {
        if (y - start).abs() > 1e-6 || (v - start).abs() > 1e-6 {
            return Err("Excursion between equal values needs an intermediate key".into());
        }
        return Ok(Curve::Linear);
    }
    Ok(Curve::Bezier {
        outgoing: [(x - t) / dt, (y - start) / (end - start)],
        incoming: [(u - t) / dt, (v - start) / (end - start)],
    })
}
fn track(
    clip: &mut Clip,
    target: Target,
    frames: &[Json],
    first: usize,
    width: usize,
    indices: &[usize],
    mut read: impl FnMut(&Json) -> Result<Value>,
) -> Result<()> {
    let mut keys = vec![];
    let mut previous = -1;
    for f in frames {
        let tick = next_tick(f, &mut previous)?;
        clip.duration = clip.duration.max(tick);
        keys.push(Key {
            id: KeyId::new(),
            tick,
            value: read(f)?,
            curve: Curve::Linear,
            automatic: Default::default(),
            components: Default::default(),
        });
    }
    for i in 0..keys.len() {
        for (j, &idx) in indices.iter().enumerate() {
            let a = keys[i].value.component(idx).ok_or("Invalid curve target")?;
            let b = keys
                .get(i + 1)
                .and_then(|k| k.value.component(idx))
                .unwrap_or(a);
            let curve = absolute(frames, i, first + j, width, [a, b])?;
            if j == 0 {
                keys[i].curve = curve
            } else if keys[i].curve != curve {
                keys[i].components.insert(idx, curve);
            }
        }
    }
    clip.tracks.push(Track {
        id: TrackId::new(),
        target,
        keys,
    });
    Ok(())
}

pub(super) fn has_partial_tint(source: &Json) -> bool {
    source
        .get("slots")
        .and_then(Json::as_object)
        .is_some_and(|slots| {
            slots.values().any(|tracks| {
                let rgb = tracks.get("rgb").is_some() || tracks.get("rgb2").is_some();
                rgb != tracks.get("alpha").is_some()
            })
        })
}

// A native tint track owns all four components. Equal time grids let us
// preserve the separate alpha curve without baking or retiming either track.
fn combine_tint(name: &str, light: &mut Track, alpha: Track) -> Result<()> {
    if light.keys.len() != alpha.keys.len()
        || light
            .keys
            .iter()
            .zip(&alpha.keys)
            .any(|(a, b)| a.tick != b.tick)
    {
        return Err(format!(
            "Slot '{name}' has different RGB and alpha key times. Align both timelines before import"
        ));
    }
    for (key, opacity) in light.keys.iter_mut().zip(alpha.keys) {
        key.value
            .set_component(3, opacity.value.component(3).ok_or("Missing alpha value")?)?;
        let curve = opacity.curve_for(3);
        if curve != key.curve {
            key.components.insert(3, curve);
        }
    }
    Ok(())
}

pub(super) fn timelines(
    clip: &mut Clip,
    source: &Json,
    bones: &BTreeMap<String, BoneId>,
    slots: &BTreeMap<String, SlotId>,
    ids: &Attachments,
    setup: &[Slot],
) -> Result<()> {
    use Channel::*;
    for (name, tracks) in table(source, "bones")? {
        let bone = *bones
            .get(name)
            .ok_or_else(|| format!("Unknown bone '{name}'"))?;
        for (kind, values) in tracks.as_object().ok_or("Invalid bone timeline")? {
            let channels: &[Channel] = match kind.as_str() {
                "rotate" => &[Rotation],
                "translate" => &[X, Y],
                "scale" => &[ScaleX, ScaleY],
                "shear" => &[ShearX, ShearY],
                "translatex" => &[X],
                "translatey" => &[Y],
                "scalex" => &[ScaleX],
                "scaley" => &[ScaleY],
                "shearx" => &[ShearX],
                "sheary" => &[ShearY],
                _ => return Err(format!("Unsupported 4.x bone timeline '{kind}'")),
            };
            let frames = values.as_array().ok_or("Expected timeline array")?;
            for (j, &channel) in channels.iter().enumerate() {
                track(
                    clip,
                    Target::Bone { bone, channel },
                    frames,
                    j,
                    channels.len(),
                    &[0],
                    |v| {
                        let field = if channels.len() == 1 {
                            object(v, &["time", "value", "curve"])?;
                            "value"
                        } else {
                            object(v, &["time", "x", "y", "curve"])?;
                            ["x", "y"][j]
                        };
                        Ok(Value::Scalar(number(v, field, channel.identity())?))
                    },
                )?;
            }
        }
    }
    let colors: BTreeMap<_, _> = setup.iter().map(|s| (s.id, s.color)).collect();
    for (name, tracks) in table(source, "slots")? {
        let slot = *slots
            .get(name)
            .ok_or_else(|| format!("Unknown slot '{name}'"))?;
        let tracks = tracks.as_object().ok_or("Invalid slot timelines")?;
        let light_count = ["rgb", "rgb2", "rgba", "rgba2"]
            .iter()
            .filter(|&&kind| tracks.contains_key(kind))
            .count();
        if light_count > 1
            || (tracks.contains_key("alpha")
                && (tracks.contains_key("rgba") || tracks.contains_key("rgba2")))
        {
            return Err(format!("Overlapping tint channels in slot '{name}'"));
        }
        let (mut alpha, mut light) = (None, None);
        for (kind, values) in tracks {
            let frames = values.as_array().ok_or("Expected slot timeline array")?;
            let (count, dark) = match kind.as_str() {
                "attachment" => {
                    append_track(clip, Target::Attachment { slot }, frames, |v| {
                        object(v, &["time", "name"])?;
                        Ok(Value::Attachment(attachment_id(v, "name", slot, ids)?))
                    })?;
                    continue;
                }
                "alpha" => {
                    alpha = Some(clip.tracks.len());
                    track(clip, Target::Tint { slot }, frames, 0, 1, &[3], |v| {
                        object(v, &["time", "value", "curve"])?;
                        let mut c = colors[&slot];
                        c[3] = number(v, "value", 0.)?;
                        Ok(Value::Color(c))
                    })?;
                    continue;
                }
                "rgba" => (4, false),
                "rgb" => (3, false),
                "rgba2" => (4, true),
                "rgb2" => (3, true),
                _ => return Err(format!("Unsupported 4.x slot timeline '{kind}'")),
            };
            let total = count + if dark { 3 } else { 0 };
            light = Some(clip.tracks.len());
            track(
                clip,
                Target::Tint { slot },
                frames,
                0,
                total,
                &[0, 1, 2, 3][..count],
                |v| {
                    let field = if dark {
                        object(v, &["time", "light", "dark", "curve"])?;
                        "light"
                    } else {
                        object(v, &["time", "color", "curve"])?;
                        "color"
                    };
                    let value = text(v, field, "")?;
                    if value.len() != count * 2 {
                        return Err("Mismatched light tint component count".into());
                    }
                    let mut c = hex_color(value)?;
                    if count == 3 {
                        c[3] = colors[&slot][3]
                    }
                    Ok(Value::Color(c))
                },
            )?;
            if dark {
                track(
                    clip,
                    Target::Dark { slot },
                    frames,
                    count,
                    total,
                    &[0, 1, 2],
                    |v| {
                        let c = text(v, "dark", "")?;
                        if c.len() != 6 {
                            return Err("Expected a dark RGB tint".into());
                        }
                        Ok(Value::Color(hex_color(c)?))
                    },
                )?;
            }
        }
        if let (Some(light), Some(alpha)) = (light, alpha) {
            let opacity = clip.tracks.remove(alpha);
            let light = light - usize::from(alpha < light);
            combine_tint(name, &mut clip.tracks[light], opacity)?;
        }
    }
    Ok(())
}
