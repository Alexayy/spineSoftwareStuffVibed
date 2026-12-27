//! Keep the Vulkan device off the document model. All GTK windows on the UI
//! thread share one device. Offline exports always use the reference rasterizer.
use luma_core::{Pose, Project, Result};
use luma_gpu::Renderer;
use luma_io::Camera;
use std::{cell::RefCell, sync::mpsc};

enum Backend {
    Cpu,
    Loading(mpsc::Receiver<Result<Renderer>>),
    Vulkan(Box<Renderer>),
}
thread_local! {static BACKEND:RefCell<Backend>=const{RefCell::new(Backend::Cpu)};}

pub fn start() {
    let preference = std::env::var("LUMA_RENDERER").unwrap_or_default();
    if preference == "cpu" {
        return;
    }
    let (tx, rx) = mpsc::channel();
    BACKEND.set(Backend::Loading(rx));
    std::thread::spawn(move || {
        let _ = tx.send(Renderer::new(preference == "vulkan"));
    });
}

pub fn poll() -> bool {
    BACKEND.with_borrow_mut(|b| {
        let Backend::Loading(rx) = b else {
            return false;
        };
        *b = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Backend::Cpu,
            Ok(Err(reason)) => {
                eprintln!("Using CPU renderer. {reason}");
                Backend::Cpu
            }
            Ok(Ok(gpu)) => {
                eprintln!("Vulkan viewport on {}", gpu.name);
                Backend::Vulkan(Box::new(gpu))
            }
        };
        true
    })
}
pub fn name() -> &'static str {
    BACKEND.with_borrow(|b| match b {
        Backend::Vulkan(_) => "Vulkan",
        _ => "CPU",
    })
}
pub fn rgba(p: &Project, pose: &Pose, cam: Camera) -> Result<Vec<u8>> {
    BACKEND.with_borrow_mut(|b| {
        if let Backend::Vulkan(gpu) = b {
            match gpu.render(p, pose, cam) {
                Ok(out) => return Ok(out),
                Err(e) => {
                    eprintln!("Switching viewport to CPU. {e}");
                    *b = Backend::Cpu;
                }
            }
        }
        luma_io::render(p, pose, cam).map(|i| i.into_raw())
    })
}
