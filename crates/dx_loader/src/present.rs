//! The host owns the mapping until the game exits. Only the UE1 viewport
//! created by this launch may receive focus or game commands.
#![allow(unsafe_code)]
use dx_game::protocol::*;
use eframe::egui::{self, ColorImage};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    io, ptr,
    sync::atomic::Ordering::*,
    time::{Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::*,
    System::Memory::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub struct Display {
    mapping: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    host: HWND,
    pub channel: String,
    pub texture: Option<egui::TextureHandle>,
    pub input: bool,
    pub linear: bool,
    pub fps: u32,
    count: u32,
    sample: Instant,
    shortcut: bool,
    pub stopping: bool,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::arithmetic_side_effects,
    reason = "The image has positive dimensions and viewport pixels fit in 12 bits"
)]
fn map_cursor(rect: egui::Rect, size: egui::Vec2, pos: egui::Pos2) -> u32 {
    if !rect.is_positive() || !rect.contains(pos) {
        return NO_CURSOR;
    }
    let pixel = (pos - rect.min) / rect.size() * size;
    let x = pixel.x.min(size.x - 1.) as u32;
    let y = pixel.y.min(size.y - 1.) as u32;
    x | (y << 12)
}

// Winit dispatches the parent's mouse messages even while the clipped child
// owns keyboard focus. Keep the original client positions until layout is known.
#[derive(Default)]
struct Mouse {
    host: HWND,
    position: Option<egui::Pos2>,
    buttons: Vec<(egui::Pos2, u32, bool)>,
    down: u32,
}
thread_local! {static MOUSE: std::cell::RefCell<Mouse> = Default::default();}

pub fn mouse_message(raw: *const std::ffi::c_void) -> bool {
    // SAFETY: winit supplies a borrowed MSG for this callback only.
    let msg = unsafe { &*raw.cast::<MSG>() };
    MOUSE.with_borrow_mut(|m| {
        if m.host.is_null() || msg.hwnd != m.host {
            return;
        }
        let [a, b, c, d, ..] = msg.lParam.to_le_bytes();
        let pos = egui::pos2(
            f32::from(i16::from_le_bytes([a, b])),
            f32::from(i16::from_le_bytes([c, d])),
        );
        let (key, pressed) = match msg.message {
            WM_MOUSEMOVE => {
                m.position = Some(pos);
                return;
            }
            0x02a3 => {
                m.position = None;
                return;
            } // WM_MOUSELEAVE
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => (1, true),
            WM_LBUTTONUP => (1, false),
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => (2, true),
            WM_RBUTTONUP => (2, false),
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => (4, true),
            WM_MBUTTONUP => (4, false),
            WM_MOUSEWHEEL => {
                if let Some(p) = m.position
                    && m.buttons.len() < 62
                {
                    let key = if msg.wParam & 0x80000000 == 0 { 5 } else { 6 };
                    m.buttons.extend([(p, key, true), (p, key, false)]);
                }
                return;
            }
            _ => return,
        };
        m.position = Some(pos);
        if m.buttons.len() < 64 {
            m.buttons.push((pos, key, pressed));
        }
    });
    false
}

impl Display {
    pub fn pointer(&self, ctx: &egui::Context, rect: egui::Rect, size: egui::Vec2, enabled: bool) {
        let h = self.header();
        let scale = ctx.pixels_per_point();
        let px = |p: egui::Pos2| egui::pos2(p.x * scale, p.y * scale);
        let physical = egui::Rect::from_min_max(px(rect.min), px(rect.max));
        MOUSE.with_borrow_mut(|m| {
            if !enabled || !self.input || h.menu.load(Acquire) == 0 || !physical.is_positive() {
                h.cursor.store(NO_CURSOR, Release);
                m.buttons.clear();
                m.down = 0;
                return;
            }
            let cursor = m
                .position
                .map_or(NO_CURSOR, |pos| map_cursor(physical, size, pos));
            h.cursor.store(cursor, Release);
            for (pos, key, pressed) in m.buttons.drain(..) {
                let mask = 1 << key;
                if pressed {
                    if !physical.contains(pos) {
                        continue;
                    }
                    m.down |= mask;
                } else {
                    if m.down & mask == 0 {
                        continue;
                    }
                    m.down &= !mask;
                }
                Self::queue(
                    h,
                    map_cursor(physical, size, physical.clamp(pos)),
                    key,
                    pressed,
                );
            }
        });
    }

