//! Optional Vulkan backend for Luma's evaluated draw packets. Geometry is
//! binned into 16 px tiles without reordering transparent draws.
use luma_core::*;
use luma_io::Camera;
use std::{
    sync::{Arc, Weak, mpsc},
    time::Duration,
};
use wgpu::util::DeviceExt;

const MAX_WORDS: usize = 16 * 1024 * 1024;
const SIDE: u32 = 16;
struct Texture {
    pixels: Weak<Vec<u8>>,
    id: AssetId,
    offset: u32,
}
struct Textures {
    buffer: wgpu::Buffer,
    items: Vec<Texture>,
}
impl Textures {
    fn matches(&self, p: &Project) -> bool {
        self.items.len() == p.assets.len()
            && self
                .items
                .iter()
                .zip(&p.assets)
                .all(|(a, b)| a.id == b.id && Weak::ptr_eq(&a.pixels, &Arc::downgrade(&b.pixels)))
    }
    fn upload(device: &wgpu::Device, p: &Project) -> Result<Self> {
        let mut bytes = vec![];
        let mut items = vec![];
        for a in &p.assets {
            a.validate()?;
            if bytes.len() + a.pixels.len() > MAX_WORDS * 4 {
                return Err("Texture cache over 64 MiB".into());
            }
            items.push(Texture {
                pixels: Arc::downgrade(&a.pixels),
                id: a.id,
                offset: (bytes.len() / 4) as u32,
            });
            bytes.extend_from_slice(&a.pixels);
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Luma texture cache"),
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });
        Ok(Self { buffer, items })
    }
}

