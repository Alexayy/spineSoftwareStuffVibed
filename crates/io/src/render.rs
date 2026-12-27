use image::{Rgba, RgbaImage};
use luma_core::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Camera {
    pub width: u32,
    pub height: u32,
    pub center: Point,
    pub zoom: f64,
}
impl Camera {
    pub fn screen(self, p: Point) -> Point {
        [
            (p[0] - self.center[0]) * self.zoom + f64::from(self.width) * 0.5,
            (self.center[1] - p[1]) * self.zoom + f64::from(self.height) * 0.5,
        ]
    }
    pub fn world(self, p: Point) -> Point {
        [
            (p[0] - f64::from(self.width) * 0.5) / self.zoom + self.center[0],
            (f64::from(self.height) * 0.5 - p[1]) / self.zoom + self.center[1],
        ]
    }
    pub fn fit(pose: &Pose, width: u32, height: u32) -> Self {
        let mut bounds = Bounds::default();
        bounds.include(pose);
        bounds.fit(width, height)
    }
}

pub(super) struct Bounds {
    min: Point,
    max: Point,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: [f64::INFINITY; 2],
            max: [f64::NEG_INFINITY; 2],
        }
    }
}
impl Bounds {
    pub fn include(&mut self, pose: &Pose) {
        for v in pose.draws.iter().flat_map(|d| &d.vertices) {
            for (i, &c) in v.iter().enumerate() {
                self.min[i] = self.min[i].min(c);
                self.max[i] = self.max[i].max(c);
            }
        }
    }
    pub fn fit(&self, width: u32, height: u32) -> Camera {
        if !self.min[0].is_finite() {
            return Camera {
                width,
                height,
                center: [0., 0.],
                zoom: 1.,
            };
        }
        let center = std::array::from_fn(|axis| (self.min[axis] + self.max[axis]) * 0.5);
        let zoom = (f64::from(width) / (self.max[0] - self.min[0]).max(1.))
            .min(f64::from(height) / (self.max[1] - self.min[1]).max(1.))
            * 0.9;
        Camera {
            width,
            height,
            center,
            zoom,
        }
    }
}

fn inside(p: Point, polygon: &[Point]) -> bool {
    let Some(mut a) = polygon.last().copied() else {
        return false;
    };
    let mut odd = false;
    for &b in polygon {
        if (b[1] > p[1]) != (a[1] > p[1])
            && p[0] < (a[0] - b[0]) * (p[1] - b[1]) / (a[1] - b[1]) + b[0]
        {
            odd = !odd;
        }
        a = b;
    }
    odd
}

/// Straight RGBA8 storage, source-over alpha, separable blend functions on the
/// overlap. The two outside terms preserve color where only one image exists.
fn composite(dest: &mut Rgba<u8>, src: &[u8], tint: [f64; 4], dark: [f64; 4], mode: Blend) {
    if src[3] == 0 || tint[3] == 0. {
        return;
    }
    let sa = f64::from(src[3]) * tint[3] / 255.;
    let da = f64::from(dest[3]) / 255.;
    let alpha = sa + da * (1. - sa);
    for i in 0..3 {
        let s = (f64::from(src[i]) * tint[i] + f64::from(255 - src[i]) * dark[i] * dark[3]) / 255.;
        let d = f64::from(dest[i]) / 255.;
        let blend = match mode {
            Blend::Normal => s,
            Blend::Add => (s + d).min(1.),
            Blend::Multiply => s * d,
            Blend::Screen => s + d - s * d,
        };
        dest[i] = ((sa * (1. - da) * s + da * (1. - sa) * d + sa * da * blend) * 255. / alpha)
            .round() as u8;
    }
    dest[3] = (alpha * 255.).round() as u8;
}

// Pixel-center sampling on an 8-bit subpixel grid with top-left edge ownership.
// Adjacent triangles sharing an edge cannot tint the same translucent pixel twice.
#[derive(Clone, Copy)]
struct Edge {
    a: Point,
    dx: f64,
    dy: f64,
    inclusive: bool,
}
impl Edge {
    fn new(a: Point, b: Point) -> Self {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        Self {
            a,
            dx,
            dy,
            inclusive: dy < 0. || (dy == 0. && dx > 0.),
        }
    }
    fn at(&self, p: Point) -> f64 {
        self.dx * (p[1] - self.a[1]) - self.dy * (p[0] - self.a[0])
    }
    fn covers(&self, n: f64) -> bool {
        n > 0. || (n == 0. && self.inclusive)
    }
}

