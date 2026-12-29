use std::sync::atomic::AtomicU32;

// Only fixed-width types are shared between the 32-bit renderer and 64-bit UI.
pub const MAX_BYTES: usize = 3840 * 2160 * 4;
pub const BYTES: usize = size_of::<Header>() + MAX_BYTES;
#[repr(C, align(64))]
#[derive(Default)]
pub struct Header {
    pub host: AtomicU32,
    pub viewport: AtomicU32,
    pub width: AtomicU32,
    pub height: AtomicU32,
    pub ready: AtomicU32,
    pub limit: AtomicU32,
    pub exit: AtomicU32,
    pub input: AtomicU32,
    pub resize: AtomicU32,
    pub menu: AtomicU32,
    pub cursor: AtomicU32,
    pub read: AtomicU32,
    pub write: AtomicU32,
    // One producer (winit), one consumer (the game thread). Each event
    // contains x:12, y:12, button:7 and the pressed flag in bit 31.
    pub clicks: [AtomicU32; 16],
}

// Pixel coordinates fit in 12 bits per axis, including at UHD.
pub const NO_CURSOR: u32 = 0x00ff_ffff;

#[test]
fn frame_layout_is_identical_for_both_targets() {
    assert_eq!(size_of::<Header>(), 128);
    assert_eq!(std::mem::offset_of!(Header, ready), 16);
    assert_eq!(BYTES, 33_177_728);
}