fn scene(p: &Project, pose: &Pose, cam: Camera, assets: &Textures) -> Result<Vec<u32>> {
    let (cols, rows) = (cam.width.div_ceil(SIDE), cam.height.div_ceil(SIDE));
    let mut bins = vec![Vec::new(); (cols * rows) as usize];
    let mut out = vec![0u32; 4 + bins.len()];
    out[..3].copy_from_slice(&[cam.width, cam.height, cols]);
    let mut remaining = 1_000_000usize;
    let mut work = 512 * 1024 * 1024u64;
    let f = |n: f64| (n as f32).to_bits();
    for d in &pose.draws {
        let i = assets
            .items
            .iter()
            .position(|a| a.id == d.asset)
            .ok_or("Missing texture")?;
        let a = &p.assets[i];
        let draw = out.len() as u32;
        if d.vertices.len() != d.uvs.len() || !d.indices.len().is_multiple_of(3) {
            return Err("Invalid triangles".into());
        }
        let blend = match d.blend {
            Blend::Normal => 0,
            Blend::Add => 1,
            Blend::Multiply => 2,
            Blend::Screen => 3,
        };
        out.extend([assets.items[i].offset, a.width, a.height, blend]);
        out.extend(d.color.map(f));
        out.extend(d.dark.map(f));
        out.push(d.clips.len() as u32);
        let mut mask_cost = 1;
        for poly in &d.clips {
            if poly.len() < 3 || poly.len() > 4096 || out.len() + poly.len() * 2 + 1 > MAX_WORDS {
                return Err("Invalid or oversized mask".into());
            }
            out.push(poly.len() as u32);
            mask_cost += poly.len() as u64;
            for v in poly {
                out.extend(cam.screen(*v).map(f));
            }
        }
        let points = d
            .vertices
            .iter()
            .map(|v| cam.screen(*v).map(|x| (x * 256.).round() / 256.))
            .collect::<Vec<_>>();
        if points
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e6)
        {
            return Err("GPU coordinate range exceeded".into());
        }
        for tri in d.indices.as_chunks::<3>().0 {
            let mut indices = tri.map(|n| n as usize);
            if indices.iter().any(|&n| n >= points.len()) {
                return Err("Invalid vertex".into());
            }
            let [a, b, c] = indices.map(|n| points[n]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area == 0. {
                continue;
            }
            if area < 0. {
                indices.swap(1, 2)
            }
            let span = |axis: usize, limit: u32| {
                let lo = (a[axis].min(b[axis]).min(c[axis]) as u32) / SIDE;
                let hi = (a[axis].max(b[axis]).max(c[axis]).ceil() as u32)
                    .div_ceil(SIDE)
                    .min(limit);
                lo..hi
            };
            let xs = span(0, cols);
            let ys = span(1, rows);
            if xs.is_empty() || ys.is_empty() {
                continue;
            }
            let n = xs.len() * ys.len();
            remaining = remaining
                .checked_sub(n)
                .ok_or("Triangle tile budget exceeded")?;
            work = work
                .checked_sub((n as u64 * 256).saturating_mul(mask_cost))
                .ok_or("GPU work budget exceeded")?;
            if out.len() + 13 > MAX_WORDS {
                return Err("Scene too large".into());
            }
            let offset = out.len() as u32;
            out.push(draw);
            for j in indices {
                out.extend(points[j].map(f));
                out.extend(d.uvs[j].map(f));
            }
            for y in ys {
                for x in xs.clone() {
                    bins[(y * cols + x) as usize].push(offset);
                }
            }
        }
    }
    let end = 3 + bins.len();
    for (i, bin) in bins.into_iter().enumerate() {
        out[3 + i] = out.len() as u32;
        out.extend(bin);
    }
    out[end] = out.len() as u32;
    if out.len() > MAX_WORDS {
        return Err("Scene over 64 MiB".into());
    }
    Ok(out)
}
struct Buffers {
    size: u64,
    pixels: wgpu::Buffer,
    read: wgpu::Buffer,
}
pub struct Renderer {
    pub name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    textures: Option<Textures>,
    targets: Option<Buffers>,
}
impl Renderer {
    pub fn new(allow_software: bool) -> Result<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|e| e.to_string())?;
        let info = adapter.get_info();
        if !allow_software && info.device_type == wgpu::DeviceType::Cpu {
            return Err("Software Vulkan device".into());
        }
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| e.to_string())?;
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::include_wgsl!("composite.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Luma tile compositing"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(e) = pollster::block_on(device.pop_error_scope()) {
            return Err(e.to_string());
        }
        Ok(Self {
            name: info.name,
            device,
            queue,
            pipeline,
            textures: None,
            targets: None,
        })
    }
    pub fn render(&mut self, p: &Project, pose: &Pose, cam: Camera) -> Result<Vec<u8>> {
        use wgpu::BufferUsages as Usage;
        let (w, h) = (cam.width, cam.height);
        if w == 0
            || h == 0
            || w > 16384
            || h > 16384
            || w as u64 * h as u64 > MAX_WORDS as u64
            || !cam.zoom.is_finite()
            || cam.center.iter().any(|v| !v.is_finite())
            || cam.zoom <= 0.
        {
            return Err("GPU frame dimensions out of range".into());
        }
        let size = w as u64 * h as u64 * 4;
        if pose.draws.is_empty() {
            return Ok(vec![0; size as usize]);
        }
        if p.assets.is_empty() {
            return Err("Missing textures".into());
        }
        if self.textures.as_ref().is_none_or(|t| !t.matches(p)) {
            self.textures = Some(Textures::upload(&self.device, p)?);
        }
        let tex = self.textures.as_ref().unwrap();
        let data = scene(p, pose, cam, tex)?;
        let frame = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Luma geometry"),
                contents: bytemuck::cast_slice(&data),
                usage: Usage::STORAGE,
            });
        if self.targets.as_ref().is_none_or(|b| b.size != size) {
            let buffer = |usage| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            self.targets = Some(Buffers {
                size,
                pixels: buffer(Usage::STORAGE | Usage::COPY_SRC),
                read: buffer(Usage::MAP_READ | Usage::COPY_DST),
            });
        }
        let targets = self.targets.as_ref().unwrap();
        let buffers = [&frame, &tex.buffer, &targets.pixels];
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &std::array::from_fn::<_, 3, _>(|i| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: buffers[i].as_entire_binding(),
            }),
        });
        let mut commands = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = commands.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        commands.copy_buffer_to_buffer(&targets.pixels, 0, &targets.read, 0, size);
        let index = self.queue.submit([commands.finish()]);
        let (tx, rx) = mpsc::sync_channel(1);
        targets
            .read
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(Duration::from_secs(3)),
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(1))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let bytes = targets.read.slice(..).get_mapped_range().to_vec();
        targets.read.unmap();
        Ok(bytes)
    }
}