/// Render at a multiple of the requested camera resolution, then average
/// premultiplied colors and return straight RGBA at the original dimensions.
/// The reference renderer applies its dimension and work limits to the large frame.
pub fn render_supersampled(
    project: &Project,
    pose: &Pose,
    camera: Camera,
    factor: u8,
) -> Result<RgbaImage> {
    match factor {
        1 => return render(project, pose, camera),
        2 | 4 => {}
        _ => return Err("Supersample must be 1, 2 or 4".into()),
    }
    let factor = u32::from(factor);
    let scale = |size: u32| {
        size.checked_mul(factor)
            .ok_or("Invalid camera or output dimensions")
    };
    let image = render(
        project,
        pose,
        Camera {
            width: scale(camera.width)?,
            height: scale(camera.height)?,
            zoom: camera.zoom * f64::from(factor),
            ..camera
        },
    )?;
    Ok(RgbaImage::from_fn(camera.width, camera.height, |x, y| {
        let mut c = [0u32; 4];
        for j in 0..factor {
            for i in 0..factor {
                let p = image.get_pixel(x * factor + i, y * factor + j);
                let alpha = u32::from(p[3]);
                for k in 0..3 {
                    c[k] += alpha * u32::from(p[k]);
                }
                c[3] += alpha;
            }
        }
        let n = factor * factor;
        let a = (c[3] + n / 2) / n;
        image::Rgba(std::array::from_fn(|k| {
            if k == 3 {
                a as u8
            } else if a == 0 {
                0
            } else {
                ((c[k] + c[3] / 2) / c[3]) as u8
            }
        }))
    }))
}

pub fn render(project: &Project, pose: &Pose, camera: Camera) -> Result<RgbaImage> {
    let Camera {
        width,
        height,
        zoom,
        center,
    } = camera;
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > 64 * 1024 * 1024
        || !zoom.is_finite()
        || zoom <= 0.
        || center.iter().any(|x| !x.is_finite())
    {
        return Err("Invalid camera or output dimensions".into());
    }
    let mut output = RgbaImage::new(width, height);
    let mut budget = 512u64 * 1024 * 1024;
    for draw in &pose.draws {
        let art = project
            .assets
            .iter()
            .find(|a| a.id == draw.asset)
            .ok_or("Missing texture")?;
        art.validate()?;
        if draw.uvs.len() != draw.vertices.len() || !draw.indices.len().is_multiple_of(3) {
            return Err("Malformed draw packet".into());
        }
        let points = draw
            .vertices
            .iter()
            .map(|v| camera.screen(*v).map(|x| (x * 256.).round() / 256.))
            .collect::<Vec<_>>();
        if points.iter().flatten().any(|n| !n.is_finite()) {
            return Err("Non-finite screen coordinates".into());
        }
        let masks = draw
            .clips
            .iter()
            .map(|poly| poly.iter().map(|v| camera.screen(*v)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let cost = masks.iter().map(|p| p.len() as u64).sum::<u64>() + 1;
        for face in draw.indices.as_chunks::<3>().0 {
            let [a, mut b, mut c] = [face[0] as usize, face[1] as usize, face[2] as usize];
            if a.max(b).max(c) >= points.len() {
                return Err("Draw triangle index out of range".into());
            }
            let area = Edge::new(points[a], points[b]).at(points[c]);
            if area == 0. {
                continue;
            }
            if area < 0. {
                std::mem::swap(&mut b, &mut c)
            }
            let (pa, pb, pc) = (points[a], points[b], points[c]);
            let (ta, tb, tc) = (draw.uvs[a], draw.uvs[b], draw.uvs[c]);
            let ab = Edge::new(pa, pb);
            let bc = Edge::new(pb, pc);
            let ca = Edge::new(pc, pa);
            let inv = 1. / area.abs();
            let min = [
                pa[0].min(pb[0]).min(pc[0]) as u32,
                pa[1].min(pb[1]).min(pc[1]) as u32,
            ];
            let max = [
                width.min(pa[0].max(pb[0]).max(pc[0]).ceil() as u32),
                height.min(pa[1].max(pb[1]).max(pc[1]).ceil() as u32),
            ];
            let work =
                u64::from(max[0].saturating_sub(min[0])) * u64::from(max[1].saturating_sub(min[1]));
            budget = budget
                .checked_sub(work.saturating_mul(cost))
                .ok_or("Raster work limit exceeded")?;
            for y in min[1]..max[1] {
                for x in min[0]..max[0] {
                    let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
                    let (u, v, w) = (bc.at(p), ca.at(p), ab.at(p));
                    if !bc.covers(u)
                        || !ca.covers(v)
                        || !ab.covers(w)
                        || masks.iter().any(|m| !inside(p, m))
                    {
                        continue;
                    }
                    let sample = |i: usize, n: u32| {
                        let coord = (u * ta[i] + v * tb[i] + w * tc[i]) * inv;
                        ((coord * f64::from(n)) as u32).min(n - 1)
                    };
                    let index =
                        ((sample(1, art.height) * art.width + sample(0, art.width)) * 4) as usize;
                    composite(
                        output.get_pixel_mut(x, y),
                        &art.pixels[index..index + 4],
                        draw.color,
                        draw.dark,
                        draw.blend,
                    );
                }
            }
        }
    }
    Ok(output)
}
