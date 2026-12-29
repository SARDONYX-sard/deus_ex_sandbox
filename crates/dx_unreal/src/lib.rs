pub mod fonts;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub fn checked(system: &Path, name: &str, hash: &str) -> io::Result<Vec<u8>> {
    let data = fs::read(system.join(name))?;
    let digest = Sha256::digest(&data);
    if hash.len() != 64
        || !hash
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .zip(digest.iter())
            .all(|(pair, b)| {
                std::str::from_utf8(pair)
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    == Some(*b)
            })
    {
        return Err(io::Error::other(format!("{name} は未対応の版です")));
    }
    Ok(data)
}
pub const ENGINE: &str = "3f19d7cee6ce73fa476c097a90fdf2ebb67cf4ad94f2b801c452a09e1ef3e63f";
pub const EXTENSION: &str = "18a12b4f6946c617ba2107b6d3ab346570848b50bb608e47b9c9afc573ed0f07";
pub const GAME: &str = "4f272c54a10ac7ec22001849dbc57b9ce98859bc6a3a1a00c329b0e73b95b208";

// Positive UE1 compact indices. The first byte reserves bit 7 for the sign.
pub fn compact(mut n: usize) -> Vec<u8> {
    let mut out = vec![n.to_le_bytes()[0] & 63];
    n >>= 6;
    while n != 0 {
        let flag = if out.len() == 1 { 64 } else { 128 };
        *out.last_mut().unwrap() |= flag;
        out.push(n.to_le_bytes()[0] & 127);
        n >>= 7;
    }
    out
}

pub fn camera(engine: &mut Vec<u8>, distance: f32, side: f32) {
    // Only the local BehindView command. Leave the global cheats flag untouched.
    // Save the explicit J/H choice in the player class default. Scripted
    // camera changes only modify the instance. EX_DefaultVariable = 0x02.
    engine[144351 + 17] = 30;
    engine[144351 + 21..144351 + 32]
        .copy_from_slice(&[0x14, 0x2d, 2, 0x46, 1, 0x2d, 0, 0x43, 0x24, 0x0b, 0x0b]);
    // Both this command and Conversation.EndState read the saved default.
    engine[144351 + 38..144351 + 41].copy_from_slice(&[2, 0x46, 1]);
    let old = &engine[1311338..1311338 + 146];
    // Script offsets count expanded UObject references (4 bytes), unlike disk offsets.
    // if (Dist == 150.0) ...  Other callers (death and spectating) keep the stock script.
    let mut code = vec![7, 0, 0, 0xb4, 0, 0x75, 0x13, 0x1e];
    code.extend(150f32.to_le_bytes());
    code.push(0x16);
    // CameraLocation.Z += EyeHeight, using the same struct member as PlayerCalcView.
    code.extend([0xb8, 0x36, 0x8f, 0, 0x55, 0x0d, 1, 0x3e, 0x16]);
    // Dist = distance + clearance
    const GAP: u8 = 10;
    code.extend([0x0f, 0, 0x75, 0x13, 0x1e]);
    code.extend((distance + f32::from(GAP)).to_le_bytes());
    // A normalized shoulder vector keeps the trace and hit-distance projection aligned.
    code.extend(&old[21..34]);
    let length = distance.hypot(side);
    code.extend((distance / length).to_le_bytes());
    code.extend((-side / length).to_le_bytes());
    code.extend(0f32.to_le_bytes());
    code.extend(&old[46..50]);
    // Additional VM lengths: conditional 15, eye adjustment 17, assignment 11.
    // Trace uses View directly instead of vector(CameraRotation), saving one byte.
    const DELTA: u16 = 15 + 17 + 11 - 1;
    code.push(7);
    code.extend((122u16 + DELTA).to_le_bytes());
    code.extend(&old[53..73]);
    code.extend([GAP, 0x16, 0, 0x54, 0x13]);
    code.extend(&old[79..110]);
    code.extend((133u16 + DELTA).to_le_bytes());
    code.extend(&old[112..124]);
    // FMax(ViewDist - GAP, 0.0) prevents passing through the player at a wall.
    code.push(0xf5);
    code.extend(&old[124..130]);
    code.extend([GAP, 0x16, 0x1e, 0, 0, 0, 0, 0x16]);
    code.extend(&old[132..137]);
    // Use View as scratch now that the shoulder trace has completed.
    // View = Location; View.Z += BaseEyeHeight (the instant-hit origin).
    code.extend([0x0f, 0, 0x54, 0x13, 1, 8]);
    code.extend([0xb8, 0x36, 0x8f, 0, 0x54, 0x13, 1, 47, 0x16]);
    // Trace(HitLocation,HitNormal,View + 20000*vector(ViewRotation),View,true)
    // Set only CameraRotation so aim error and weapon spread still apply.
    // JumpIfNot, object comparison, native Trace and its five arguments,
    // then EndFunctionParms, None and EndFunctionParms.
    const TRACE_END_POINT: u16 = 1 + 5 + 1 + 5 + 1 + 5 + 1 + 1;
    const TRACE_LEN: u16 = 3 + 1 + 2 + 5 + 5 + TRACE_END_POINT + 5 + 1 + 3;
    const RETURN: u16 = 159 + DELTA + 7 - 2 + 11 + 17 + TRACE_LEN + 19;
    code.push(7);
    code.extend(RETURN.to_le_bytes());
    code.extend([
        0x77, 0x61, 0x15, 0, 0x77, 0x1a, 0, 0x7b, 0x25, 0xd7, 0, 0x54, 0x13, 0xd5, 0x1e,
    ]);
    code.extend(20000f32.to_le_bytes());
    code.extend([
        0x39, 1, 0x11, 0x16, 0x16, 0, 0x54, 0x13, 0x27, 0x16, 0x2a, 0x16,
    ]);
    code.extend([
        0x0f, 0, 0x74, 0x13, 0x50, 0xd8, 0, 0x77, 0x1a, 0, 0x55, 0x0d, 0x16, 4, 11,
    ]);
    const FALLBACK: u16 = RETURN + 2;
    code[1..3].copy_from_slice(&FALLBACK.to_le_bytes());
    code.extend(&old[21..51]);
    code.extend((FALLBACK + 122).to_le_bytes());
    code.extend(&old[53..110]);
    code.extend((FALLBACK + 133).to_le_bytes());
    code.extend(&old[112..139]);
    let mut function = old[..17].to_vec();
    function.extend(u32::from(FALLBACK + 159).to_le_bytes());
    function.extend(code);
    function.extend(&old[139..]);
    // Relocate only this export. Preserve every other serial offset.
    let mut entry = compact(function.len());
    entry.extend(compact(engine.len()));
    engine[1405802..1405808].copy_from_slice(&entry);
    engine.extend(function);
}

