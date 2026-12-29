//! Volume belongs to the game's Windows audio session. Do not change the
//! endpoint master volume or sessions for unrelated applications.
#![allow(unsafe_code)]
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Media::Audio::*, System::Com::*},
    core::Interface,
};

#[derive(Default)]
pub struct Mixer {
    applied: Option<(u32, u8, bool)>,
    retry: Option<Instant>,
    pub unavailable: bool,
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: constructed only after a successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() }
    }
}

fn set(pid: u32, volume: u8, muted: bool) -> windows::core::Result<bool> {
    // SAFETY: COM handles live on the GUI thread and are dropped before
    // the COM apartment. An existing apartment can also service the calls.
    unsafe {
        let _apartment = if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            Some(Apartment)
        } else {
            None
        };
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let mut found = false;
        for index in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(index) else {
                continue;
            };
            let control: IAudioSessionControl2 = session.cast()?;
            if control.GetProcessId().ok() != Some(pid) {
                continue;
            }
            let audio: ISimpleAudioVolume = session.cast()?;
            audio.SetMasterVolume(f32::from(volume.min(100)) / 100., ptr::null())?;
            audio.SetMute(muted, ptr::null())?;
            found = true;
        }
        Ok(found)
    }
}
impl Mixer {
    pub fn update(&mut self, pid: u32, volume: u8, muted: bool) {
        let desired = (pid, volume, muted);
        if self.applied == Some(desired)
            || self
                .retry
                .is_some_and(|t| t.elapsed() < Duration::from_millis(650))
        {
            return;
        }
        self.unavailable = !matches!(set(pid, volume, muted), Ok(true));
        if self.unavailable {
            self.retry = Some(Instant::now())
        } else {
            self.applied = Some(desired);
            self.retry = None
        }
    }
}
