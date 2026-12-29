use dx_unreal as patch;
#[path = "../renderer/protocol.rs"]
pub mod protocol;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
pub const ROOT: &str = r"E:\STEAM\steamapps\common\Deus Ex";
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub meiryo: bool,
    pub resolution: (u32, u32),
    pub fov: u32,
    pub distance: f32,
    pub side: f32,
    pub contrast: u8,
    pub camera: bool,
    pub fullscreen: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            meiryo: true,
            resolution: (1920, 1080),
            fov: 95,
            distance: 100.,
            side: 24.,
            contrast: 45,
            camera: true,
            fullscreen: false,
        }
    }
}

fn copy_assets(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_assets(&item.path(), &target)?;
        } else if kind.is_file()
            && !target.exists()
            && !item.file_name().eq_ignore_ascii_case("Running.ini")
            && !matches!(
                target.extension().and_then(|e| e.to_str()),
                Some("log" | "tmp")
            )
        {
            let tmp = target.with_added_extension("part");
            fs::copy(item.path(), &tmp)?;
            fs::rename(tmp, target)?;
        }
    }
    Ok(())
}

// Preserve CP932 bytes and original line endings.
fn edit(bytes: &[u8], values: &[(&str, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in bytes.split_inclusive(|b| *b == 10) {
        if let Some(eq) = line.iter().position(|b| *b == b'=')
            && let Some((_, v)) = values
                .iter()
                .find(|(k, _)| line[..eq].eq_ignore_ascii_case(k.as_bytes()))
        {
            out.extend(&line[..=eq]);
            out.extend(v.as_bytes());
            let end = line
                .iter()
                .position(|b| matches!(*b, 10 | 13))
                .unwrap_or(line.len());
            out.extend(&line[end..]);
        } else {
            out.extend(line);
        }
    }
    out
}

pub fn data_dir() -> PathBuf {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    // Keep one working tree for debug, release and xtask during development.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    if dir.starts_with(workspace.join("target")) {
        workspace.join("dx_data")
    } else {
        dir.join("dx_data")
    }
}
pub fn prepare(root: &Path, s: Settings) -> io::Result<PathBuf> {
    if !(65.0..=175.).contains(&s.distance)
        || !(-40.0..=40.).contains(&s.side)
        || s.contrast > 100
        || !(75..=110).contains(&s.fov)
    {
        return Err(io::Error::other("Invalid camera or font setting"));
    }
    let src = root.join("System");
    // WinDrv's OpenWindow explicitly requests SW_SHOWNOACTIVATE before
    // OpenGL starts. Defer visibility until DXFrame embeds the clipped child.
    let mut window = patch::checked(
        &src,
        "WinDrv.dll",
        "a6b79e86d1fbf690d90ed7d8f60114d97f2b1fddcabfc284dcd08710b3878bf6",
    )?;
    window[0x76dd] = 0; // SW_HIDE
    let mut renderer = patch::checked(
        &src,
        "OpenGLDrv.dll",
        "ba556b2358f08d51d4832a697b139612f042da896c34ddfd2ccd0c418769ac28",
    )?;
    // Select our frame output for this renderer's dynamic pixel format and
    // presentation API. Leave its system imports and the Steam files intact.
    for (at, name) in [
        (79304, "DXFrame.dll"),
        (80288, "DxPresent"),
        (80304, "DxSet"),
        (80324, "DxGet"),
        (80344, "DxDescribe"),
        (80368, "DxChoose"),
    ] {
        let dst = &mut renderer[at..];
        dst[..name.len()].copy_from_slice(name.as_bytes());
        dst[name.len()] = 0;
    }
    let base = data_dir();
    if root.canonicalize()? == base.canonicalize().unwrap_or_default() {
        return Err(io::Error::other("Select the original game directory"));
    }
    let system = base.join("System");
    let mut engine = patch::checked(&src, "Engine.u", patch::ENGINE)?;
    let mut fonts = patch::checked(&src, "Extension.u", patch::EXTENSION)?;
    let mut game = patch::checked(&src, "DeusEx.u", patch::GAME)?;
    if s.camera {
        patch::camera(&mut engine, s.distance, s.side);
        patch::restore_camera(&mut game);
        // IsHighlighted normally returns false immediately in BehindView.
        // Keep all subsequent actor visibility and gameplay checks.
        game[3534325 + 29..3534325 + 31].fill(0x0b);
    }
    if s.meiryo {
        let face = fs::read("C:/Windows/Fonts/meiryo.ttc")
            .map_err(|e| io::Error::new(e.kind(), format!("Meiryo: {e}")))?;
        patch::fonts::rasterize(&mut fonts, &face)?;
    }
    patch::brighten(&mut fonts, s.contrast);
    for dir in ["System", "Maps", "Textures", "Music", "Sounds", "Help"] {
        copy_assets(&root.join(dir), &base.join(dir))?;
    }
    for dir in ["Save", "Cache"] {
        fs::create_dir_all(base.join(dir))?;
    }
    dx_translation::apply(&src, &system, &base.join("translation.json"))?;
    fs::write(system.join("Engine.u"), engine)?;
    fs::write(system.join("DeusEx.u"), game)?;
    fs::write(system.join("Extension.u"), fonts)?;
    fs::write(
        system.join("DXFrame.dll"),
        include_bytes!(concat!(env!("OUT_DIR"), "/DXFrame.dll")),
    )?;
    fs::write(system.join("WinDrv.dll"), window)?;
    fs::write(system.join("OpenGLDrv.dll"), renderer)?;
    let ini = system.join("DeusEx.ini");
    let renderer = "OpenGLDrv.OpenGLRenderDevice";
    let (w, h) = s.resolution;
    let config = edit(
        &fs::read(&ini)?,
        &[
            ("GameRenderDevice", renderer.into()),
            ("RenderDevice", renderer.into()),
            ("WindowedRenderDevice", renderer.into()),
            ("StartupFullscreen", "False".into()),
            ("WindowedViewportX", w.to_string()),
            ("WindowedViewportY", h.to_string()),
            ("FullscreenViewportX", w.to_string()),
            ("FullscreenViewportY", h.to_string()),
            ("FullscreenColorBits", "32".into()),
            ("WindowedColorBits", "32".into()),
            ("UseTrilinear", "True".into()),
            ("MaxAnisotropy", "8".into()),
            ("DetailTextures", "True".into()),
            ("ScreenFlashes", "False".into()),
            ("CacheSizeMegs", "64".into()),
        ],
    );
    fs::write(ini, config)?;
    let ini = system.join("User.ini");
    let config = edit(
        &fs::read(&ini)?,
        &[
            ("Bob", "0.000000".into()),
            ("DefaultFOV", format!("{}.000000", s.fov)),
            ("DesiredFOV", format!("{}.000000", s.fov)),
            ("J", if s.camera { "BehindView 1" } else { "" }.into()),
            ("H", if s.camera { "BehindView 0" } else { "" }.into()),
        ],
    );
    fs::write(ini, config)?;
    Ok(system)
}

#[test]
fn preserve_legacy_text() {
    assert_eq!(
        edit(b"\x82\xa0\r\nj=\r\nJ=\nOther=J=", &[("J", "test".into())]),
        b"\x82\xa0\r\nj=test\r\nJ=test\nOther=J="
    );
}