    fn queue(h: &Header, xy: u32, key: u32, pressed: bool) {
        let write = h.write.load(Relaxed);
        if write.wrapping_sub(h.read.load(Acquire)) as usize >= h.clicks.len() {
            return;
        }
        let event = xy | (key << 24) | (u32::from(pressed) << 31);
        h.clicks[(write as usize).checked_rem(h.clicks.len()).unwrap()].store(event, Relaxed);
        h.write.store(write.wrapping_add(1), Release);
    }
    pub fn open(frame: &eframe::Frame, resolution: (u32, u32)) -> io::Result<Self> {
        let RawWindowHandle::Win32(raw) = frame.window_handle().map_err(io::Error::other)?.as_raw()
        else {
            return Err(io::Error::other("Win32 required"));
        };
        let host = raw.hwnd.get() as HWND;
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let channel = format!("Local\\DXFrame_{}_{nonce}", std::process::id());
        let name: Vec<_> = channel.encode_utf16().chain([0]).collect();
        // SAFETY: the OS provides zeroed, page-aligned memory for Header and
        // pixels. The view stays mapped until Drop, including while reading.
        let (view, mapping) = unsafe {
            let file = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE,
                0,
                u32::try_from(BYTES).unwrap(),
                name.as_ptr(),
            );
            if file.is_null() {
                return Err(io::Error::last_os_error());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(file);
                return Err(io::Error::other("Duplicate channel"));
            }
            let view = MapViewOfFile(file, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BYTES);
            if view.Value.is_null() {
                let error = io::Error::last_os_error();
                CloseHandle(file);
                return Err(error);
            }
            (view, file)
        };
        let result = Self {
            mapping,
            view,
            host,
            channel,
            texture: None,
            input: false,
            linear: true,
            fps: 0,
            count: 0,
            sample: Instant::now(),
            shortcut: false,
            stopping: false,
        };
        // Windows shares the low 32 bits of a USER handle across architectures.
        result.header().host.store(
            u32::try_from(host as usize).map_err(io::Error::other)?,
            Release,
        );
        result.header().limit.store(60, Release);
        result.header().cursor.store(NO_CURSOR, Release);
        result.header().width.store(resolution.0, Release);
        result.header().height.store(resolution.1, Release);
        MOUSE.with_borrow_mut(|m| {
            *m = Mouse {
                host,
                ..Default::default()
            }
        });
        Ok(result)
    }
    fn header(&self) -> &Header {
        // SAFETY: this view was initialized by open() and cannot outlive self.
        unsafe { &*self.view.Value.cast::<Header>() }
    }
    fn window(&self) -> HWND {
        let w = self.header().viewport.load(Acquire) as HWND;
        // SAFETY: IsChild validates both handles and the parent relationship.
        if unsafe { IsChild(self.host, w) } == 0 {
            ptr::null_mut()
        } else {
            w
        }
    }
    pub fn limit(&self) -> u32 {
        self.header().limit.load(Relaxed)
    }
    pub fn set_limit(&self, n: u32) {
        self.header().limit.store(n, Release)
    }
    pub fn resize(&self, (w, h): (u32, u32)) {
        self.header().resize.store((w << 16) | h, Release);
    }
    pub fn pid(&self) -> Option<u32> {
        let window = self.window();
        if window.is_null() {
            return None;
        }
        let mut pid = 0;
        // SAFETY: the output is a live u32. Only accept the verified child.
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
        }
        (pid != 0).then_some(pid)
    }
    pub fn focus(&mut self, on: bool) {
        if !on {
            self.header().input.store(0, Release);
            self.header().cursor.store(NO_CURSOR, Release);
        }
        let w = self.window();
        if w.is_null() {
            self.input = false;
            return;
        }
        // SAFETY: SetParent links the two window input queues. Restrict focus
        // changes to this viewport and its owning eframe window.
        unsafe {
            if on {
                SetFocus(w);
                self.input = GetFocus() == w && [self.host, w].contains(&GetForegroundWindow());
                self.header().input.store(u32::from(self.input), Release);
            } else {
                SetFocus(self.host);
                ReleaseCapture();
                ClipCursor(ptr::null());
                self.input = false;
            }
        }
    }
    pub fn camera(&self, third: bool) {
        let w = self.window();
        if w.is_null() {
            return;
        }
        let key = if third { b'J' } else { b'H' };
        // SAFETY: posting value-only messages to the owned viewport.
        unsafe {
            let scan = MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) << 16;
            PostMessageW(
                w,
                WM_KEYDOWN,
                usize::from(key),
                isize::try_from(scan | 1).unwrap(),
            );
            PostMessageW(
                w,
                WM_KEYUP,
                usize::from(key),
                isize::try_from(scan | 0xc0000001).unwrap(),
            );
        }
    }
    pub fn stop(&mut self) {
        self.stopping = true;
        self.header().exit.store(1, Release);
        let w = self.window();
        if !w.is_null() {
            self.focus(false);
            // SAFETY: WM_CLOSE requests the game's normal shutdown.
            unsafe {
                PostMessageW(w, WM_CLOSE, 0, 0);
            }
        }
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        let w = self.window();
        // Win32 can keep the viewport active when it becomes a child.
        // SAFETY: these calls only query our current window/input queue.
        let active = unsafe {
            let foreground = GetForegroundWindow();
            !foreground.is_null() && [self.host, w].contains(&foreground)
        };
        // SAFETY: observe our own foreground/focus state. Never capture
        // input again automatically after switching to another program.
        let focus = unsafe { GetFocus() };
        let menu_focus = focus == self.host && self.header().menu.load(Acquire) != 0;
        if self.input && (w.is_null() || !active || (focus != w && !menu_focus)) {
            self.header().input.store(0, Release);
            self.input = false;
        }
        // SAFETY: query only the local capture shortcut while our app is active.
        let chord = unsafe { active && GetAsyncKeyState(17) < 0 && GetAsyncKeyState(18) < 0 };
        if chord && !self.shortcut {
            self.focus(!self.input)
        }
        self.shortcut = chord;
        let header = self.header();
        if header.ready.load(Acquire) != 1 {
            return;
        }
        let w = header.width.load(Relaxed) as usize;
        let h = header.height.load(Relaxed) as usize;
        if !(1..=3840).contains(&w) || !(1..=2160).contains(&h) {
            self.stop();
            return;
        }
        let len = w.saturating_mul(h).saturating_mul(4);
        // SAFETY: the producer owns the pixel region only when ready == 0.
        // The bounds above guarantee len <= MAX_BYTES. Make an owned copy
        // before handing the buffer back to the producer.
        let pixels = unsafe {
            std::slice::from_raw_parts(self.view.Value.cast::<Header>().add(1).cast::<u8>(), len)
        };
        let mut image = ColorImage::from_rgba_premultiplied([w, h], pixels);
        header.ready.store(0, Release);
        // UE1 can leave arbitrary values in the back buffer's alpha channel.
        for pixel in image.pixels_mut() {
            *pixel = egui::Color32::from_rgb(pixel.r(), pixel.g(), pixel.b());
        }
        let options = if self.linear {
            egui::TextureOptions::LINEAR
        } else {
            egui::TextureOptions::NEAREST
        };
        match &mut self.texture {
            Some(t) => t.set(image, options),
            None => {
                self.texture = Some(ctx.load_texture("UE1", image, options));
                self.focus(true);
            }
        }
        self.count = self.count.saturating_add(1);
        if self.sample.elapsed().as_secs_f32() >= 1. {
            self.fps = self.count;
            self.count = 0;
            self.sample = Instant::now();
        }
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        MOUSE.with_borrow_mut(|m| *m = Mouse::default());
        self.header().exit.store(1, Release);
        // SAFETY: no outstanding host pixel slices survive update().
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.mapping);
        }
    }
}

