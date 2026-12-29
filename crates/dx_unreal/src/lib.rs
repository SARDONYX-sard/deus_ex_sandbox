use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub fn checked(system: &Path, name: &str, hash: &str) -> io::Result<Vec<u8>> {
    let data = fs::read(system.join(name))?;
    if format!("{:x}", Sha256::digest(&data)) != hash {
        return Err(io::Error::other(format!("{name} は未対応の版です")));
    }
    Ok(data)
}
pub const ENGINE: &str = "3f19d7cee6ce73fa476c097a90fdf2ebb67cf4ad94f2b801c452a09e1ef3e63f";
pub const EXTENSION: &str = "18a12b4f6946c617ba2107b6d3ab346570848b50bb608e47b9c9afc573ed0f07";
pub const GAME: &str = "4f272c54a10ac7ec22001849dbc57b9ce98859bc6a3a1a00c329b0e73b95b208";

// Positive UE1 compact indices. The first byte reserves bit 7 for the sign.
pub fn compact(mut n: usize) -> Vec<u8> {
    let mut out = vec![(n & 63) as u8];
    n >>= 6;
    while n != 0 {
        let flag = if out.len() == 1 { 64 } else { 128 };
        *out.last_mut().unwrap() |= flag;
        out.push((n & 127) as u8);
        n >>= 7;
    }
    out
}

pub fn camera(engine: &mut Vec<u8>, distance: f32, side: f32) {
    // Only the local BehindView command. Leave the global cheats flag untouched.
    // Two EX_Nothing instructions replace its early Return Nothing.
    engine[144351 + 30..144351 + 32].fill(0x0b);
    let old = &engine[1311338..1311338 + 146];
    // Script offsets count expanded UObject references (4 bytes), unlike disk offsets.
    // if (Dist == 150.0) ...  Other callers (death and spectating) keep the stock script.
    let mut code = vec![7, 0, 0, 0xb4, 0, 0x75, 0x13, 0x1e];
    code.extend(150f32.to_le_bytes());
    code.push(0x16);
    // CameraLocation.Z += EyeHeight, using the same struct member as PlayerCalcView.
    code.extend([0xb8, 0x36, 0x8f, 0, 0x55, 0x0d, 1, 0x3e, 0x16]);
    // Dist = distance + clearance
    const GAP: f32 = 10.;
    code.extend([0x0f, 0, 0x75, 0x13, 0x1e]);
    code.extend((distance + GAP).to_le_bytes());
    // A normalized shoulder vector keeps the trace and hit-distance projection aligned.
    code.extend(&old[21..34]);
    let length = distance.hypot(side);
    code.extend((distance / length).to_le_bytes());
    code.extend((-side / length).to_le_bytes());
    code.extend(0f32.to_le_bytes());
    code.extend(&old[46..50]);
    // Additional VM lengths: conditional 15, eye adjustment 17, assignment 11.
    // Trace uses View directly instead of vector(CameraRotation), saving one byte.
    let delta = 15 + 17 + 11 - 1;
    code.push(7);
    code.extend((122u16 + delta).to_le_bytes());
    code.extend(&old[53..73]);
    code.extend([GAP as u8, 0x16, 0, 0x54, 0x13]);
    code.extend(&old[79..110]);
    code.extend((133u16 + delta).to_le_bytes());
    code.extend(&old[112..124]);
    // FMax(ViewDist - GAP, 0.0) prevents passing through the player at a wall.
    code.push(0xf5);
    code.extend(&old[124..130]);
    code.extend([GAP as u8, 0x16, 0x1e, 0, 0, 0, 0, 0x16]);
    code.extend(&old[132..139]);
    let fallback = 159u16 + delta + 7;
    code[1..3].copy_from_slice(&fallback.to_le_bytes());
    code.extend(&old[21..51]);
    code.extend((fallback + 122).to_le_bytes());
    code.extend(&old[53..110]);
    code.extend((fallback + 133).to_le_bytes());
    code.extend(&old[112..139]);
    let mut function = old[..17].to_vec();
    function.extend(u32::from(fallback + 159).to_le_bytes());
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
    for start in [34302, 35329] {
        for i in 135..=255 {
            let rgb = &mut data[start + 3 + i * 4..start + 6 + i * 4];
            for channel in rgb {
                *channel += ((255 - *channel) as u16 * u16::from(amount) / 100) as u8;
            }
        }
    }
}

/// Read a compact signed index in a verified UE1 package.
pub fn read_index(data: &[u8], p: &mut usize) -> i32 {
    let x = data[*p];
    *p += 1;
    let mut n = i32::from(x & 63);
    let mut more = x & 64;
    let mut shift = 6;
    while more != 0 {
        let byte = data[*p];
        *p += 1;
        n |= i32::from(byte & 127) << shift;
        shift += 7;
        more = byte & 128;
    }
    if x & 128 != 0 { -n } else { n }
}

#[test]
fn export_indices() {
    assert_eq!(compact(146), [0x52, 2]);
    assert_eq!(compact(1311338), [0x6a, 0x89, 0xa0, 1]);
    for n in [0, 1, 63, 64, 8191, 8192, 1406805, 3846269] {
        assert_eq!(read_index(&compact(n), &mut 0), n as i32);
    }
}
#[test]
fn palette_keeps_transparency() {
    let mut data = vec![69; 37000];
    let original = data.clone();
    brighten(&mut data, 0);
    assert_eq!(data, original);
    brighten(&mut data, 100);
    for start in [34302, 35329] {
        assert_eq!(data[start + 3], 69);
        assert_eq!(&data[start + 543..start + 547], &[255, 255, 255, 69]);
    }
}
