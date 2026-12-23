//! Windows: teclas multimedia y cartel del sistema, y una sola ventana abierta.
use crate::{
    engine::{Cmd, Handle, Snap},
    text::hd,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use souvlaki::{MediaControlEvent as E, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::time::Duration;
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, SW_HIDE, SW_RESTORE, SetForegroundWindow, ShowWindow},
};

pub struct Media {
    c: MediaControls,
    song: String,
    state: Option<(bool, i64)>,
}
impl Media {
    pub fn new(cc: &eframe::CreationContext<'_>, eng: Handle) -> Option<Self> {
        let RawWindowHandle::Win32(h) = cc.window_handle().ok()?.as_raw() else { return None };
        let cfg = PlatformConfig { display_name: "PoP Music", dbus_name: "popmusic", hwnd: Some(h.hwnd.get() as *mut _) };
        let mut c = MediaControls::new(cfg).ok()?;
        c.attach(move |e| {
            let cmd = match e {
                E::Play => Cmd::SetPlaying(true),
                E::Pause | E::Stop => Cmd::SetPlaying(false),
                E::Toggle => Cmd::Toggle,
                E::Next => Cmd::Next,
                E::Previous => Cmd::Prev,
                E::SetPosition(MediaPosition(d)) => Cmd::Seek(d.as_secs_f64() * 1000.0),
                _ => return,
            };
            eng.send(cmd);
        })
        .ok()?;
        Some(Self { c, song: String::new(), state: None })
    }
    pub fn sync(&mut self, s: &Snap) {
        let Some(t) = s.current() else { return };
        if self.song != t.id {
            self.song = t.id.clone();
            let _ = self.c.set_metadata(MediaMetadata {
                title: Some(&t.title),
                artist: Some(&t.artists),
                album: t.album.as_ref().map(|a| a.title.as_str()),
                cover_url: Some(&hd(&t.cover_url, 500)),
                duration: Some(Duration::from_millis(s.dur.max(0.0) as u64)),
                ..Default::default()
            });
            self.state = None;
        }
        // Se avisa al pausar, al saltar o cada 15 s: no en cada fotograma.
        let k = (s.playing, (s.pos() / 15_000.0) as i64);
        if self.state != Some(k) {
            self.state = Some(k);
            let progress = Some(MediaPosition(Duration::from_millis(s.pos() as u64)));
            let _ = self.c.set_playback(if s.playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } });
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// `false` si ya había una abierta (y la trae al frente).
pub fn single(title: &str) -> bool {
    unsafe {
        CreateMutexW(std::ptr::null(), 0, wide("PoPMusicNativo-unica").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        let h = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
        false
    }
}

/// Quita la píldora de Alt+Tab y de la barra de tareas: la app es una sola ventana.
pub fn accessory(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, IsWindowVisible, SW_SHOWNOACTIVATE, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if h.is_null() || pid != std::process::id() {
            return false;
        }
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let new = (old | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        if old != new {
            // Windows solo lo tiene en cuenta si la ventana se vuelve a mostrar.
            let seen = IsWindowVisible(h) != 0;
            if seen {
                ShowWindow(h, SW_HIDE);
            }
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
            if seen {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        }
        true
    }
}

/// Espera al siguiente refresco de pantalla: con ventana transparente el
/// controlador ignora la sincronía vertical y dibujaría cientos de fps.
pub fn wait_vblank() {
    unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
}

/// Oculta la ventana ya; guardar y salir ocurre después, sin que se note.
pub fn hide(title: &str) {
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if !h.is_null() && pid == std::process::id() {
            ShowWindow(h, SW_HIDE);
        }
    }
}
