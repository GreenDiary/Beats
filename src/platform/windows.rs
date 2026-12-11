//! Windows 11 native integration: AppUserModelID, DWM dark/rounded frame,
//! Taskbar hover thumbnail controls (Prev / Play-Pause / Next), global media keys, system tray.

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
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon as TrayIconImage, TrayIcon, TrayIconBuilder};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, CreateIcon, DestroyIcon, GetForegroundWindow, RegisterWindowMessageW,
        SetWindowLongPtrW, GWLP_WNDPROC, HICON, WM_COMMAND, WNDPROC,
    };

    const THBN_CLICKED: u16 = 0x1800;
    const THB_ICON: u32 = 0x2;
    const THB_TOOLTIP: u32 = 0x4;
    const THB_FLAGS: u32 = 0x8;
    const THBF_ENABLED: u32 = 0x0;

    const BTN_PREV_ID: u32 = 1001;
    const BTN_PLAY_ID: u32 = 1002;
    const BTN_NEXT_ID: u32 = 1003;

    const CLSID_TASKBAR_LIST: GUID = GUID {
        data1: 0x56fdf344,
        data2: 0xfd6d,
        data3: 0x11d0,
        data4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
    };
    const IID_ITASKBAR_LIST3: GUID = GUID {
        data1: 0xea1afb91,
        data2: 0x9e28,
        data3: 0x4b86,
        data4: [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf],
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ThumbButton {
        dw_mask: u32,
        i_id: u32,
        i_bitmap: u32,
        h_icon: HICON,
        sz_tip: [u16; 260],
        dw_flags: u32,
    }

    #[repr(C)]
    struct ITaskbarList3Vtbl {
        // IUnknown (0..2)
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        // ITaskbarList (3..7)
        hr_init: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        add_tab: usize,
        delete_tab: usize,
        activate_tab: usize,
        set_active_alt: usize,
        // ITaskbarList2 (8)
        mark_fullscreen_window: usize,
        // ITaskbarList3 (9..20)
        set_progress_value: usize,
        set_progress_state: usize,
        register_tab: usize,
        unregister_tab: usize,
        set_tab_order: usize,
        set_tab_active: usize,
        thumb_bar_add_buttons:
            unsafe extern "system" fn(*mut c_void, HWND, u32, *const ThumbButton) -> HRESULT,
        thumb_bar_update_buttons:
            unsafe extern "system" fn(*mut c_void, HWND, u32, *const ThumbButton) -> HRESULT,
    }

    #[repr(C)]
    struct ITaskbarList3 {
        vtbl: *const ITaskbarList3Vtbl,
    }

    static TASKBAR_EVENTS: OnceLock<Mutex<Vec<PlatformEvent>>> = OnceLock::new();
    static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
    static SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
    static NEEDS_TASKBAR_REATTACH: AtomicBool = AtomicBool::new(false);

    fn events_queue() -> &'static Mutex<Vec<PlatformEvent>> {
        TASKBAR_EVENTS.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn make_tip(s: &str) -> [u16; 260] {
        let mut buf = [0u16; 260];
        for (dst, ch) in buf.iter_mut().zip(s.encode_utf16()) {
            *dst = ch;
        }
        buf
    }

    /// Build a crisp 16x16 white-on-transparent monochrome Win32 HICON from a 16-row ASCII bitmap ('#' = white).
    unsafe fn create_glyph_icon(rows: &[&str; 16]) -> HICON {
        let mut and_mask = [0xFFu8; 32];
        let mut xor_mask = [0x00u8; 32];
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.bytes().take(16).enumerate() {
                if ch == b'#' {
                    let byte_idx = y * 2 + (x / 8);
                    let bit = 7 - (x % 8);
                    and_mask[byte_idx] &= !(1u8 << bit);
                    xor_mask[byte_idx] |= 1u8 << bit;
                }
            }
        }
        CreateIcon(
            std::ptr::null_mut(),
            16,
            16,
            1,
            1,
            and_mask.as_ptr(),
            xor_mask.as_ptr(),
        )
    }

    unsafe extern "system" fn taskbar_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
        if tb_msg != 0 && msg == tb_msg {
            NEEDS_TASKBAR_REATTACH.store(true, Ordering::Relaxed);
        }
        if msg == WM_COMMAND {
            let hi = ((wparam >> 16) & 0xFFFF) as u16;
            let lo = (wparam & 0xFFFF) as u32;
            if hi == THBN_CLICKED {
                let ev = match lo {
                    BTN_PREV_ID => Some(PlatformEvent::Prev),
                    BTN_PLAY_ID => Some(PlatformEvent::PlayPause),
                    BTN_NEXT_ID => Some(PlatformEvent::Next),
                    _ => None,
                };
                if let Some(e) = ev {
                    if let Ok(mut q) = events_queue().lock() {
                        q.push(e);
                    }
                    return 0;
                }
            }
        }
        let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
        if orig != 0 {
            let proc: WNDPROC = std::mem::transmute(orig);
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        } else {
            0
        }
    }

    struct TaskbarThumbBar {
        hwnd: HWND,
        tbl: *mut ITaskbarList3,
        ico_prev: HICON,
        ico_play: HICON,
        ico_pause: HICON,
        ico_next: HICON,
        last_playing: Option<bool>,
    }

    impl TaskbarThumbBar {
        fn attach(hwnd: HWND) -> Option<Self> {
            if hwnd.is_null() {
                return None;
            }
            unsafe {
                let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
                let mut raw: *mut c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(
                    &CLSID_TASKBAR_LIST,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ITASKBAR_LIST3,
                    &mut raw,
                );
                if hr < 0 || raw.is_null() {
                    return None;
                }
                let tbl = raw as *mut ITaskbarList3;
                let init_hr = ((*(*tbl).vtbl).hr_init)(raw);
                if init_hr < 0 {
                    ((*(*tbl).vtbl).release)(raw);
                    return None;
                }

                // Subclass window once to receive THBN_CLICKED WM_COMMAND notifications
                let hwnd_val = hwnd as isize;
                if SUBCLASSED_HWND.swap(hwnd_val, Ordering::SeqCst) != hwnd_val {
                    let msg_name: Vec<u16> = OsStr::new("TaskbarButtonCreated")
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    TASKBAR_CREATED_MSG
                        .store(RegisterWindowMessageW(msg_name.as_ptr()), Ordering::Relaxed);
                    let prev = SetWindowLongPtrW(
                        hwnd,
                        GWLP_WNDPROC,
                        taskbar_wndproc as *const () as isize,
                    );
                    ORIG_WNDPROC.store(prev, Ordering::SeqCst);
                }

                let ico_prev = create_glyph_icon(&[
                    "................",
                    "................",
                    "..##........##..",
                    "..##.......###..",
                    "..##......####..",
                    "..##.....#####..",
                    "..##....######..",
                    "..##...#######..",
                    "..##...#######..",
                    "..##....######..",
                    "..##.....#####..",
                    "..##......####..",
                    "..##.......###..",
                    "..##........##..",
                    "................",
                    "................",
                ]);
                let ico_play = create_glyph_icon(&[
                    "................",
                    "................",
                    "....##..........",
                    "....####........",
                    "....######......",
                    "....########....",
                    "....##########..",
                    "....###########.",
                    "....###########.",
                    "....##########..",
                    "....########....",
                    "....######......",
                    "....####........",
                    "....##..........",
                    "................",
                    "................",
                ]);
                let ico_pause = create_glyph_icon(&[
                    "................",
                    "................",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "...###....###...",
                    "................",
                    "................",
                ]);
                let ico_next = create_glyph_icon(&[
                    "................",
                    "................",
                    "..##........##..",
                    "..###.......##..",
                    "..####......##..",
                    "..#####.....##..",
                    "..######....##..",
                    "..#######...##..",
                    "..#######...##..",
                    "..######....##..",
                    "..#####.....##..",
                    "..####......##..",
                    "..###.......##..",
                    "..##........##..",
                    "................",
                    "................",
                ]);

                let buttons = [
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PREV_ID,
                        i_bitmap: 0,
                        h_icon: ico_prev,
                        sz_tip: make_tip("Previous Track"),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PLAY_ID,
                        i_bitmap: 0,
                        h_icon: ico_play,
                        sz_tip: make_tip("Play"),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_NEXT_ID,
                        i_bitmap: 0,
                        h_icon: ico_next,
                        sz_tip: make_tip("Next Track"),
                        dw_flags: THBF_ENABLED,
                    },
                ];
                let _ = ((*(*tbl).vtbl).thumb_bar_add_buttons)(
                    raw,
                    hwnd,
                    buttons.len() as u32,
                    buttons.as_ptr(),
                );

                Some(Self {
                    hwnd,
                    tbl,
                    ico_prev,
                    ico_play,
                    ico_pause,
                    ico_next,
                    last_playing: Some(false),
                })
            }
        }

        fn set_playing(&mut self, playing: bool) {
            if self.last_playing == Some(playing) {
                return;
            }
            self.last_playing = Some(playing);
            unsafe {
                let btn = ThumbButton {
                    dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    i_id: BTN_PLAY_ID,
                    i_bitmap: 0,
                    h_icon: if playing { self.ico_pause } else { self.ico_play },
                    sz_tip: make_tip(if playing { "Pause" } else { "Play" }),
                    dw_flags: THBF_ENABLED,
                };
                let _ = ((*(*self.tbl).vtbl).thumb_bar_update_buttons)(
                    self.tbl as *mut c_void,
                    self.hwnd,
                    1,
                    &btn,
                );
            }
        }
    }

    impl Drop for TaskbarThumbBar {
        fn drop(&mut self) {
            unsafe {
                if !self.tbl.is_null() {
                    ((*(*self.tbl).vtbl).release)(self.tbl as *mut c_void);
                }
                if !self.ico_prev.is_null() {
                    let _ = DestroyIcon(self.ico_prev);
                }
                if !self.ico_play.is_null() {
                    let _ = DestroyIcon(self.ico_play);
                }
                if !self.ico_pause.is_null() {
                    let _ = DestroyIcon(self.ico_pause);
                }
                if !self.ico_next.is_null() {
                    let _ = DestroyIcon(self.ico_next);
                }
            }
        }
    }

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
        thumb_bar: Option<TaskbarThumbBar>,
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
                thumb_bar: None,
            }
        }

        /// Attach Windows 11 Taskbar hover thumbnail toolbar (Prev / Play-Pause / Next) to the main window.
        pub fn attach_taskbar_controls(&mut self) {
            if self.thumb_bar.is_some() {
                return;
            }
            let hwnd = unsafe { GetForegroundWindow() };
            if !hwnd.is_null() {
                self.thumb_bar = TaskbarThumbBar::attach(hwnd);
            }
        }

        /// Update the Taskbar hover Play/Pause button icon & tooltip to match current playback state.
        pub fn set_taskbar_playing(&mut self, playing: bool) {
            if NEEDS_TASKBAR_REATTACH.swap(false, Ordering::Relaxed) {
                let hwnd = self.thumb_bar.as_ref().map(|b| b.hwnd).unwrap_or(std::ptr::null_mut());
                self.thumb_bar = None;
                if !hwnd.is_null() {
                    self.thumb_bar = TaskbarThumbBar::attach(hwnd);
                }
            }
            if let Some(ref mut bar) = self.thumb_bar {
                bar.set_playing(playing);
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
            if let Ok(mut q) = events_queue().lock() {
                if !q.is_empty() {
                    out.extend(q.drain(..));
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
        pub fn attach_taskbar_controls(&mut self) {}
        pub fn set_taskbar_playing(&mut self, _playing: bool) {}
        pub fn poll(&self) -> Vec<PlatformEvent> {
            Vec::new()
        }
    }
}

pub use imp::{apply_dark_rounded_frame, set_app_id, PlatformBridge};