#[test]
fn click_positions_survive_frame_and_counter_boundaries() {
    let h = Header::default();
    h.read.store(u32::MAX, Relaxed);
    h.write.store(u32::MAX, Relaxed);
    Display::queue(&h, 3839 | (2159 << 12), 1, true);
    Display::queue(&h, 20 | (30 << 12), 1, false);
    assert_eq!(h.write.load(Acquire), 1);
    assert_eq!(
        h.clicks[15].load(Relaxed),
        0x8100_0000 | (2159 << 12) | 3839
    );
    assert_eq!(h.clicks[0].load(Relaxed), 0x0100_0000 | (30 << 12) | 20);
}

#[test]
fn cursor_tracks_fitted_image() {
    let size = egui::vec2(1920., 1080.);
    for scale in [0.5, 0.625, 1., 1.5] {
        let rect = egui::Rect::from_min_size(egui::pos2(40., 64.), size * scale);
        assert_eq!(map_cursor(rect, size, rect.center()), 960 | (540 << 12));
        assert_eq!(map_cursor(rect, size, rect.min), 0);
        assert_eq!(map_cursor(rect, size, rect.max), 1919 | (1079 << 12));
        assert_eq!(map_cursor(rect, size, egui::pos2(41., 63.)), NO_CURSOR);
    }
}
