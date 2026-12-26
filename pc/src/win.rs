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

/// La app va por delante de lo que haya en segundo plano: ni la música ni las
/// animaciones se cortan aunque el equipo esté ocupado.
pub fn boost() {
    use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
    unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
}
/// Este hilo hace trabajo que puede esperar: no le quita sitio al dibujo.
pub fn lazy(on: bool) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), if on { THREAD_PRIORITY_LOWEST } else { THREAD_PRIORITY_NORMAL }) };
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
/// `show = false` la deja abierta pero tapada por Windows: así se pinta antes de
/// verse y no asoma el fondo blanco de una ventana recién creada.
pub fn accessory(title: &str, show: bool) -> bool {
    use windows_sys::Win32::{
        Graphics::{
            Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
            Gdi::{CreateRectRgn, SetWindowRgn},
        },
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, IsWindowVisible, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE,
            WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
        },
    };
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if h.is_null() || pid != std::process::id() {
            return false;
        }
        let cloak = !show as i32;
        DwmSetWindowAttribute(h, DWMWA_CLOAK as u32, &cloak as *const i32 as *const _, 4);
        // Sin marco de Windows: su sombra dibujaba un rectángulo alrededor.
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let bare = (style & !((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU) as isize)) | WS_POPUP as isize;
        if style != bare {
            SetWindowLongPtrW(h, GWL_STYLE, bare);
            SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
            // La primera fila no es nuestra (Windows la pinta de blanco): fuera.
            SetWindowRgn(h, CreateRectRgn(0, 1, 10_000, 10_000), 1);
        }
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let new = (old | WS_EX_TOOLWINDOW as isize) & !((WS_EX_APPWINDOW | WS_EX_WINDOWEDGE) as isize);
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

/// Abre una dirección en el navegador del usuario.
pub fn open_url(url: &str) {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    // En las pruebas hace de navegador la propia app.
    if cfg!(feature = "prueba") && std::env::var_os("POPMUSIC_NUBE").is_some() {
        let u = url.to_string();
        std::thread::spawn(move || crate::net::AGENT.get(&u).call().is_ok());
        return;
    }
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

/// Cifra datos para que solo los lea este usuario de Windows.
pub fn protect(b: &[u8]) -> Option<Vec<u8>> {
    crypt(b, true)
}
pub fn unprotect(b: &[u8]) -> Option<Vec<u8>> {
    crypt(b, false)
}
fn crypt(b: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };
    let i = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let mut o = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let n = std::ptr::null();
    unsafe {
        let ok = if lock {
            CryptProtectData(&i, n, n as _, n as _, n as _, CRYPTPROTECT_UI_FORBIDDEN, &mut o)
        } else {
            CryptUnprotectData(&i, std::ptr::null_mut(), n as _, n as _, n as _, CRYPTPROTECT_UI_FORBIDDEN, &mut o)
        };
        if ok == 0 || o.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        LocalFree(o.pbData as _);
        Some(v)
    }
}
