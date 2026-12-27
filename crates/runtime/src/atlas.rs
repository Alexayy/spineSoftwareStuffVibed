use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Atlas {
    pub version: u32,
    pub alpha: String,
    pub sampling: String,
    pub color_space: String,
    pub pages: Vec<Page>,
    pub regions: Vec<Region>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub asset: AssetId,
    pub name: String,
    pub page: usize,
    /// Top-left pixel, stored width and height after optional rotation.
    pub rect: [u32; 4],
    pub original: [u32; 2],
    pub trim: [u32; 2],
    pub clockwise: bool,
}

fn charge(budget: &mut u64, w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err("Invalid texture dimensions".into());
    }
    *budget = budget
        .checked_sub(u64::from(w) * u64::from(h))
        .ok_or("Too many texture pixels")?;
    Ok(())
}

impl Atlas {
    pub fn read(&self, path: &Path) -> Result<Vec<Asset>> {
        if self.version != VERSION
            || self.alpha != "straight"
            || self.sampling != "nearest"
            || self.color_space != "sRGB"
        {
            return Err("Unsupported texture atlas format".into());
        }
        if self.pages.len() > 1024 || self.regions.len() > 16384 {
            return Err("Atlas count exceeds limits".into());
        }
        let mut pages = Vec::new();
        let mut budget = MAX_PIXELS * 2;
        for (i, page) in self.pages.iter().enumerate() {
            if page.file != format!("page-{i:04}.png") {
                return Err("Invalid atlas page path".into());
            }
            charge(&mut budget, page.width, page.height)?;
            let bytes = checked(&path.join(&page.file), MAX_PAGE, &page.sha256)?;
            let image = decode(&bytes, ImageFormat::Png)?;
            if image.dimensions() != (page.width, page.height) {
                return Err("Atlas page size mismatch".into());
            }
            pages.push(image);
        }
        let mut budget = MAX_PIXELS;
        self.regions
            .iter()
            .map(|r| {
                let image = pages.get(r.page).ok_or("Missing atlas page")?;
                let [w, h] = r.original;
                charge(&mut budget, w, h)?;
                let [x, y, rw, rh] = r.rect;
                let [tx, ty] = r.trim;
                let (uw, uh) = if r.clockwise { (rh, rw) } else { (rw, rh) };
                if rw == 0
                    || rh == 0
                    || x.saturating_add(rw) > image.width()
                    || y.saturating_add(rh) > image.height()
                    || tx.saturating_add(uw) > w
                    || ty.saturating_add(uh) > h
                {
                    return Err("Invalid atlas rectangle".into());
                }
                let mut out = RgbaImage::new(w, h);
                for j in 0..uh {
                    for i in 0..uw {
                        let (px, py) = if r.clockwise {
                            (x + uh - 1 - j, y + i)
                        } else {
                            (x + i, y + j)
                        };
                        out.put_pixel(tx + i, ty + j, *image.get_pixel(px, py));
                    }
                }
                Ok(Asset {
                    id: r.asset,
                    name: r.name.clone(),
                    width: w,
                    height: h,
                    pixels: out.into_raw().into(),
                })
            })
            .collect()
    }
}
