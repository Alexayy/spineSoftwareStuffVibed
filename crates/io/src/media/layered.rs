//! Photoshop v1, RGB8. One frame per full-canvas layer. This streams raw
//! channel planes so that the exporter never buffers the entire layered file.
use super::*;

pub(super) fn encode(seq: &Sequence<'_>, path: &Path) -> Result<()> {
    let n = seq.ticks.len();
    let w = seq.camera.width;
    let h = seq.camera.height;
    let bytes = w * h;
    let mut records = Vec::new();
    records.extend((-(n as i16)).to_be_bytes()); // composite has transparency
    for (i, tick) in seq.ticks.iter().enumerate() {
        for v in [0, 0, h, w] {
            records.extend(v.to_be_bytes());
        }
        records.extend(4u16.to_be_bytes());
        for id in [-1i16, 0, 1, 2] {
            records.extend(id.to_be_bytes());
            records.extend((bytes + 2).to_be_bytes());
        }
        records.extend(b"8BIMnorm");
        records.extend([255, 0, if i == 0 { 0 } else { 2 }, 0]);
        let name = format!("Frame {i:04}  tick {tick}");
        let padded = (name.len() + 1).next_multiple_of(4);
        records.extend((8 + padded as u32).to_be_bytes());
        records.extend([0; 8]);
        records.push(name.len() as u8);
        records.extend(name.as_bytes());
        records.resize(records.len() + padded - 1 - name.len(), 0);
    }
    let layer_size = records.len() as u64 + (u64::from(bytes) + 2) * 4 * n as u64;
    if layer_size + 4 * u64::from(bytes) + 48 > crate::MAX_PSD_BYTES as u64 {
        return Err("Layered PSD exceeds 128 MiB. Use fewer or smaller frames".into());
    }
    let mut out = BufWriter::new(fs::File::create_new(path).map_err(error)?);
    let mut header = b"8BPS".to_vec();
    header.extend(1u16.to_be_bytes());
    header.extend([0; 6]);
    header.extend(4u16.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend(w.to_be_bytes());
    header.extend(8u16.to_be_bytes());
    header.extend(3u16.to_be_bytes());
    header.extend([0; 8]);
    header.extend((layer_size as u32 + 8).to_be_bytes());
    header.extend((layer_size as u32).to_be_bytes());
    out.write_all(&header)
        .and_then(|_| out.write_all(&records))
        .map_err(error)?;
    let mut plane = Vec::with_capacity(bytes as usize);
    let first = seq.frame(0)?;
    for i in 0..n {
        let next;
        let frame = if i == 0 {
            &first
        } else {
            next = seq.frame(i)?;
            &next
        };
        for k in [3, 0, 1, 2] {
            plane.clear();
            plane.extend(frame.pixels().map(|p| p[k]));
            out.write_all(&[0, 0])
                .and_then(|_| out.write_all(&plane))
                .map_err(error)?;
        }
    }
    out.write_all(&[0; 6]).map_err(error)?; // empty global mask, raw composite
    for k in 0..4 {
        plane.clear();
        plane.extend(first.pixels().map(|p| p[k]));
        out.write_all(&plane).map_err(error)?;
    }
    out.flush().map_err(error)
}
