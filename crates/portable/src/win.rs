//! Single-window native studio. A modal system dialog may reenter the message
//! pump. Nested timers and input never borrow or mutate the active document.
mod tools;
use crate::{
    artwork::{SlotEdit, Stroke},
    graph::{Graph, Hit},
    recovery::Recovery,
};
use luma_document::{Command, mesh};
use tools::*;
mod native;
mod view;
use crate::model::Scene;
use luma_automation::LiveSession;
use luma_core::*;
use luma_document::Motion;
use luma_io::{Camera, Media};
use native::*;
use std::{
    cell::RefCell,
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};

thread_local! {static APP: RefCell<Option<Editor>>=const{RefCell::new(None)};}
const FILES: &str = "Luma projects\0*.rigproj\0All files\0*.*\0";
const NEW: usize = 1;
const OPEN: usize = 2;
const SAVE: usize = 3;
const COPY: usize = 4;
const DEMO: usize = 5;
const IMPORT: usize = 6;
const FRAME: usize = 7;
const EXPORT: usize = 8;
const UNDO: usize = 10;
const REDO: usize = 11;
const CHILD: usize = 12;
const NEW_CLIP: usize = 13;
const KEY: usize = 14;
const DELETE: usize = 15;
const PLAY: usize = 16;
const PREV: usize = 17;
const NEXT: usize = 18;
const BACK: usize = 19;
const FORWARD: usize = 20;
const FIT: usize = 21;
const BONES: usize = 22;
const RIG: usize = 23;
const SKIN: usize = 24;
const EASE: usize = 25;
const HELP: usize = 26;
const SETUP: usize = 27;
const MOTIONS: usize = 100;
const PUBLISH: usize = 200;
const MEDIA: [Media; 9] = [
    Media::Gif,
    Media::Sheet,
    Media::Png,
    Media::Apng,
    Media::Avi,
    Media::Mov,
    Media::Jpeg,
    Media::Psd,
    Media::Packed,
];
const COLUMNS: usize = 300;
fn menu() -> Handle {
    unsafe {
        let root = CreateMenu();
        let section = |title: &str, items: &[(usize, &str)]| {
            let m = CreatePopupMenu();
            AppendMenuW(root, 16, m as usize, wide(title).as_ptr());
            for (id, text) in items {
                AppendMenuW(m, 0, *id, wide(text).as_ptr());
            }
            m
        };
        section(
            "&File",
            &[
                (NEW, "New blank\tCtrl+N"),
                (484, "New window"),
                (485, "Add another rig..."),
                (DEMO, "Open Beacon demo"),
                (OPEN, "Open project...\tCtrl+O"),
                (SAVE, "Save\tCtrl+S"),
                (COPY, "Save a copy...\tCtrl+Shift+S"),
                (IMPORT, "Import PSD layers or images...\tCtrl+I"),
                (SKELETON, "Import exported skeleton JSON..."),
                (ATLAS, "Import skeleton JSON with atlas..."),
                (RECOVER, "Open a recovery copy..."),
            ],
        );
        section(
            "&Edit",
            &[
                (UNDO, "Undo\tCtrl+Z"),
                (REDO, "Redo\tCtrl+Y or Ctrl+Shift+Z"),
                (CHILD, "Add child bone\tB"),
                (NEW_CLIP, "Create clip\tN"),
                (KEY, "Key selected bone\tK"),
                (DELETE, "Remove keys here\tDel"),
                (EASE, "Cycle interpolation\tE"),
            ],
        );
        section(
            "&Playback",
            &[
                (PLAY, "Play / pause\tSpace"),
                (BACK, "Previous frame\tLeft"),
                (FORWARD, "Next frame\tRight"),
                (PREV, "Previous clip\tPage Up"),
                (NEXT, "Next clip\tPage Down"),
                (SETUP, "Setup pose\tHome"),
            ],
        );
        for &(title, items) in TOOL_MENUS {
            section(title, items);
        }
        let motion = section("&Generate motion", &[]);
        for (n, m) in Motion::ALL.iter().enumerate() {
            AppendMenuW(motion, 0, MOTIONS + n, wide(&format!("{m:?}")).as_ptr());
        }
        section(
            "&View",
            &[
                (FIT, "Fit to artwork\tF"),
                (BONES, "Show / hide bones\tH"),
                (RIG, "Next rig\tR"),
                (SKIN, "Next skin\tS"),
            ],
        );
        let publish = section(
            "E&xport",
            &[
                (FRAME, "Save frame as PNG..."),
                (FRAMES, "Cycle sequence frames (12 / 24 / 48 / 96)"),
                (SIZE, "Cycle side (384 / 512 / 1024 / 2048)"),
                (PROFILE, "Publish with saved profile..."),
                (480, "Set exact frames and resolution..."),
                (481, "Set physics preroll..."),
                (482, "Toggle event audio in MOV / AVI"),
                (483, "Cancel active export"),
                (EXPORT, "Runtime bundle..."),
            ],
        );
        for (n, m) in MEDIA.iter().enumerate() {
            AppendMenuW(publish, 0, PUBLISH + n, wide(&format!("{m:?}...")).as_ptr());
        }
        section("&Help", &[(HELP, "Controls and automation")]);
        root
    }
}
const WM_KEYDOWN: u32 = 0x0100;
// Bit 30 of WM_KEYDOWN is set for automatic repeats of a held key.
const WAS_DOWN: isize = 1 << 30;
fn shortcut(v: usize, lparam: isize, ctrl: bool, shift: bool, alt: bool) -> Option<usize> {
    // AltGr may also set Ctrl. Leave it and system shortcuts to Windows.
    if alt {
        return None;
    }
    let action = if ctrl {
        match (v, shift) {
            (78, false) => NEW,
            (79, false) => OPEN,
            (83, true) => COPY,
            (83, false) => SAVE,
            (90, false) => UNDO,
            (89, false) | (90, true) => REDO,
            (73, false) => IMPORT,
            _ => return None,
        }
    } else {
        match v {
            // On a US keyboard, + is Shift and the equals key.
            187 | 107 => PLUS,
            _ if shift => return None,
            32 => PLAY,
            38 => BONE_UP,
            40 => BONE_DOWN,
            9 => CHANNEL,
            113 => READOUT,
            114 => 471,
            71 => GRAPH,
            87 => PAINT,
            219 => PREV_SLOT,
            221 => NEXT_SLOT,
            189 | 109 => MINUS,
            188 => PREV_KEY,
            190 => NEXT_KEY,
            37 => BACK,
            39 => FORWARD,
            33 => PREV,
            34 => NEXT,
            36 => SETUP,
            46 => DELETE,
            66 => CHILD,
            69 => EASE,
            70 => FIT,
            72 => BONES,
            75 => KEY,
            78 => NEW_CLIP,
            82 => RIG,
            83 => SKIN,
            _ => return None,
        }
    };
    let navigation = matches!(
        action,
        BACK | FORWARD
            | BONE_UP
            | BONE_DOWN
            | PREV_KEY
            | NEXT_KEY
            | PREV_SLOT
            | NEXT_SLOT
            | PREV
            | NEXT
    );
    (lparam & WAS_DOWN == 0 || navigation).then_some(action)
}
pub fn error(msg: &str) {
    owner_error(0, msg)
}
fn owner_error(hwnd: Handle, msg: &str) {
    unsafe {
        MessageBoxW(hwnd, wide(msg).as_ptr(), wide("Luma Studio").as_ptr(), 16);
    }
}
fn os_error() -> String {
    std::io::Error::last_os_error().to_string()
}
pub fn run() -> Result<()> {
    let mut path = None;
    let mut check = false;
    let mut live = false;
    let mut blank = false;
    for arg in std::env::args_os().skip(1) {
        if arg == "--check-window" {
            check = true;
        } else if arg == "--live-stdio" {
            live = true;
        } else if arg == "--new" {
            blank = true;
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err("Expected one project file".into());
        }
    }
    if check && (path.is_some() || live || blank) {
        return Err("Window verification uses an isolated demo".into());
    }
    let scene = Scene::new(path, blank)?;
    let session = if live {
        Some(LiveSession::start_stdio()?)
    } else {
        None
    };
    let editor = Editor {
        session,
        scene,
        publish: None,
        playing: false,
        overlay: true,
        last: Instant::now(),
        status: "Select a joint or a bone. Drag a joint to move it or its tip to rotate.".into(),
        gesture: None,
        scroll: 0,
        graph: false,
        painting: false,
        channel: 2,
        brush: mesh::Brush::Add,
        radius: 48.,
        strength: 0.5,
        recovery: Recovery::new(std::env::temp_dir().join("LumaStudio").join("Recovery")),
        constraint: 0,
        parameter: 0,
        goal: None,
    };
    APP.with(|slot| *slot.borrow_mut() = Some(editor));
    let name = wide("LumaStudioWindow");
    // SAFETY: the registered callback and thread-local state outlive this
    // message pump. Windows copies class and window title strings on creation.
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        let instance = GetModuleHandleW(null());
        let class = Class {
            style: 3,
            proc: window,
            cls_extra: 0,
            win_extra: 0,
            instance,
            icon: LoadIconW(0, 32512usize as *const u16),
            cursor: LoadCursorW(0, 32512usize as *const u16),
            background: 0,
            menu: null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(os_error());
        }
        let hwnd = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Luma Studio").as_ptr(),
            0x00cf0000,
            i32::MIN,
            0,
            1160,
            800,
            0,
            menu(),
            instance,
            null_mut(),
        );
        if hwnd == 0 || SetTimer(hwnd, 1, 16, 0) == 0 {
            return Err(os_error());
        }
        DragAcceptFiles(hwnd, 1);
        if check {
            let result = APP.with(|cell| {
                cell.borrow_mut()
                    .as_mut()
                    .ok_or_else(|| "Missing editor".to_string())?
                    .check_window(hwnd)
            });
            DestroyWindow(hwnd);
            return result;
        }
        ShowWindow(hwnd, 5);
        let mut msg = Message::default();
        loop {
            match GetMessageW(&mut msg, 0, 0, 0) {
                -1 => return Err(os_error()),
                0 => break,
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    APP.with(|slot| slot.borrow_mut().take());
    Ok(())
}

struct Editor {
    publish: Option<crate::publish::Publish>,
    session: Option<LiveSession>,
    scene: Scene,
    playing: bool,
    overlay: bool,
    last: Instant,
    status: String,
    gesture: Option<Gesture>,
    scroll: usize,
    graph: bool,
    painting: bool,
    channel: usize,
    brush: mesh::Brush,
    radius: f64,
    strength: f64,
    recovery: Recovery,
    constraint: usize,
    parameter: usize,
    goal: Option<BoneId>,
}
enum Gesture {
    Seek,
    Stroke(Box<Stroke>),
    Graph {
        graph: Graph,
        hit: Hit,
        start: Point,
        end: Point,
    },
    Pan(i32, i32, Camera),
    Bone {
        start: Point,
        end: Point,
        tip: bool,
    },
}
impl Editor {
    fn start_publish(&mut self, path: PathBuf, profile: luma_io::ExportProfile) -> Result<()> {
        if self.publish.is_some() {
            return Err("Finish or cancel the active export first".into());
        }
        let job = crate::publish::Publish::start(&self.scene, path, profile)?;
        self.status = job.progress();
        self.publish = Some(job);
        Ok(())
    }
    fn timer(&mut self) -> bool {
        let mut dirty = false;
        if let Some(job) = &self.publish {
            if job.finished() {
                let job = self
                    .publish
                    .take()
                    .expect("The completed job is still present");
                self.status = match job.finish() {
                    Ok(p) => format!("Published {}", p.display()),
                    Err(e) if e.contains("JOB_CANCELLED") => "Export cancelled".into(),
                    Err(e) => format!("Export failed. {e}"),
                };
                dirty = true;
            } else {
                let progress = job.progress();
                if self.status != progress {
                    self.status = progress;
                    dirty = true;
                }
            }
        }
        if let Err(e) = self.recovery.poll(&self.scene) {
            self.status = format!("Recovery write failed. {e}");
            dirty = true;
        }
        if let Some(s) = &self.session {
            let (changed, view) = s.poll_with_view(&mut self.scene.doc, self.gesture.is_some());
            if let Some(view) = view
                && let Some(i) = self
                    .scene
                    .doc
                    .project()
                    .rigs
                    .iter()
                    .position(|r| r.id == view.rig)
            {
                if self.scene.rig != i {
                    self.scene.rig = i;
                    self.scene.camera = None;
                    self.scene.skin = None;
                    self.scene.bone = 0;
                    self.scene.slot = 0;
                    self.scroll = 0;
                    self.constraint = 0;
                    self.parameter = 0;
                    self.goal = None;
                }
                self.scene.clip = Some(view.clip);
                self.scene.tick = view.tick;
                self.playing = view.play;
                self.last = Instant::now();
                dirty = true;
            }
            if changed {
                self.scene.sync();
                self.status = format!(
                    "Codex committed revision {}. Ctrl+Z undoes it.",
                    self.scene.doc.revision()
                );
                dirty = true;
            }
            if s.is_closed() {
                self.session = None;
                self.status = "Agent disconnected. Your edits remain here.".into();
                dirty = true;
            }
        }
        if self.playing {
            let elapsed = self.last.elapsed().as_secs_f64();
            self.last = Instant::now();
            self.scene.tick = (self.scene.tick
                + (elapsed * TICKS_PER_SECOND as f64).round() as i64)
                .rem_euclid(self.scene.duration().max(1));
            dirty = true;
        }
        dirty
    }
    fn may_close(&self, h: Handle) -> bool {
        if self.publish.is_some() {
            owner_error(
                h,
                "An export is active. Let it finish or cancel it from Export.",
            );
            return false;
        }
        !self.scene.dirty()
            || unsafe {
                MessageBoxW(
                    h,
                    wide("Discard unsaved edits? Choose No to return and save first.").as_ptr(),
                    wide("Luma Studio").as_ptr(),
                    0x134,
                ) == 6
            }
    }
    fn save(&mut self, h: Handle, copy: bool) -> Result<()> {
        let dest = if !copy && self.scene.source.is_some() {
            self.scene.source.clone()
        } else {
            dialog(h, "Save project under a new name", "rigproj", FILES, true)?
        };
        if let Some(path) = dest {
            self.scene.save(path.clone())?;
            self.recovery.clear();
            self.status = format!("Saved {}", path.display());
        }
        Ok(())
    }
    fn action(&mut self, h: Handle, id: usize) -> Result<()> {
        if id == 0 || self.gesture.is_some() {
            return Ok(());
        }
        if id == PLAY {
            if self.scene.clip.is_none() {
                self.scene.switch_clip(1);
            }
            if self.scene.clip.is_none() {
                return Err("Create a clip or generate a motion to play it".into());
            }
            self.last = Instant::now();
            self.playing = !self.playing;
            return Ok(());
        }
        self.playing = false;
        self.status.clear();
        match id {
            NEW | DEMO | OPEN => {
                if self.session.is_some() {
                    return Err("This window is connected to a live agent. Disconnect before switching projects.".into());
                }
                if !self.may_close(h) {
                    return Ok(());
                }
                let file = if id == OPEN {
                    let Some(p) = dialog(h, "Open Luma project", "rigproj", FILES, false)? else {
                        return Ok(());
                    };
                    Some(p)
                } else {
                    None
                };
                self.replace_scene(Scene::new(file, id == NEW)?);
            }
            SAVE | COPY => self.save(h, id == COPY)?,
            IMPORT => {
                let paths = files(
                    h,
                    "Attach to selected bone",
                    "",
                    "Artwork\0*.psd;*.png;*.jpg;*.jpeg\0Layered Photoshop\0*.psd\0",
                    false,
                    true,
                    None,
                )?;
                if !paths.is_empty() {
                    self.attach(h, &paths)?;
                }
            }
            FRAME => {
                if let Some(path) = dialog(
                    h,
                    "Save transparent frame",
                    "png",
                    "PNG image\0*.png\0",
                    true,
                )? {
                    let pose = self.scene.pose()?;
                    let frame = luma_io::render(
                        self.scene.doc.project(),
                        &pose,
                        Camera::fit(&pose, 1024, 1024),
                    )?;
                    luma_io::save_png(&path, &frame)?;
                    self.status = format!("Rendered {}", path.display());
                }
            }
            EXPORT | 200..=208 => {
                if let Some(path) = dialog(
                    h,
                    "Enter a NEW output folder name",
                    "",
                    "New directory\0*.*\0",
                    true,
                )? {
                    let format = if id == EXPORT {
                        None
                    } else {
                        Some(MEDIA[id - PUBLISH])
                    };
                    self.start_publish(path, self.scene.profile(format)?)?;
                }
            }
            UNDO | REDO => self.scene.history(id == REDO)?,
            CHILD => {
                self.scene.add_bone()?;
                self.scroll = self.scene.bone.saturating_sub(5);
            }
            KEY => self.scene.key()?,
            DELETE => self.scene.delete_keys()?,
            PREV | NEXT => self.scene.switch_clip(if id == PREV { -1 } else { 1 }),
            SETUP => {
                self.scene.clip = None;
                self.scene.tick = 0;
            }
            BACK | FORWARD => {
                self.scene.tick = (self.scene.tick
                    + if id == BACK { -1 } else { 1 } * TICKS_PER_SECOND / 24)
                    .clamp(0, self.scene.duration())
            }
            RIG => {
                self.scene.switch_rig();
                self.constraint = 0;
                self.parameter = 0;
                self.goal = None;
                self.scroll = 0;
            }
            SKIN => self.scene.switch_skin(),
            NEW_CLIP => self.scene.new_clip(None)?,
            100..=120 => self.scene.new_clip(Some(Motion::ALL[id - MOTIONS]))?,
            FIT => self.scene.camera = None,
            BONES => self.overlay = !self.overlay,
            EASE => {
                self.scene.curve = match self.scene.curve {
                    Curve::Linear => Curve::Bezier {
                        outgoing: [0.35, 0.],
                        incoming: [0.65, 1.],
                    },
                    Curve::Bezier { .. } => Curve::Step,
                    Curve::Step => Curve::Linear,
                }
            }
            400..=499 => self.tool(h, id)?,
            300..=313 => {
                self.channel = (id - COLUMNS) / 2;
                let c = Channel::ALL[(id - COLUMNS) / 2];
                let step = if c.is_scale() {
                    0.05
                } else if c == Channel::Rotation {
                    5.
                } else {
                    1.
                };
                let value = self.scene.value(c) + if id.is_multiple_of(2) { -step } else { step };
                self.scene.change(&[(c, value)])?;
            }
            HELP => unsafe {
                MessageBoxW(h,wide("Setup changes rest transforms. In a clip, edits key the current time.\nDrag a joint to move it, or its tip to rotate. Use the wheel to zoom and the middle mouse button to pan. Scroll over the bone list to browse it.\n\nUp and Down select bones. Tab cycles channels. Plus and minus edit values. G toggles the graph. Drag keys or handles. Brackets select a slot. W toggles paint. F2 reads the selection.\n\nSpace plays. Left and Right step at 24 fps. K keys a bone. E cycles the curve used by the next edits. Ctrl+Z undoes one edit.\n\nFor Codex, launch with --live-stdio or use luma-mcp.exe --stdio --workspace FOLDER.").as_ptr(),wide("Luma controls").as_ptr(),64);
            },
            _ => (),
        }
        Ok(())
    }
}
fn repaint(h: Handle, editor: &Editor) {
    let name = editor
        .scene
        .source
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|f| f.to_str())
        .unwrap_or(&editor.scene.doc.project().name);
    let title = wide(&format!(
        "{}{}    |    Luma Studio{}",
        if editor.scene.dirty() { "* " } else { "" },
        name,
        if editor.session.is_some() {
            "    |    LIVE"
        } else {
            ""
        }
    ));
    unsafe {
        SetWindowTextW(h, title.as_ptr());
        InvalidateRect(h, null(), 0);
    }
}
extern "system" fn window(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize {
    if msg == 2 {
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    if msg == 20 {
        return 1;
    }
    let handled = APP.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            // Modal file dialogs pump messages synchronously. Never delegate
            // WM_CLOSE to DefWindowProc while the unsaved-state guard is busy.
            return msg == 16;
        };
        let Some(app) = slot.as_mut() else {
            return false;
        };
        let result = match msg {
            15 => {
                Surface::paint(hwnd, |s, width, height| app.draw(s, width, height));
                return true;
            }
            16 => {
                if app.may_close(hwnd) {
                    app.recovery.clear();
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                }
                return true;
            }
            275 => {
                let before = (app.scene.doc.revision(), app.session.is_some());
                if app.timer() {
                    if before != (app.scene.doc.revision(), app.session.is_some()) {
                        repaint(hwnd, app);
                    } else {
                        unsafe {
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
                return true;
            }
            0x2e0 if l != 0 => {
                // The suggested rectangle lives for the duration of WM_DPICHANGED.
                unsafe {
                    let r = *(l as *const Rect);
                    SetWindowPos(hwnd, 0, r.x, r.y, r.right - r.x, r.bottom - r.y, 0x14);
                    ReleaseCapture();
                }
                app.gesture = None;
                Ok(())
            }
            0x233 => dropped(w as Handle).and_then(|paths| app.attach(hwnd, &paths)),
            // Only menu commands and keys addressed to the focused editor.
            // Native controls and modal dialogs keep their own input handling.
            273 if l == 0 => app.action(hwnd, w & 0xffff),
            WM_KEYDOWN if unsafe { GetFocus() } != hwnd => return false,
            31 | WM_KEYDOWN if msg == 31 || w == 27 => {
                app.gesture = None;
                unsafe {
                    ReleaseCapture();
                }
                Ok(())
            }
            WM_KEYDOWN => {
                let down = |key| unsafe { GetKeyState(key) < 0 };
                let Some(id) = shortcut(w, l, down(17), down(16), down(18)) else {
                    return false;
                };
                app.action(hwnd, id)
            }
            512 if app.gesture.is_none() => return true,
            512..=514 | 519..=520 | 522 => app.mouse(hwnd, msg, w, l),
            533 => {
                app.gesture = None;
                Ok(())
            }
            _ => return false,
        };
        if let Err(e) = result {
            app.status = e.clone();
            owner_error(hwnd, &e);
        }
        repaint(hwnd, app);
        true
    });
    if handled {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

impl Editor {
    /// Exercise the packaged GUI on Windows CI without touching user files.
    /// Use a real hidden HWND, its DPI, native drawing and mouse capture.
    fn check_window(&mut self, h: Handle) -> Result<()> {
        let dpi = unsafe { GetDpiForWindow(h) };
        if dpi == 0 {
            return Err(os_error());
        }
        let px = |v: i32| (v * dpi as i32 + 48) / 96;
        if unsafe { SetWindowPos(h, 0, 0, 0, px(1190), px(860), 0x16) } == 0 {
            return Err(os_error());
        }
        let mut rect = Rect::default();
        unsafe {
            GetClientRect(h, &mut rect);
        }
        let logical_h = logical(rect.bottom, dpi as i32);
        if logical_h < 560 {
            return Err("Test window is too short".into());
        }
        let pointer = |x: i32, y: i32| (px(y) as isize) << 16 | px(x) as isize;
        // The hidden window has no keyboard focus, so feed it the same
        // command lookup with explicit modifier and repeat state.
        let space = shortcut(32, 1, false, false, false).ok_or("Space is unbound")?;
        self.action(h, space)?;
        if !self.playing || shortcut(32, WAS_DOWN | 1, false, false, false).is_some() {
            return Err("Space should start playback once per press".into());
        }
        self.action(h, space)?;
        if self.playing
            || shortcut(39, WAS_DOWN | 1, false, false, false) != Some(FORWARD)
            || shortcut(83, 1, true, true, false) != Some(COPY)
            || shortcut(83, 1, true, false, true).is_some()
            || shortcut(90, WAS_DOWN | 1, true, true, false).is_some()
            || shortcut(89, 1, true, false, false) != Some(REDO)
        {
            return Err("Keyboard playback, repeat or modifier check failed".into());
        }
        self.action(h, SETUP)?;
        self.action(h, NEXT_SLOT)?;
        self.action(h, 450)?;
        self.check_frame(h)?;
        let slot = self.scene.slot()?.id;
        let pose = self.scene.pose()?;
        let surface = pose
            .draws
            .iter()
            .find(|d| d.slot == slot)
            .ok_or("Missing mesh")?;
        let [x, y] = self
            .scene
            .camera
            .ok_or("No viewport")?
            .screen(surface.vertices[0]);
        let point = pointer(204 + x.round() as i32, 50 + y.round() as i32);
        let rev = self.scene.doc.revision();
        self.mouse(h, 513, 1, point)?;
        self.mouse(h, 520, 1, point)?;
        if self.gesture.is_none() {
            return Err("Wrong mouse button ended paint".into());
        }
        self.mouse(h, 514, 0, point)?;
        if self.scene.doc.revision() != rev + 1 {
            return Err("Paint stroke did not commit".into());
        }
        self.action(
            h,
            shortcut(90, 1, true, false, false).ok_or("Ctrl+Z is unbound")?,
        )?;
        self.action(
            h,
            shortcut(90, 1, true, true, false).ok_or("Ctrl+Shift+Z is unbound")?,
        )?;
        if self.scene.doc.can_redo() {
            return Err("Ctrl+Shift+Z did not redo the paint stroke".into());
        }
        self.action(h, NEW_CLIP)?;
        self.action(h, GRAPH)?;
        self.check_frame(h)?;
        let point = pointer(420, logical_h - 190);
        self.mouse(h, 513, 1, point)?;
        self.mouse(h, 514, 0, point)?;
        if self.scene.clip().is_none_or(|c| c.tracks.len() != 1) {
            return Err("Expected a graph key".into());
        }
        self.action(h, PLUS)?;
        self.scene.doc.project().validate()
    }
}
