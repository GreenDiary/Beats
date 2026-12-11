//! Windows 11 native integration: AppUserModelID, DWM dark/rounded frame, global media keys, system tray.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    PlayPause,
    Next,
    Prev,
    Stop,
    ShowWindow,
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::PlatformEvent;
    use crate::config::APP_ID;
    use global_hotkey::hotkey::{Code, HotKey};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon as TrayIconImage, TrayIcon, TrayIconBuilder};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    pub fn set_app_id() {
        let wide: Vec<u16> = OsStr::new(APP_ID)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }

    pub fn apply_dark_rounded_frame() {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return;
            }
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                20, // DWMWA_USE_IMMERSIVE_DARK_MODE
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let round: i32 = 2; // DWMWCP_ROUND
            let _ = DwmSetWindowAttribute(
                hwnd,
                33, // DWMWA_WINDOW_CORNER_PREFERENCE
                &round as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let border_color: u32 = 0x00222222; // subtle dark 1px border (0x00BBGGRR)
            let _ = DwmSetWindowAttribute(
                hwnd,
                34, // DWMWA_BORDER_COLOR
                &border_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub struct PlatformBridge {
        _hk_mgr: Option<GlobalHotKeyManager>,
        hk_play: u32,
        hk_next: u32,
        hk_prev: u32,
        hk_stop: u32,
        _tray: Option<TrayIcon>,
        id_show: MenuId,
        id_play: MenuId,
        id_next: MenuId,
        id_prev: MenuId,
        id_quit: MenuId,
    }

    impl PlatformBridge {
        pub fn new(icon_rgba: &[u8], w: u32, h: u32) -> Self {
            let mut hk_mgr = GlobalHotKeyManager::new().ok();
            let p = HotKey::new(None, Code::MediaPlayPause);
            let n = HotKey::new(None, Code::MediaTrackNext);
            let pr = HotKey::new(None, Code::MediaTrackPrevious);
            let st = HotKey::new(None, Code::MediaStop);
            if let Some(ref mut m) = hk_mgr {
                let _ = m.register(p);
                let _ = m.register(n);
                let _ = m.register(pr);
                let _ = m.register(st);
            }

            let menu = Menu::new();
            let m_show = MenuItem::new("Show Beats", true, None);
            let m_play = MenuItem::new("Play / Pause", true, None);
            let m_next = MenuItem::new("Next Track", true, None);
            let m_prev = MenuItem::new("Previous Track", true, None);
            let m_quit = MenuItem::new("Quit Beats", true, None);

            let id_show = m_show.id().clone();
            let id_play = m_play.id().clone();
            let id_next = m_next.id().clone();
            let id_prev = m_prev.id().clone();
            let id_quit = m_quit.id().clone();

            let _ = menu.append(&m_show);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&m_play);
            let _ = menu.append(&m_next);
            let _ = menu.append(&m_prev);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&m_quit);

            let tray = TrayIconImage::from_rgba(icon_rgba.to_vec(), w, h)
                .ok()
                .and_then(|ico| {
                    TrayIconBuilder::new()
                        .with_tooltip("Beats")
                        .with_icon(ico)
                        .with_menu(Box::new(menu))
                        .build()
                        .ok()
                });

            Self {
                _hk_mgr: hk_mgr,
                hk_play: p.id(),
                hk_next: n.id(),
                hk_prev: pr.id(),
                hk_stop: st.id(),
                _tray: tray,
                id_show,
                id_play,
                id_next,
                id_prev,
                id_quit,
            }
        }

        pub fn poll(&self) -> Vec<PlatformEvent> {
            let mut out = Vec::new();
            while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                if ev.state == HotKeyState::Pressed {
                    if ev.id == self.hk_play {
                        out.push(PlatformEvent::PlayPause);
                    } else if ev.id == self.hk_next {
                        out.push(PlatformEvent::Next);
                    } else if ev.id == self.hk_prev {
                        out.push(PlatformEvent::Prev);
                    } else if ev.id == self.hk_stop {
                        out.push(PlatformEvent::Stop);
                    }
                }
            }
            while let Ok(ev) = MenuEvent::receiver().try_recv() {
                if ev.id == self.id_show {
                    out.push(PlatformEvent::ShowWindow);
                } else if ev.id == self.id_play {
                    out.push(PlatformEvent::PlayPause);
                } else if ev.id == self.id_next {
                    out.push(PlatformEvent::Next);
                } else if ev.id == self.id_prev {
                    out.push(PlatformEvent::Prev);
                } else if ev.id == self.id_quit {
                    out.push(PlatformEvent::Quit);
                }
            }
            out
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::PlatformEvent;
    pub fn set_app_id() {}
    pub fn apply_dark_rounded_frame() {}
    pub struct PlatformBridge;
    impl PlatformBridge {
        pub fn new(_icon_rgba: &[u8], _w: u32, _h: u32) -> Self {
            Self
        }
        pub fn poll(&self) -> Vec<PlatformEvent> {
            Vec::new()
        }
    }
}

pub use imp::{apply_dark_rounded_frame, set_app_id, PlatformBridge};
