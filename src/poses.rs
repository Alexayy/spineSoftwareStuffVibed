//! Named snapshots in a window can be reused across all of its rigs and clips.
use crate::{
    Shared,
    panels::*,
    session::{Request, State},
};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::pose;
use std::collections::{BTreeMap, BTreeSet};

pub struct Library {
    pub mix: f64,
    items: BTreeMap<String, Vec<u8>>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            mix: 1.,
            items: BTreeMap::new(),
        }
    }
}
pub fn selection(s: &State) -> BTreeSet<BoneId> {
    let mut set = s.view.extra.clone();
    set.insert(s.bone);
    set
}
fn capture(s: &mut State, name: &str) -> Result<()> {
    if s.library.items.len() >= 64
        || name.is_empty()
        || name.len() > 80
        || s.library.items.contains_key(name)
    {
        return Err("Use a unique pose name up to 80 bytes. Limit 64 poses per window".into());
    }
    let bytes = pose::export_subset(s.source().rig(s.rig)?, s.clip, s.tick, Some(&selection(s)))?;
    s.library.items.insert(name.to_owned(), bytes);
    s.refresh();
    Ok(())
}
fn apply(s: &mut State, name: &str) -> Result<()> {
    let data = s.library.items.get(name).ok_or("Missing pose")?;
    let edits = pose::import_blended(
        s.rig(),
        s.clip.ok_or("Select an animation")?,
        s.tick,
        data,
        s.library.mix,
    )?;
    if edits.iter().any(
        |e| matches!(e,luma_document::Command::SetKey{bone,..} if s.view.locked.contains(bone)),
    ) {
        return Err("Pose includes locked bones".into());
    }
    s.apply(&edits)
}
pub fn controls(panel: &Panel, st: &Shared, s: &State) {
    let b = crate::file_button(panel, st, "Save selected bones", Request::SaveSelection);
    b.set_tooltip_text(Some(
        "Capture selected local transforms and retain the parent chain for validation",
    ));
    field(panel, st, "Pose mix", &s.library.mix.to_string(), |s, v| {
        let n = v.parse::<f64>().map_err(|_| "Enter a pose mix in (0, 1]")?;
        if n <= 0. || n > 1. || !n.is_finite() {
            return Err("Enter a pose mix in (0, 1]".into());
        }
        s.library.mix = n;
        s.refresh();
        Ok(())
    });
    field(panel, st, "Pin pose", "", capture);
    for name in s.library.items.keys() {
        let line = row();
        let key = name.clone();
        let b = button(&line, st, "", move |s| apply(s, &key));
        b.set_hexpand(true);
        b.set_child(Some(&text(name)));
        b.set_sensitive(s.clip.is_some());
        let key = name.clone();
        button(&line, st, "×", move |s| {
            s.library.items.remove(&key);
            s.refresh();
            Ok(())
        });
        panel.append(&line);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_pose_validates_ancestors_without_keying_them() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.seek(FRAME * 30);
        let t = s.transform();
        capture(&mut s, "raised")?;
        s.seek(FRAME * 10);
        let now = s.transform();
        s.library.mix = 0.5;
        let before = s.doc.project().clone();
        apply(&mut s, "raised")?;
        assert!((s.transform().rotation - (now.rotation + t.rotation) * 0.5).abs() < 1e-9);
        let tracks = s
            .clip()
            .unwrap()
            .tracks
            .iter()
            .filter(|t| t.keys.iter().any(|k| k.tick == 10 * FRAME))
            .collect::<Vec<_>>();
        assert_eq!(tracks.len(), 7);
        assert!(
            tracks
                .iter()
                .all(|t| matches!(t.target,Target::Bone{bone,..} if bone==s.bone))
        );
        s.history(false)?;
        assert_eq!(&before, s.doc.project());
        Ok(())
    }
}
