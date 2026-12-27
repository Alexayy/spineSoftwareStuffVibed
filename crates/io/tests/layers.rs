//! Synthetic two-layer 8-bit PSD exercising each supported plane codec.
#[path = "support/psd.rs"]
mod psd;
use luma_core::Blend;
use luma_io::import_psd_bytes;
use psd::fixture;

#[test]
fn raw_packbits_zip_and_predictor_layers_preserve_registration() {
    let file = fixture();
    let art = import_psd_bytes(&file).unwrap();
    assert_eq!(art.layers.len(), 2);
    let back = &art.layers[0];
    let front = &art.layers[1];
    assert_eq!(back.asset.name, "Sky");
    assert!(back.visible);
    assert_eq!(back.opacity, 1.);
    assert_eq!(back.center, [-4., 1.]);
    assert_eq!(front.center, [3., -2.]);
    assert_eq!(front.blend, Blend::Multiply);
    assert_eq!(front.asset.name, "Žuta");
    assert!(!front.visible);
    assert_eq!(front.opacity, 128. / 255.);
    assert_eq!(
        back.asset.pixels.as_slice(),
        [
            10, 80, 100, 250, 11, 80, 120, 5, 12, 10, 140, 0, 13, 25, 160, 255
        ]
    );
    assert_eq!(front.asset.pixels[0], 11);
    assert!(art.warnings.iter().any(|w| w.contains("clipping mask")));
}

#[test]
fn invalid_dimensions_overlong_runs_and_truncated_psd_are_rejected() {
    let file = fixture();
    let minimum = file.len() - (2 + 8 * 12 * 4);
    for i in 0..minimum {
        assert!(import_psd_bytes(&file[..i]).is_err());
    }
    let mut bad = file.clone();
    bad[5] = 2; // PSB
    assert!(import_psd_bytes(&bad).is_err());
    let mut bad = file.clone();
    bad[14..18].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(import_psd_bytes(&bad).is_err());
    let mut bad = file.clone();
    bad[42..44].copy_from_slice(&(-1025i16).to_be_bytes());
    assert!(import_psd_bytes(&bad).is_err());
    let mut bad = file.clone();
    bad[44..48].copy_from_slice(&i32::MIN.to_be_bytes());
    assert!(import_psd_bytes(&bad).is_err());
    let mut bad = file.clone();
    let index = bad
        .windows(5)
        .position(|s| s == [255, 80, 1, 10, 25])
        .unwrap();
    bad[index] = 129;
    assert!(import_psd_bytes(&bad).is_err());
    let mut bad = file;
    let index = bad.windows(2).position(|s| s == [120, 156]).unwrap();
    bad[index] = 0;
    assert!(import_psd_bytes(&bad).is_err());
}
