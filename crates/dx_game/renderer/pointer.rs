//! Use the game's own absolute UI coordinates on the renderer thread.
use super::{Handle, Header, NO_CURSOR};
use std::sync::atomic::Ordering::*;
use std::{ffi::c_char, ptr};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const c_char) -> Handle;
    fn GetProcAddress(module: Handle, symbol: *const c_char) -> Handle;
}
type Find = unsafe extern "C" fn(Handle, Handle, *const c_char, i32) -> Handle;
type Class = unsafe extern "C" fn() -> Handle;
type Grab = unsafe extern "thiscall" fn(Handle) -> i32;
type Position = unsafe extern "thiscall" fn(Handle, f32, f32) -> i32;
type Process = unsafe extern "thiscall" fn(Handle, i32, i32, f32) -> i32;
pub struct Pointer {
    find: Find,
    class: Class,
    grab: Grab,
    set: Position,
    process: Process,
    name: String,
    next: u32,
    scan: u32,
}
impl Pointer {
    pub fn open() -> Option<Self> {
        // SAFETY: these are the x86 C++ exports of the Steam game's loaded
        // modules. The mangled names include the calling conventions and types.
        unsafe {
            let core = GetModuleHandleA(c"Core.dll".as_ptr());
            let ext = GetModuleHandleA(c"Extension.dll".as_ptr());
            if core.is_null() || ext.is_null() {
                return None;
            }
            macro_rules! symbol {
                ($module:expr,$name:expr,$ty:ty) => {{
                    let p = GetProcAddress($module, $name.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<Handle, $ty>(p)
                }};
            }
            Some(Self {
                find: symbol!(
                    core,
                    c"?StaticFindObject@UObject@@SAPAV1@PAVUClass@@PAV1@PBDH@Z",
                    Find
                ),
                class: symbol!(ext, c"?StaticClass@XRootWindow@@SAPAVUClass@@XZ", Class),
                grab: symbol!(ext, c"?IsMouseGrabbed@XRootWindow@@QAEHXZ", Grab),
                set: symbol!(ext, c"?SetMousePosition@XRootWindow@@QAEHMM@Z", Position),
                process: symbol!(
                    ext,
                    c"?Process@XRootWindow@@QAEHW4EInputKey@@W4EInputAction@@M@Z",
                    Process
                ),
                name: "DeusExRootWindow0\0".into(),
                next: 1,
                scan: 0,
            })
        }
    }
    pub fn update(&mut self, h: &Header, active: bool) -> bool {
        let end = h.write.load(Acquire);
        let mut start = h.read.load(Relaxed);
        // SAFETY: look up the typed root afresh each frame. UE1 can replace it
        // when changing levels. ANY_PACKAGE is the engine's -1 outer sentinel.
        unsafe {
            let class = (self.class)();
            let lookup = |name: &str| {
                (self.find)(
                    class,
                    ptr::without_provenance_mut(usize::MAX),
                    name.as_ptr().cast(),
                    0,
                )
            };
            let mut root = lookup(&self.name);
            if root.is_null() {
                // Level transitions can reuse the initial name or allocate
                // the next numeric suffix. Only retain the name, never a UObject.
                for index in [0, self.next, self.scan] {
                    let candidate = format!("DeusExRootWindow{index}\0");
                    root = lookup(&candidate);
                    if !root.is_null() {
                        self.name = candidate;
                        self.next = index.wrapping_add(1);
                        break;
                    }
                }
            }
            if root.is_null() {
                self.scan = self.scan.wrapping_add(1);
                if self.scan > self.next {
                    self.scan = 0;
                    self.next = self.next.wrapping_add(1);
                }
                h.read.store(end, Release);
                return false;
            }
            let menu = (self.grab)(root) != 0;
            if menu && active {
                let position = |xy: u32| {
                    (self.set)(root, (xy & 4095) as f32, ((xy >> 12) & 4095) as f32);
                };
                // Move before each press/release, even if both arrived between frames.
                while start != end {
                    let event = h.clicks[start as usize % h.clicks.len()].load(Relaxed);
                    start = start.wrapping_add(1);
                    position(event);
                    let key = ((event >> 24) & 127) as i32;
                    let key = match key {
                        5 => 236,
                        6 => 237,
                        k => k,
                    };
                    let action = if event >> 31 != 0 { 1 } else { 3 }; // IST_Press / IST_Release
                    (self.process)(root, key, action, 0.);
                    if (self.grab)(root) == 0 {
                        break;
                    }
                }
                let cursor = h.cursor.load(Acquire);
                if cursor != NO_CURSOR && (self.grab)(root) != 0 {
                    position(cursor);
                }
            }
            h.read.store(end, Release);
            menu
        }
    }
}
