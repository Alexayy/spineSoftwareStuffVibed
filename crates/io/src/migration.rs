//! Reader v1 stored an ordered image list and an implicit 120 kHz clock.
//! V2 adds an explicit timebase and separates images from audio dependencies.
use super::*;
pub const PROJECT_SCHEMA: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetIndex {
    images: Vec<Entry>,
    stereo_pcm_48000: BTreeMap<String, u32>,
}
fn sounds(p: &Project) -> Result<BTreeMap<String, u32>> {
    let mut sounds = BTreeMap::new();
    for cue in p
        .rigs
        .iter()
        .flat_map(|r| &r.clips)
        .flat_map(|c| &c.events)
        .filter_map(|e| e.audio.as_ref())
    {
        if sounds
            .insert(cue.sha256.clone(), cue.frames)
            .is_some_and(|frames| frames != cue.frames)
            || sounds.len() > 4096
        {
            return Err("Invalid audio dependency index".into());
        }
    }
    Ok(sounds)
}
pub(super) fn index(p: &Project, images: Vec<Entry>) -> Result<Vec<u8>> {
    serde_json::to_vec(&AssetIndex {
        images,
        stereo_pcm_48000: sounds(p)?,
    })
    .map_err(|e| e.to_string())
}
pub(super) fn read_index(version: u32, p: &Project, data: &[u8]) -> Result<Vec<Entry>> {
    let assets = match version {
        1 => AssetIndex {
            images: serde_json::from_slice(data).map_err(|e| e.to_string())?,
            stereo_pcm_48000: BTreeMap::new(),
        },
        PROJECT_SCHEMA => serde_json::from_slice(data).map_err(|e| e.to_string())?,
        _ => return Err("Unknown project version".into()),
    };
    if sounds(p)? != assets.stereo_pcm_48000 {
        return Err("Audio dependencies disagree with clip events".into());
    }
    Ok(assets.images)
}
#[derive(Serialize, Debug)]
pub struct Migration {
    pub from: u32,
    pub to: u32,
    pub revision: u64,
    pub project_id: ProjectId,
    pub rigs: usize,
    pub images: usize,
    pub sounds: usize,
    pub bytes: usize,
    pub sha256: String,
}
/// Dry runs perform the complete encode/decode check. The source is read once,
/// and publication cannot replace an existing path, even through a hard link.
pub fn migrate(source: &Path, dest: &Path, dry_run: bool) -> Result<Migration> {
    if dest.extension().is_none_or(|e| e != "rigproj") || publish::exists(dest)? {
        return Err("Choose a new .rigproj destination".into());
    }
    let (p, revision, from) = read_project(&read_limited(source, archive::MAX_BYTES)?)?;
    let bytes = encode(&p, revision)?;
    if read_project(&bytes)? != (p.clone(), revision, PROJECT_SCHEMA) {
        return Err("Migration round trip changed the project".into());
    }
    let report = Migration {
        from,
        to: PROJECT_SCHEMA,
        revision,
        project_id: p.id,
        rigs: p.rigs.len(),
        images: p.assets.len(),
        sounds: sounds(&p)?.len(),
        bytes: bytes.len(),
        sha256: digest(&bytes),
    };
    if !dry_run {
        let _lock = publish::lock(dest)?;
        publish::bytes(dest, &bytes, false)?;
    }
    Ok(report)
}
