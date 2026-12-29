//! Explicit OpenGL output target selected by the sandbox copy of OpenGLDrv.
//! The window still drives UE1 input. Only eframe presents the game image.
mod pointer;
mod protocol;
use protocol::*;
use std::{
    cell::RefCell,
    ffi::c_void as Void,
    ptr,
    sync::atomic::Ordering::*,
    time::{Duration, Instant},
};

type Handle = *mut Void;
#[link(name = "gdi32")]
unsafe extern "system" {
    fn ChoosePixelFormat(dc: Handle, format: *const Void) -> i32;
    fn DescribePixelFormat(dc: Handle, index: i32, len: u32, format: *mut Void) -> i32;
    fn GetPixelFormat(dc: Handle) -> i32;
    fn SetPixelFormat(dc: Handle, index: i32, format: *const Void) -> i32;
    fn SwapBuffers(dc: Handle) -> i32;
    fn CreateRectRgn(x: i32, y: i32, right: i32, bottom: i32) -> Handle;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn MapViewOfFile(file: Handle, access: u32, hi: u32, lo: u32, bytes: usize) -> *mut Void;
    fn CloseHandle(h: Handle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn WindowFromDC(dc: Handle) -> Handle;
    fn GetClientRect(w: Handle, r: *mut i32) -> i32;
    fn SetWindowLongW(w: Handle, index: i32, value: i32) -> i32;
    fn SetWindowRgn(w: Handle, r: Handle, draw: i32) -> i32;
    fn SetParent(w: Handle, parent: Handle) -> Handle;
    fn SetWindowPos(w: Handle, after: Handle, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn IsWindow(w: Handle) -> i32;
    fn GetParent(w: Handle) -> Handle;
    fn GetCapture() -> Handle;
    fn SetCapture(w: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn ShowWindow(w: Handle, cmd: i32) -> i32;
    fn GetFocus() -> Handle;
    fn GetForegroundWindow() -> Handle;
    fn PostMessageW(w: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}
#[link(name = "opengl32")]
unsafe extern "system" {
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, out: *mut Void);
    fn glPushClientAttrib(mask: u32);
    fn glPopClientAttrib();
    fn glPixelStorei(param: u32, value: i32);
}

// OpenGLDrv uses the system calling convention for these five entry points.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DxChoose(dc: Handle, f: *const Void) -> i32 {
    unsafe { ChoosePixelFormat(dc, f) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DxGet(dc: Handle) -> i32 {
    unsafe { GetPixelFormat(dc) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DxDescribe(dc: Handle, n: i32, len: u32, f: *mut Void) -> i32 {
    unsafe { DescribePixelFormat(dc, n, len, f) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DxSet(dc: Handle, n: i32, f: *const Void) -> i32 {
    unsafe { SetPixelFormat(dc, n, f) }
}

struct Output {
    pointer: Option<pointer::Pointer>,
    shared: *mut Header,
    window: Handle,
    last: Instant,
}
impl Output {
    fn open() -> Option<Self> {
        let name = std::env::var("DX_FRAME_CHANNEL").ok()?;
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the view owns a reference for the lifetime of this game process.
        unsafe {
            let file = OpenFileMappingW(6, 0, name.as_ptr());
            if file.is_null() {
                return None;
            }
            let shared = MapViewOfFile(file, 6, 0, 0, BYTES).cast::<Header>();
            CloseHandle(file);
            if shared.is_null() {
                return None;
            }
            Some(Self {
                pointer: pointer::Pointer::open(),
                shared,
                window: ptr::null_mut(),
                last: Instant::now(),
            })
        }
    }
    unsafe fn draw(&mut self, dc: Handle) {
        // SAFETY: called on the thread with the current GL context. The single
        // producer never writes while the consumer owns a ready frame.
        unsafe {
            let header = &*self.shared;
            let w = WindowFromDC(dc);
            let parent = header.host.load(Acquire) as Handle;
            if w.is_null() {
                return;
            }
            if IsWindow(parent) == 0 || header.exit.load(Acquire) != 0 {
                PostMessageW(w, 16, 0, 0);
                return;
            }
            let mut rect = [0; 4];
            GetClientRect(w, rect.as_mut_ptr());
            let [_, _, width, height] = rect;
            if width <= 0 || height <= 0 || width > 3840 || height > 2160 {
                return;
            }
            let resize = header.resize.swap(0, AcqRel);
            if self.window != w || resize != 0 {
                if self.window != w {
                    self.window = w;
                    // Keep the input window at the game's resolution but clip its native
                    // painting. The host's texture is the only visible presentation.
                    SetWindowRgn(w, CreateRectRgn(0, 0, 0, 0), 0);
                    SetWindowLongW(w, -16, 0x50000000);
                    SetParent(w, parent);
                    if GetParent(w) != parent {
                        PostMessageW(w, 16, 0, 0);
                        return;
                    }
                }
                let (requested_w, requested_h) = if resize == 0 {
                    (header.width.load(Relaxed), header.height.load(Relaxed))
                } else {
                    (resize >> 16, resize & 65535)
                };
                let width = requested_w.clamp(640, 3840) as i32;
                let height = requested_h.clamp(480, 2160) as i32;
                let mut client = [0; 4];
                GetClientRect(parent, client.as_mut_ptr());
                SetWindowPos(
                    w,
                    ptr::null_mut(),
                    (client[2] - width) / 2,
                    (client[3] - height) / 2,
                    width,
                    height,
                    0x34,
                );
                header.viewport.store(w as u32, Release);
                return;
            }
            let active = header.input.load(Acquire) != 0
                && [parent, w].contains(&GetForegroundWindow())
                && [parent, w].contains(&GetFocus());
            let menu = self
                .pointer
                .as_mut()
                .is_some_and(|p| p.update(header, active));
            header.menu.store(menu as u32, Release);
            // Only relative mouse look needs WinDrv capture.
            if active && !menu && GetFocus() == w {
                if GetCapture().is_null() {
                    SetCapture(w);
                }
            } else if GetCapture() == w {
                ReleaseCapture();
            }
            let fps = header.limit.load(Relaxed).clamp(30, 120);
            let interval = Duration::from_secs_f64(1. / f64::from(fps));
            if let Some(wait) = interval.checked_sub(self.last.elapsed()) {
                std::thread::sleep(wait);
            }
            self.last = Instant::now();
            if header.ready.load(Acquire) == 0 {
                glPushClientAttrib(1);
                // GL_PACK_ROW_LENGTH, SKIP_ROWS, SKIP_PIXELS and ALIGNMENT.
                for parameter in [0x0d02, 0x0d03, 0x0d04] {
                    glPixelStorei(parameter, 0);
                }
                glPixelStorei(0x0d05, 4);
                glReadPixels(
                    0,
                    0,
                    width,
                    height,
                    0x1908,
                    0x1401,
                    self.shared.add(1).cast(),
                );
                glPopClientAttrib();
                header.width.store(width as u32, Relaxed);
                header.height.store(height as u32, Relaxed);
                header.ready.store(1, Release);
            }
        }
    }
}
thread_local! {static OUTPUT: RefCell<Option<Output>>=RefCell::new(Output::open());}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DxPresent(dc: Handle) -> i32 {
    OUTPUT.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return 1;
        };
        if let Some(output) = state.as_mut() {
            unsafe { output.draw(dc) };
            1
        } else {
            // Running the sandbox copy directly still gets a visible window.
            thread_local! {static SHOWN:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
            if !SHOWN.with(|shown| shown.replace(true)) {
                unsafe {
                    ShowWindow(WindowFromDC(dc), 4);
                }
            }
            unsafe { SwapBuffers(dc) }
        }
    })
}
