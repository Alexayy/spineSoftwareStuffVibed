//! Fixture captured from the first 0.1.0 Linux CLI, before audio existed.
use luma_core::*;
use luma_io::*;
use std::fs;
#[test]
fn legacy_project_migrates_deterministically_preserving_every_pixel() -> Result<()> {
    let temp = std::env::temp_dir().join(ProjectId::new().to_string());
    fs::create_dir(&temp).unwrap();
    let input = include_bytes!("fixtures/beacon-v1.rigproj");
    let src = temp.join("original.rigproj");
    let dest = temp.join("next.rigproj");
    fs::write(&src, input).unwrap();
    let check = migrate(&src, &dest, true)?;
    assert_eq!((check.from, check.to), (1, 2));
    assert!(!dest.exists());
    let actual = migrate(&src, &dest, false)?;
    assert_eq!(check.sha256, actual.sha256);
    assert_eq!(fs::read(&src).unwrap(), input);
    assert!(migrate(&src, &dest, false).is_err());
    let (p, r) = load(&dest)?;
    assert_eq!((p.clone(), r), load(&src)?);
    let rig = &p.rigs[0];
    let pose = rig.sample(Some(rig.clips[0].id), 30000, None)?;
    let pixels = render(&p, &pose, Camera::fit(&pose, 192, 192))?;
    let old = image::load_from_memory(include_bytes!("fixtures/beacon-v1-frame.png"))
        .unwrap()
        .into_rgba8();
    assert!(pixels == old, "Original rendered frame changed");
    let again = temp.join("again.rigproj");
    assert_eq!(migrate(&dest, &again, false)?.sha256, actual.sha256);
    save_checked_snapshot(&src, &p, r, r, &p)?;
    assert_eq!(fs::read(temp.join("original.rigproj.bak")).unwrap(), input);
    fs::remove_dir_all(temp).unwrap();
    Ok(())
}
