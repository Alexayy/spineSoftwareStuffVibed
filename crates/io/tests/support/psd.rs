//! Synthetic two-layer PSD with four plane codecs and Unicode metadata.
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;

fn block(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    out.extend(bytes);
}
fn zip(values: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(vec![], Compression::default());
    z.write_all(values).unwrap();
    z.finish().unwrap()
}
pub fn fixture() -> Vec<u8> {
    let mut out = b"8BPS\0\x01".to_vec();
    out.extend([0; 6]);
    out.extend(4u16.to_be_bytes());
    out.extend(8u32.to_be_bytes());
    out.extend(12u32.to_be_bytes());
    out.extend([0, 8, 0, 3]);
    out.extend([0; 8]);
    let mut records = (-2i16).to_be_bytes().to_vec();
    let mut pixels = vec![];
    for (i, (left, top)) in [(1i32, 2i32), (8, 5)].into_iter().enumerate() {
        for bound in [top, left, top + 2, left + 2] {
            records.extend(bound.to_be_bytes())
        }
        records.extend(4u16.to_be_bytes());
        let channels = [
            (0i16, vec![10 + i as u8, 11, 12, 13]),
            (1, vec![0, 2, 0, 3, 255, 80, 1, 10, 25]),
            (2, zip(&[100, 120, 140, 160])),
            (-1, zip(&[250, 11, 0, 255])),
        ];
        for (codec, (id, data)) in channels.into_iter().enumerate() {
            records.extend(id.to_be_bytes());
            records.extend((data.len() as u32 + 2).to_be_bytes());
            pixels.extend((codec as u16).to_be_bytes());
            pixels.extend(data);
        }
        records.extend(if i == 0 { b"8BIMnorm" } else { b"8BIMmul " });
        records.extend([if i == 0 { 255 } else { 128 }, i as u8, (2 * i) as u8, 0]);
        let mut extra = vec![0; 8];
        extra.extend([3, b'S', b'k', b'y']);
        if i == 1 {
            extra.extend(b"8BIMluni");
            let mut name = 4u32.to_be_bytes().to_vec();
            for c in "Žuta".encode_utf16() {
                name.extend(c.to_be_bytes())
            }
            block(&mut extra, &name);
        }
        block(&mut records, &extra);
    }
    records.extend(pixels);
    if !records.len().is_multiple_of(2) {
        records.push(0)
    }
    let mut section = vec![];
    block(&mut section, &records);
    section.extend([0; 4]);
    block(&mut out, &section);
    out.extend([0; 2 + 8 * 12 * 4]); // Raw composite, explicitly unused by the importer.
    out
}