pub fn brighten(data: &mut [u8], amount: u8) {
    // Extension.u palettes 2 and 3 are shared by the Japanese Small and Mini atlases.
    // Only modify the upper grayscale ramp. Index 0 is transparent.
    for start in [34302usize, 35329] {
        for rgba in data[start..][543..1027].as_chunks_mut::<4>().0 {
            for channel in &mut rgba[..3] {
                let boost = u16::from(255u8.saturating_sub(*channel))
                    .saturating_mul(u16::from(amount.min(100)))
                    / 100;
                *channel = channel.saturating_add(boost.to_le_bytes()[0]);
            }
        }
    }
}

/// Read a compact signed index in a verified UE1 package.
pub fn read_index(data: &[u8], p: &mut usize) -> i32 {
    let x = data[*p];
    *p = p.saturating_add(1);
    let mut n = i32::from(x & 63);
    let mut more = x & 64;
    let mut shift = 6u32;
    while more != 0 {
        let byte = data[*p];
        *p = p.saturating_add(1);
        n |= i32::from(byte & 127) << shift;
        shift = shift.saturating_add(7);
        more = byte & 128;
    }
    if x & 128 != 0 { n.saturating_neg() } else { n }
}

#[test]
fn export_indices() {
    assert_eq!(compact(146), [0x52, 2]);
    assert_eq!(compact(1311338), [0x6a, 0x89, 0xa0, 1]);
    for n in [0, 1, 63, 64, 8191, 8192, 1406805, 3846269] {
        assert_eq!(read_index(&compact(n), &mut 0), i32::try_from(n).unwrap());
    }
}
#[test]
fn palette_keeps_transparency() {
    let mut data = vec![69; 37000];
    let original = data.clone();
    brighten(&mut data, 0);
    assert_eq!(data, original);
    brighten(&mut data, 100);
    for start in [34302usize, 35329] {
        assert_eq!(data[start + 3], 69);
        assert_eq!(&data[start + 543..start + 547], &[255, 255, 255, 69]);
    }
}

pub fn restore_camera(game: &mut Vec<u8>) {
    // DeusExPlayer.Conversation.EndState: restore Default.bBehindView
    // instead of unconditionally selecting first person.
    let mut end = game[4293058..4293118].to_vec();
    assert_eq!(&end[36..42], &[0x14, 0x2d, 1, 0xda, 7, 0x28]);
    end[18] = 49;
    end.splice(41..42, [0x2d, 2, 0xda, 7]);
    let mut entry = compact(end.len());
    entry.extend(compact(game.len()));
    game[5361535..5361540].copy_from_slice(&entry);
    game.extend(end);
}
