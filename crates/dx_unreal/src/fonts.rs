//! Build the Japanese glyph pages from a local TrueType face. The renderer
//! uses the same metrics for layout and texture sampling, so preserve both.
use crate::read_index;
use ab_glyph::{Font, FontRef, point};
use encoding_rs::SHIFT_JIS;
use std::io;

fn character(slot: usize) -> Option<char> {
    // Each Shift-JIS lead owns 192 slots starting at trail 0x40.
    let slot = slot.checked_sub(256)?;
    let row = u8::try_from(slot / 192).ok()?;
    let lead = if row < 31 {
        0x81u8.checked_add(row)?
    } else {
        0xe0u8.checked_add(row.checked_sub(31)?)?
    };
    let trail = 0x40u8.checked_add(u8::try_from(slot % 192).ok()?)?;
    let pair = [lead, trail];
    let decoded = SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&pair)?;
    decoded.chars().next()
}

// Coordinates come only from the exact Extension.u checked by dx_game.
// A 4x4 supersample resolves fine strokes before quantization to the palette.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "verified 256-wide atlas and at most 16 pixels per cell dimension"
)]
fn paint(font: &FontRef<'_>, ch: char, texture: &mut [u8], [x, y, w, h]: [usize; 4]) {
    if w < 3 || h < 3 || w > 16 || h > 16 || x + w > 256 || (y + h) * 256 > texture.len() {
        return;
    }
    let Some(scale) = font.pt_to_px_scale(h as f32 * 3.0) else {
        return;
    };
    let id = font.glyph_id(ch);
    if id.0 == 0 {
        return;
    }
    let Some(glyph) = font.outline_glyph(id.with_scale_and_position(scale, point(0., 0.))) else {
        return;
    };
    let bounds = glyph.px_bounds();
    let mut ink = [0f32; 256];
    // Keep punctuation at its typographic baseline. Do not stretch small kana.
    let em = h as f32 * 4.;
    let left = (w as f32 * 4. - em) * 0.5 + bounds.min.x;
    let top = em * 0.86 + bounds.min.y;
    glyph.draw(|sx, sy, v| {
        let u = (left + sx as f32) / 4.;
        let vpos = (top + sy as f32) / 4.;
        if u >= 0. && vpos >= 0. && u < w as f32 && vpos < h as f32 {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "nonnegative sample coordinates clipped to the cell"
            )]
            let index = (vpos as usize) * w + u as usize;
            ink[index] += v / 16.;
        }
    });
    if ink.iter().all(|v| *v < 0.045) {
        return;
    }
    for row in 0..h {
        for col in 0..w {
            let value = ink[row * w + col];
            #[expect(
                clippy::cast_possible_truncation,
                reason = "clamped 7-bit grayscale palette index"
            )]
            let color = if value < 0.045 {
                0
            } else {
                128 + (127. * value.min(1.)).round() as u8
            };
            texture[(y + row) * 256 + x + col] = color;
        }
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    reason = "fixed package offsets and counts verified by SHA-256"
)]
pub fn rasterize(bytes: &mut [u8], ttc: &[u8]) -> io::Result<usize> {
    let font = FontRef::try_from_slice(ttc).map_err(|_| io::Error::other("Invalid font"))?;
    let mut exports = vec![(0, 0)];
    let mut p = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    for _ in 0..u32::from_le_bytes(bytes[20..24].try_into().unwrap()) {
        read_index(bytes, &mut p);
        read_index(bytes, &mut p);
        p += 4;
        read_index(bytes, &mut p);
        p += 4;
        let size = read_index(bytes, &mut p) as usize;
        let off = if size > 0 {
            read_index(bytes, &mut p) as usize
        } else {
            0
        };
        exports.push((off, size));
    }
    let mut count = 0;
    for font_id in [1669, 2396] {
        p = exports[font_id].0 + 1;
        let mut slot = 0;
        for _ in 0..read_index(bytes, &mut p) {
            let (off, size) = exports[read_index(bytes, &mut p) as usize];
            let cells = read_index(bytes, &mut p);
            for _ in 0..cells {
                let cell = std::array::from_fn(|_| {
                    let v = u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap());
                    p += 4;
                    v as usize
                });
                if let Some(ch) = character(slot) {
                    paint(&font, ch, &mut bytes[off + 58..off + size - 10], cell);
                    count += 1;
                }
                slot += 1;
            }
        }
    }
    Ok(count)
}

#[test]
fn atlas_mapping() {
    assert_eq!(character(0x220), Some('あ'));
    assert_eq!(character(0x2a0), Some('チ'));
    assert_eq!(character(0x140), Some('÷'));
    assert_eq!(character(65), None);
    assert_eq!(character(0x13f), None);
}
