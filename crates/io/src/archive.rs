//! A deliberately strict subset of ZIP32. STORE only, one disk, no attributes,
//! comments, extras or descriptors. No entry ever becomes a filesystem path.
use luma_core::Result;
use std::collections::BTreeMap;
type Directory<'a> = BTreeMap<&'a str, &'a [u8]>;
pub const MAX_BYTES: usize = 336 << 20;
const MAX_ENTRIES: usize = 4099;
const LOCAL: u32 = 0x04034b50;
const CENTRAL: u32 = 0x02014b50;
const END: u32 = 0x06054b50;

fn word(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes())
}
fn dword(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes())
}

fn header(name: &str, data: &[u8], offset: usize, central: &mut Vec<u8>) -> Vec<u8> {
    let mut local = Vec::with_capacity(30 + name.len());
    dword(&mut local, LOCAL);
    for item in [20, 0, 0, 0, 33] {
        word(&mut local, item)
    }
    dword(&mut local, crc32fast::hash(data));
    dword(&mut local, data.len() as u32);
    dword(&mut local, data.len() as u32);
    word(&mut local, name.len() as u16);
    word(&mut local, 0);
    dword(central, CENTRAL);
    word(central, 20);
    central.extend_from_slice(&local[4..]);
    central.extend([0; 10]);
    dword(central, offset as u32);
    central.extend(name.as_bytes());
    local.extend(name.as_bytes());
    local
}
fn finish(central: &mut Vec<u8>, n: usize, start: usize) {
    let length = central.len();
    dword(central, END);
    dword(central, 0);
    word(central, n as u16);
    word(central, n as u16);
    dword(central, length as u32);
    dword(central, start as u32);
    word(central, 0);
}

pub fn encode(files: BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>> {
    let count = files.len();
    if count > MAX_ENTRIES {
        return Err("Project contains too many entries".into());
    }
    let mut archive = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        if name.len() > 128 || archive.len() + data.len() > MAX_BYTES {
            return Err("Project exceeds archive limit".into());
        }
        archive.extend(header(&name, &data, archive.len(), &mut central));
        archive.extend(data);
    }
    finish(&mut central, count, archive.len());
    if archive.len() + central.len() > MAX_BYTES {
        return Err("Project exceeds archive limit".into());
    }
    archive.extend(central);
    Ok(archive)
}

pub fn decode(data: &[u8]) -> Result<Directory<'_>> {
    if data.len() > MAX_BYTES {
        return Err("Project exceeds archive limit".into());
    }
    let mut files = Directory::new();
    let mut offset = 0;
    let mut central = vec![];
    while data[offset..].starts_with(&LOCAL.to_le_bytes()) {
        let local = data
            .get(offset..offset + 30)
            .ok_or("Truncated ZIP header")?;
        let size = u32::from_le_bytes(local[18..22].try_into().unwrap()) as usize;
        let len = u16::from_le_bytes(local[26..28].try_into().unwrap()) as usize;
        if len > 128 || files.len() >= MAX_ENTRIES || size > MAX_BYTES {
            return Err("ZIP limits exceeded".into());
        }
        let start = offset + 30 + len;
        let raw = data
            .get(offset + 30..start)
            .ok_or("Missing ZIP entry name")?;
        let name = std::str::from_utf8(raw).map_err(|_| "Invalid asset path")?;
        if name.split('/').any(|s| matches!(s, "" | "." | "..")) || name.contains(['\\', ':', '\0'])
        {
            return Err("Unsafe ZIP entry name".into());
        }
        let body = data
            .get(start..start + size)
            .ok_or("Missing ZIP entry data")?;
        if header(name, body, offset, &mut central) != data[offset..start] {
            return Err("Invalid ZIP checksum or unsupported ZIP features".into());
        }
        if files.insert(name, body).is_some() {
            return Err("Duplicate ZIP entry".into());
        }
        offset = start + size;
    }
    finish(&mut central, files.len(), offset);
    if files.is_empty() || central != data[offset..] {
        return Err("Invalid project ZIP directory".into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_traversal_corruption_and_every_truncation() {
        for path in ["../a", "/a", "a/./b", "a\\b", "A:/b"] {
            assert!(decode(&encode([(path.to_string(), vec![1])].into()).unwrap()).is_err());
        }
        let bytes = encode([("document.json".into(), vec![2, 3])].into()).unwrap();
        assert_eq!(decode(&bytes).unwrap()["document.json"], [2, 3]);
        for i in 0..bytes.len() {
            assert!(decode(&bytes[..i]).is_err());
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert!(decode(&bad).is_err());
        }
    }
}
