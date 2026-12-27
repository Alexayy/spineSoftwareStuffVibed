//! The Win64 ABI surface used by the desktop. All strings are UTF-16. Handles
//! from BeginPaint, GetParent etc. are borrowed unless explicitly created.
#![allow(non_snake_case)]
use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};

pub type Handle = isize;
pub type Proc = extern "system" fn(Handle, u32, usize, isize) -> isize;
#[repr(C)]
pub struct Class {
    pub style: u32,
    pub proc: Proc,
    pub cls_extra: i32,
    pub win_extra: i32,
    pub instance: Handle,
    pub icon: Handle,
    pub cursor: Handle,
    pub background: Handle,
    pub menu: *const u16,
    pub name: *const u16,
}
#[repr(C)]
#[derive(Default)]
pub struct Message {
    pub hwnd: Handle,
    pub message: u32,
    pub w: usize,
    pub l: isize,
    pub time: u32,
    pub x: i32,
    pub y: i32,
    private: u32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub right: i32,
    pub bottom: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct Paint {
    pub dc: Handle,
    erase: i32,
    rect: Rect,
    restore: i32,
    incremental: i32,
    reserved: [u8; 32],
}
#[repr(C)]
struct FileDialog {
    size: u32,
    owner: Handle,
    instance: Handle,
    filter: *const u16,
    custom: *mut u16,
    custom_len: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_title: u32,
    initial: *const u16,
    title: *const u16,
    flags: u32,
    offset: u16,
    extension: u16,
    default_ext: *const u16,
    data: isize,
    hook: usize,
    template: *const u16,
    reserved: usize,
    reserved2: u32,
    flags_ex: u32,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    pub fn GetDpiForWindow(h: Handle) -> u32;
    pub fn SetWindowPos(
        h: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    pub fn RegisterClassW(class: *const Class) -> u16;
    pub fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut u8,
    ) -> Handle;
    pub fn DefWindowProcW(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize;
    pub fn GetMessageW(msg: *mut Message, hwnd: Handle, start: u32, end: u32) -> i32;
    pub fn TranslateMessage(msg: *const Message) -> i32;
    pub fn DispatchMessageW(msg: *const Message) -> isize;
    pub fn PostQuitMessage(exit: i32);
    pub fn DestroyWindow(hwnd: Handle) -> i32;
    pub fn InvalidateRect(hwnd: Handle, rect: *const Rect, erase: i32) -> i32;
    pub fn GetClientRect(hwnd: Handle, r: *mut Rect) -> i32;
    pub fn ScreenToClient(h: Handle, point: *mut i32) -> i32;
    pub fn SetTimer(hwnd: Handle, id: usize, ms: u32, proc: usize) -> usize;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    pub fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
    pub fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
    pub fn ShowWindow(hwnd: Handle, how: i32) -> i32;
    pub fn SetWindowTextW(hwnd: Handle, t: *const u16) -> i32;
    pub fn MessageBoxW(hwnd: Handle, t: *const u16, title: *const u16, style: u32) -> i32;
    pub fn LoadCursorW(instance: Handle, id: *const u16) -> Handle;
    pub fn LoadIconW(instance: Handle, id: *const u16) -> Handle;
    pub fn CreateMenu() -> Handle;
    pub fn CreatePopupMenu() -> Handle;
    pub fn AppendMenuW(menu: Handle, flags: u32, id: usize, title: *const u16) -> i32;
    pub fn GetFocus() -> Handle;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn SetCapture(h: Handle) -> Handle;
    pub fn ReleaseCapture() -> i32;
    fn FillRect(dc: Handle, r: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, r: *mut Rect, flags: u32) -> i32;
}
#[link(name = "comdlg32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetOpenFileNameW(info: *mut FileDialog) -> i32;
    fn GetSaveFileNameW(info: *mut FileDialog) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    fn GetNearestColor(dc: Handle, rgb: u32) -> u32;
    fn SetMapMode(dc: Handle, mode: i32) -> i32;
    fn SetWindowExtEx(dc: Handle, x: i32, y: i32, old: *mut i32) -> i32;
    fn SetViewportExtEx(dc: Handle, x: i32, y: i32, old: *mut i32) -> i32;
    fn SetTextColor(dc: Handle, c: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        angle: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        name: *const u16,
    ) -> Handle;
    fn CreateSolidBrush(c: u32) -> Handle;
    fn CreatePen(style: i32, width: i32, c: u32) -> Handle;
    fn MoveToEx(dc: Handle, x: i32, y: i32, old: *mut i32) -> i32;
    fn LineTo(dc: Handle, x: i32, y: i32) -> i32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    fn BitBlt(
        dc: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    fn StretchDIBits(
        dc: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        bits: *const u8,
        header: *const i32,
        colors: u32,
        rop: u32,
    ) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn dialog(
    hwnd: Handle,
    title: &str,
    ext: &str,
    filter: &str,
    save: bool,
) -> Result<Option<PathBuf>, String> {
    Ok(files(hwnd, title, ext, filter, save, false, None)?.pop())
}
pub fn files(
    hwnd: Handle,
    title: &str,
    ext: &str,
    filter: &str,
    save: bool,
    multi: bool,
    dir: Option<&std::path::Path>,
) -> Result<Vec<PathBuf>, String> {
    use std::os::windows::ffi::OsStrExt;
    let folder = dir.map(|p| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>());
    let mut name = vec![0_u16; if multi { 262144 } else { 32768 }];
    let (title, filter) = (wide(title), wide(filter));
    let mut info = FileDialog {
        size: size_of::<FileDialog>() as u32,
        owner: hwnd,
        instance: 0,
        filter: filter.as_ptr(),
        custom: null_mut(),
        custom_len: 0,
        filter_index: 1,
        file: name.as_mut_ptr(),
        max_file: name.len() as u32,
        file_title: null_mut(),
        max_title: 0,
        initial: folder.as_ref().map_or(null(), |v| v.as_ptr()),
        title: title.as_ptr(),
        flags: 0x80000 | 0x800 | 8 | if multi { 0x200 } else { 0 } | if save { 0 } else { 0x1000 },
        offset: 0,
        extension: 0,
        default_ext: null(),
        data: 0,
        hook: 0,
        template: null(),
        reserved: 0,
        reserved2: 0,
        flags_ex: 0,
    };
    // SAFETY: the dialog borrows all buffers for this synchronous call only.
    unsafe {
        let yes = if save {
            GetSaveFileNameW(&mut info)
        } else {
            GetOpenFileNameW(&mut info)
        };
        if yes == 0 {
            let code = CommDlgExtendedError();
            if code != 0 {
                return Err(format!("File dialog failed ({code:#x})"));
            }
            return Ok(vec![]);
        }
    }
    let end = name.iter().position(|&v| v == 0).ok_or("Invalid path")?;
    let mut path = PathBuf::from(OsString::from_wide(&name[..end]));
    // The legacy dialog only appends three characters of a default extension.
    if save && !ext.is_empty() && path.extension().is_none() {
        path.set_extension(ext);
    }
    if multi && name.get(end + 1).is_some_and(|v| *v != 0) {
        return Ok(name[end + 1..]
            .split(|&v| v == 0)
            .take_while(|s| !s.is_empty())
            .map(|s| path.join(OsString::from_wide(s)))
            .collect());
    }
    Ok(vec![path])
}
fn color(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}
pub struct Surface(Handle);
impl Surface {
    pub fn paint(hwnd: Handle, draw: impl FnOnce(&Surface, i32, i32) -> Result<(), String>) {
        let mut ps = Paint::default();
        // SAFETY: only WM_PAINT calls this entry point. Paint the error
        // message too when drawing the viewport fails.
        unsafe {
            let dest = BeginPaint(hwnd, &mut ps);
            if dest != 0 {
                let _ = Self::buffer(hwnd, dest, true, draw);
                EndPaint(hwnd, &ps);
            }
        }
    }

    /// Draw the hidden test window without depending on an update region.
    pub fn offscreen(
        hwnd: Handle,
        draw: impl FnOnce(&Surface, i32, i32) -> Result<(), String>,
    ) -> Result<(), String> {
        // SAFETY: borrow the client DC on the window thread, use it only as
        // a pixel format reference and release it before returning.
        unsafe {
            let reference = GetDC(hwnd);
            if reference == 0 {
                return Err("Could not acquire a client DC".into());
            }
            let result = Self::buffer(hwnd, reference, false, draw);
            ReleaseDC(hwnd, reference);
            result
        }
    }

    pub fn check_pixel(&self, x: i32, y: i32, expected: u32) -> Result<(), String> {
        // SAFETY: self is the live compatible DC inside the draw callback.
        unsafe {
            let pixel = GetPixel(self.0, x, y);
            if pixel == u32::MAX || pixel != GetNearestColor(self.0, color(expected)) {
                return Err(format!("Unexpected GDI pixel at ({x}, {y}): {pixel:#010x}"));
            }
        }
        Ok(())
    }

    fn buffer(
        hwnd: Handle,
        dest: Handle,
        present: bool,
        draw: impl FnOnce(&Surface, i32, i32) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut r = Rect::default();
        // SAFETY: the compatible bitmap lives until after the copy to the
        // paint DC. Restore selected objects before releasing their handles.
        unsafe {
            let dpi = GetDpiForWindow(hwnd) as i32;
            if GetClientRect(hwnd, &mut r) == 0 || r.right <= 0 || r.bottom <= 0 || dpi == 0 {
                return Err("Invalid client dimensions or DPI".into());
            }
            let (w, h) = (r.right, r.bottom);
            let dc = CreateCompatibleDC(dest);
            if dc == 0 {
                return Err("Could not allocate a drawing DC".into());
            }
            let bmp = CreateCompatibleBitmap(dest, w, h);
            let prev = if bmp != 0 { SelectObject(dc, bmp) } else { 0 };
            if prev == 0 {
                if bmp != 0 {
                    DeleteObject(bmp);
                }
                DeleteDC(dc);
                return Err("Could not select the drawing bitmap".into());
            }
            let previous_mode = SetMapMode(dc, 8);
            let mapped = previous_mode != 0
                && SetWindowExtEx(dc, 96, 96, null_mut()) != 0
                && SetViewportExtEx(dc, dpi, dpi, null_mut()) != 0;
            let font = CreateFontW(
                -15,
                0,
                0,
                0,
                450,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old = if font != 0 { SelectObject(dc, font) } else { 0 };
            SetBkMode(dc, 1);
            let result = if mapped {
                draw(&Surface(dc), logical(w, dpi), logical(h, dpi))
            } else {
                Err("Could not configure the DPI mapping".into())
            };
            if present && mapped {
                SetMapMode(dc, previous_mode);
                BitBlt(dest, 0, 0, w, h, dc, 0, 0, 0x00cc0020);
            }
            if old != 0 {
                SelectObject(dc, old);
            }
            if font != 0 {
                DeleteObject(font);
            }
            SelectObject(dc, prev);
            DeleteObject(bmp);
            DeleteDC(dc);
            result
        }
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let r = Rect {
            x,
            y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        };
        unsafe {
            let b = CreateSolidBrush(color(c));
            FillRect(self.0, &r, b);
            DeleteObject(b);
        }
    }
    pub fn text(&self, x: i32, y: i32, w: i32, s: &str, c: u32) {
        let mut r = Rect {
            x,
            y,
            right: x + w,
            bottom: y + 22,
        };
        unsafe {
            SetTextColor(self.0, color(c));
            DrawTextW(
                self.0,
                wide(s).as_ptr(),
                -1,
                &mut r,
                0x8000 | 0x800 | 0x20 | 4,
            );
        }
    }
    pub fn line(&self, start: (i32, i32), end: (i32, i32), width: i32, c: u32) {
        unsafe {
            let pen = CreatePen(0, width, color(c));
            let old = SelectObject(self.0, pen);
            MoveToEx(self.0, start.0, start.1, null_mut());
            LineTo(self.0, end.0, end.1);
            SelectObject(self.0, old);
            DeleteObject(pen);
        }
    }
    pub fn picture(&self, x: i32, y: i32, w: i32, h: i32, mut image: image::RgbaImage) {
        let (sw, sh) = (image.width() as i32, image.height() as i32);
        for (i, p) in image.pixels_mut().enumerate() {
            let bg = if ((i % sw as usize) / 22 + (i / sw as usize) / 22).is_multiple_of(2) {
                [33, 40, 50]
            } else {
                [39, 47, 58]
            };
            let a = u32::from(p[3]);
            for j in 0..3 {
                p[j] = ((u32::from(p[j]) * a + bg[j] * (255 - a) + 127) / 255) as u8;
            }
            p.0.swap(0, 2);
        }
        let header = [40, sw, -sh, 1 | (32 << 16), 0, 0, 0, 0, 0, 0];
        // SAFETY: top-down 32-bit DIB, no row padding, matching BGRA buffer.
        unsafe {
            StretchDIBits(
                self.0,
                x,
                y,
                w,
                h,
                0,
                0,
                sw,
                sh,
                image.as_ptr(),
                header.as_ptr(),
                0,
                0x00cc0020,
            );
        }
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn win64_layouts() {
    assert_eq!(size_of::<Class>(), 72);
    assert_eq!(size_of::<Message>(), 48);
    assert_eq!(size_of::<Paint>(), 72);
    assert_eq!(size_of::<FileDialog>(), 152);
}

pub fn logical(px: i32, dpi: i32) -> i32 {
    (f64::from(px) * 96. / f64::from(dpi.max(1))).round() as i32
}
#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn DragAcceptFiles(hwnd: Handle, accept: i32);
    fn DragQueryFileW(drop: Handle, idx: u32, buf: *mut u16, len: u32) -> u32;
    fn DragFinish(drop: Handle);
}
pub fn dropped(drop: Handle) -> Result<Vec<PathBuf>, String> {
    struct End(Handle);
    impl Drop for End {
        fn drop(&mut self) {
            unsafe { DragFinish(self.0) }
        }
    }
    let _end = End(drop);
    // WM_DROPFILES transfers the handle to this procedure until DragFinish.
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        if n > 256 {
            return Err("Drop at most 256 files at once".into());
        }
        (0..n)
            .map(|i| {
                let len = DragQueryFileW(drop, i, null_mut(), 0);
                if !(1..32768).contains(&len) {
                    return Err("Invalid path length".into());
                }
                let mut buf = vec![0; len as usize + 1];
                if DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1) != len {
                    return Err("Cannot read dropped filename".into());
                }
                Ok(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
            })
            .collect()
    }
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn DialogBoxIndirectParamW(
        instance: Handle,
        template: *const u32,
        owner: Handle,
        proc: Proc,
        param: isize,
    ) -> isize;
    fn EndDialog(hwnd: Handle, result: isize) -> i32;
    fn GetDlgItemTextW(hwnd: Handle, id: i32, text: *mut u16, size: i32) -> u32;
    fn SetDlgItemTextW(hwnd: Handle, id: i32, text: *const u16) -> i32;
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    fn SendDlgItemMessageW(hwnd: Handle, id: i32, msg: u32, w: usize, l: isize) -> isize;
}
extern "system" fn prompt_proc(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize {
    const USER: i32 = 16; // DWLP_USER, after the result and DLGPROC on Win64.
    // DialogBoxIndirectParamW is synchronous. The buffer is initialized before
    // the dialog is shown and is owned by prompt until this dialog ends.
    unsafe {
        match msg {
            0x110 => {
                SetWindowLongPtrW(hwnd, USER, l);
                SendDlgItemMessageW(hwnd, 101, 0xc5, 1023, 0);
                SetDlgItemTextW(hwnd, 101, l as *const u16);
                SendDlgItemMessageW(hwnd, 101, 0xb1, 0, -1);
            }
            0x111 if w & 0xffff == 1 => {
                let buf = GetWindowLongPtrW(hwnd, USER) as *mut u16;
                if buf.is_null() {
                    return 0;
                }
                GetDlgItemTextW(hwnd, 101, buf, 1024);
                EndDialog(hwnd, 1);
            }
            0x10 | 0x111 if msg == 0x10 || w & 0xffff == 2 => {
                EndDialog(hwnd, 0);
            }
            _ => return 0,
        }
    }
    1
}
pub fn prompt(
    hwnd: Handle,
    title: &str,
    label: &str,
    value: &str,
) -> Result<Option<String>, String> {
    let mut buf = wide(value);
    if buf.len() > 1024 {
        return Err("Value is too long to edit here".into());
    }
    buf.resize(1024, 0);
    // A standard DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATEs.
    // The native EDIT and BUTTON controls support keyboard and accessibility.
    let mut words: Vec<u16> = vec![0x08c0, 0x80c8, 0, 0, 4, 0, 0, 250, 81, 0, 0];
    words.extend(wide(title));
    words.push(10);
    words.extend(wide("Segoe UI"));
    for (id, class, style, x, y, w, h, text) in [
        (100, 0x82, 0x50000080u32, 8, 6, 234, 13, label),
        (101, 0x81, 0x50810080, 8, 23, 234, 18, ""),
        (1, 0x80, 0x50010001, 128, 52, 54, 19, "Apply"),
        (2, 0x80, 0x50010000, 188, 52, 54, 19, "Cancel"),
    ] {
        if !words.len().is_multiple_of(2) {
            words.push(0)
        }
        words.extend([
            style as u16,
            (style >> 16) as u16,
            0,
            0,
            x,
            y,
            w,
            h,
            id,
            0xffff,
            class,
        ]);
        words.extend(wide(text));
        words.push(0);
    }
    if !words.len().is_multiple_of(2) {
        words.push(0)
    }
    let template = words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|a| u32::from(a[0]) | u32::from(a[1]) << 16)
        .collect::<Vec<_>>();
    let result = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            template.as_ptr(),
            hwnd,
            prompt_proc,
            buf.as_mut_ptr() as isize,
        )
    };
    match result {
        -1 => Err(std::io::Error::last_os_error().to_string()),
        1 => Ok(Some(
            String::from_utf16(&buf[..buf.iter().position(|&v| v == 0).unwrap_or(1024)])
                .map_err(|e| e.to_string())?,
        )),
        _ => Ok(None),
    }
}
