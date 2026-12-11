//! Windows 11 native integration: AppUserModelID, DWM dark/rounded frame, synced window/taskbar icon,
//! Taskbar hover thumbnail controls (ITaskbarList3), Windows SMTC (souvlaki), true borderless fullscreen,
//! global media keys, system tray, and idle RAM working-set trimming.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    PlayPause,
    Play,
    Pause,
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
    use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, PlatformConfig};
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateRoundRectRgn, GetMonitorInfoW, MonitorFromWindow, SetWindowRgn, MONITORINFO,
        MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, ChangeWindowMessageFilterEx, CreateIcon, DestroyIcon, EnumWindows,
        FindWindowW, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
        IsWindowVisible, IsZoomed, LoadImageW, PostMessageW, RegisterWindowMessageW, SendMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow,
        GWLP_WNDPROC, GWL_STYLE, HICON, HWND_TOP, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED,
        MSGFLT_ALLOW, SWP_FRAMECHANGED, SWP_NOOWNERZORDER, SWP_NOZORDER, SWP_SHOWWINDOW,
        SW_MAXIMIZE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WM_COMMAND, WM_SETICON, WNDPROC,
        WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(
            hprocess: HANDLE,
            dwminimumworkingsetsize: usize,
            dwmaximumworkingsetsize: usize,
        ) -> BOOL;
    }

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
        mark_fullscreen_window: unsafe extern "system" fn(*mut c_void, HWND, BOOL) -> HRESULT,
        // ITaskbarList3 (9..16)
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

    static SHARED_EVENTS: OnceLock<Mutex<Vec<PlatformEvent>>> = OnceLock::new();
    static EGUI_CTX: OnceLock<egui::Context> = OnceLock::new();

    fn push_event(ev: PlatformEvent) {
        if let Ok(mut q) = events_queue().lock() {
            q.push(ev);
        }
        if let Some(ctx) = EGUI_CTX.get() {
            ctx.request_repaint();
        }
    }
    static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    static SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
    static NEEDS_TASKBAR_REATTACH: AtomicBool = AtomicBool::new(false);
    static SAVED_WINDOW_RECT: OnceLock<Mutex<Option<RECT>>> = OnceLock::new();
    static SAVED_WINDOW_STYLE: AtomicI32 = AtomicI32::new(0);
    static SAVED_WAS_MAXIMIZED: AtomicBool = AtomicBool::new(false);

    fn events_queue() -> &'static Mutex<Vec<PlatformEvent>> {
        SHARED_EVENTS.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn saved_rect_store() -> &'static Mutex<Option<RECT>> {
        SAVED_WINDOW_RECT.get_or_init(|| Mutex::new(None))
    }

    /// Reliably locate Beats's own main visible top-level HWND by process ID.
    unsafe extern "system" fn enum_main_hwnd_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() {
            let mut rc: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut rc) != 0 && (rc.right - rc.left) >= 600 {
                let slot = &mut *(lparam as *mut HWND);
                *slot = hwnd;
                return 0; // stop enumerating
            }
        }
        1
    }

    fn find_main_hwnd() -> HWND {
        unsafe {
            let cached = MAIN_HWND.load(Ordering::Relaxed) as HWND;
            if !cached.is_null() && IsWindow(cached) != 0 {
                return cached;
            }
            let mut found: HWND = std::ptr::null_mut();
            EnumWindows(Some(enum_main_hwnd_cb), &mut found as *mut HWND as LPARAM);
            if !found.is_null() {
                MAIN_HWND.store(found as isize, Ordering::Relaxed);
            }
            found
        }
    }

    fn make_tip(s: &str) -> [u16; 260] {
        let mut buf = [0u16; 260];
        for (dst, ch) in buf.iter_mut().zip(s.encode_utf16()) {
            *dst = ch;
        }
        buf
    }

    /// Build a crisp 16x16 white-on-transparent monochrome Win32 HICON from a 16-row ASCII bitmap.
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
                    push_event(e);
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

                // Subclass main HWND once to receive THBN_CLICKED & TaskbarButtonCreated
                let hwnd_val = hwnd as isize;
                if SUBCLASSED_HWND.swap(hwnd_val, Ordering::SeqCst) != hwnd_val {
                    let msg_name: Vec<u16> = OsStr::new("TaskbarButtonCreated")
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    let tb_msg = RegisterWindowMessageW(msg_name.as_ptr());
                    TASKBAR_CREATED_MSG.store(tb_msg, Ordering::Relaxed);
                    if tb_msg != 0 {
                        let _ = ChangeWindowMessageFilterEx(
                            hwnd,
                            tb_msg,
                            MSGFLT_ALLOW,
                            std::ptr::null_mut(),
                        );
                    }
                    let _ = ChangeWindowMessageFilterEx(
                        hwnd,
                        WM_COMMAND,
                        MSGFLT_ALLOW,
                        std::ptr::null_mut(),
                    );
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
                let add_hr = ((*(*tbl).vtbl).thumb_bar_add_buttons)(
                    raw,
                    hwnd,
                    buttons.len() as u32,
                    buttons.as_ptr(),
                );
                if add_hr < 0 {
                    // Taskbar button may not be ready yet; clean up and retry on next frame
                    ((*(*tbl).vtbl).release)(raw);
                    let _ = DestroyIcon(ico_prev);
                    let _ = DestroyIcon(ico_play);
                    let _ = DestroyIcon(ico_pause);
                    let _ = DestroyIcon(ico_next);
                    return None;
                }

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
            unsafe {
                let buttons = [
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PREV_ID,
                        i_bitmap: 0,
                        h_icon: self.ico_prev,
                        sz_tip: make_tip("Previous Track"),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PLAY_ID,
                        i_bitmap: 0,
                        h_icon: if playing { self.ico_pause } else { self.ico_play },
                        sz_tip: make_tip(if playing { "Pause" } else { "Play" }),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_NEXT_ID,
                        i_bitmap: 0,
                        h_icon: self.ico_next,
                        sz_tip: make_tip("Next Track"),
                        dw_flags: THBF_ENABLED,
                    },
                ];
                let hr = ((*(*self.tbl).vtbl).thumb_bar_update_buttons)(
                    self.tbl as *mut c_void,
                    self.hwnd,
                    buttons.len() as u32,
                    buttons.as_ptr(),
                );
                if hr >= 0 {
                    self.last_playing = Some(playing);
                }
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

    pub fn apply_dark_rounded_frame() -> bool {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return false;
        }
        unsafe {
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
            let border_color: u32 = 0x00222222;
            let _ = DwmSetWindowAttribute(
                hwnd,
                34, // DWMWA_BORDER_COLOR
                &border_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            sync_hwnd_icon(hwnd);
        }
        true
    }

    unsafe fn sync_hwnd_icon(hwnd: HWND) {
        let hmod = GetModuleHandleW(std::ptr::null());
        let icon_res = 1usize as *const u16;
        let big = LoadImageW(hmod, icon_res, IMAGE_ICON, 48, 48, LR_SHARED);
        if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
        }
        let small = LoadImageW(hmod, icon_res, IMAGE_ICON, 16, 16, LR_SHARED);
        if !small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, small as LPARAM);
        } else if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, big as LPARAM);
        }
    }

    /// Clip a secondary viewport (Mini / Small player) to a crisp native rounded rectangle so no square
    /// black OS corners ever peek outside the card border.
    pub fn apply_rounded_window_region(window_title: &str, radius_px: i32) {
        let wide: Vec<u16> = OsStr::new(window_title)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            if hwnd.is_null() {
                return;
            }
            let round: i32 = 2; // DWMWCP_ROUND
            let _ = DwmSetWindowAttribute(
                hwnd,
                33,
                &round as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            sync_hwnd_icon(hwnd);
            let mut rc: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut rc) != 0 {
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                if w > 40 && h > 40 {
                    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius_px * 2, radius_px * 2);
                    if !rgn.is_null() {
                        let _ = SetWindowRgn(hwnd, rgn, 1);
                    }
                }
            }
        }
    }

    unsafe fn mark_taskbar_fullscreen(hwnd: HWND, enable: bool) {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_TASKBAR_LIST,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ITASKBAR_LIST3,
            &mut raw,
        );
        if hr >= 0 && !raw.is_null() {
            let tbl = raw as *mut ITaskbarList3;
            if ((*(*tbl).vtbl).hr_init)(raw) >= 0 {
                let _ = ((*(*tbl).vtbl).mark_fullscreen_window)(raw, hwnd, if enable { 1 } else { 0 });
            }
            ((*(*tbl).vtbl).release)(raw);
        }
    }

    /// True borderless edge-to-edge fullscreen stretching over the entire monitor & hiding Windows taskbar.
    pub fn set_borderless_fullscreen(enable: bool) {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if enable {
                let was_max = IsZoomed(hwnd) != 0;
                SAVED_WAS_MAXIMIZED.store(was_max, Ordering::Relaxed);
                if was_max {
                    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                }
                let mut cur: RECT = std::mem::zeroed();
                if GetWindowRect(hwnd, &mut cur) != 0 {
                    if let Ok(mut saved) = saved_rect_store().lock() {
                        if saved.is_none() {
                            *saved = Some(cur);
                        }
                    }
                }
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                if SAVED_WINDOW_STYLE.load(Ordering::Relaxed) == 0 {
                    SAVED_WINDOW_STYLE.store(style, Ordering::Relaxed);
                }
                let strip = (WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX) as i32;
                let _ = SetWindowLongW(hwnd, GWL_STYLE, style & !strip);

                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    let r = mi.rcMonitor;
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                    );
                }
                mark_taskbar_fullscreen(hwnd, true);
            } else {
                mark_taskbar_fullscreen(hwnd, false);
                let orig_style = SAVED_WINDOW_STYLE.swap(0, Ordering::Relaxed);
                if orig_style != 0 {
                    let _ = SetWindowLongW(hwnd, GWL_STYLE, orig_style);
                }
                if let Ok(mut saved) = saved_rect_store().lock() {
                    if let Some(r) = saved.take() {
                        let _ = SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            r.left,
                            r.top,
                            (r.right - r.left).max(960),
                            (r.bottom - r.top).max(620),
                            SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                        );
                    }
                }
                if SAVED_WAS_MAXIMIZED.swap(false, Ordering::Relaxed) {
                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                }
            }
        }
    }

    /// Reliably restore and bring the main Beats window to the foreground (e.g. from System Tray).
    pub fn restore_and_focus_window() {
        let hwnd = find_main_hwnd();
        if !hwnd.is_null() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    /// Ask Windows to trim unused working-set pages when idle/minimized to keep RAM minimal.
    pub fn trim_working_set() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    pub struct PlatformBridge {
        _hk_mgr: Option<GlobalHotKeyManager>,
        _tray: Option<TrayIcon>,
        thumb_bar: Option<TaskbarThumbBar>,
        smtc: Option<MediaControls>,
        attach_attempts: u32,
        last_smtc_key: String,
        last_smtc_state: Option<i8>,
    }

    impl PlatformBridge {
        pub fn new(ctx: &egui::Context, icon_rgba: &[u8], w: u32, h: u32) -> Self {
            let _ = EGUI_CTX.set(ctx.clone());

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
            let hk_play = p.id();
            let hk_next = n.id();
            let hk_prev = pr.id();
            let hk_stop = st.id();
            GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
                if ev.state == HotKeyState::Pressed {
                    if ev.id == hk_play {
                        push_event(PlatformEvent::PlayPause);
                    } else if ev.id == hk_next {
                        push_event(PlatformEvent::Next);
                    } else if ev.id == hk_prev {
                        push_event(PlatformEvent::Prev);
                    } else if ev.id == hk_stop {
                        push_event(PlatformEvent::Stop);
                    }
                }
            }));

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

            MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
                if ev.id == id_show {
                    restore_and_focus_window();
                    push_event(PlatformEvent::ShowWindow);
                } else if ev.id == id_play {
                    push_event(PlatformEvent::PlayPause);
                } else if ev.id == id_next {
                    push_event(PlatformEvent::Next);
                } else if ev.id == id_prev {
                    push_event(PlatformEvent::Prev);
                } else if ev.id == id_quit {
                    push_event(PlatformEvent::Quit);
                    let hwnd = find_main_hwnd();
                    if !hwnd.is_null() {
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    }
                }
            }));

            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                {
                    restore_and_focus_window();
                    push_event(PlatformEvent::ShowWindow);
                }
            }));

            let tray = TrayIconImage::from_rgba(icon_rgba.to_vec(), w, h)
                .ok()
                .and_then(|ico| {
                    TrayIconBuilder::new()
                        .with_tooltip("Beats")
                        .with_icon(ico)
                        .with_menu(Box::new(menu))
                        .with_menu_on_left_click(false)
                        .build()
                        .ok()
                });

            Self {
                _hk_mgr: hk_mgr,
                _tray: tray,
                thumb_bar: None,
                smtc: None,
                attach_attempts: 0,
                last_smtc_key: String::new(),
                last_smtc_state: None,
            }
        }

        /// Attach Windows 11 Taskbar hover thumbnail toolbar + Windows SMTC (System Media Transport Controls).
        pub fn ensure_window_integrations(&mut self) {
            let hwnd = find_main_hwnd();
            if hwnd.is_null() {
                return;
            }
            if self.thumb_bar.is_none() && self.attach_attempts < 60 {
                self.attach_attempts += 1;
                self.thumb_bar = TaskbarThumbBar::attach(hwnd);
            }
            if self.smtc.is_none() {
                let config = PlatformConfig {
                    dbus_name: "beats",
                    display_name: "Beats",
                    hwnd: Some(hwnd as *mut c_void),
                };
                if let Ok(mut ctrl) = MediaControls::new(config) {
                    let _ = ctrl.attach(|ev: MediaControlEvent| {
                        let mapped = match ev {
                            MediaControlEvent::Play => Some(PlatformEvent::Play),
                            MediaControlEvent::Pause => Some(PlatformEvent::Pause),
                            MediaControlEvent::Toggle => Some(PlatformEvent::PlayPause),
                            MediaControlEvent::Next => Some(PlatformEvent::Next),
                            MediaControlEvent::Previous => Some(PlatformEvent::Prev),
                            MediaControlEvent::Stop => Some(PlatformEvent::Stop),
                            _ => None,
                        };
                        if let Some(e) = mapped {
                            push_event(e);
                        }
                    });
                    self.smtc = Some(ctrl);
                }
            }
        }

        /// Sync playback status & track metadata to both Taskbar hover buttons and Windows SMTC.
        pub fn sync_playback(
            &mut self,
            playing: bool,
            stopped: bool,
            title: Option<&str>,
            artist: Option<&str>,
            album: Option<&str>,
            cover_url: Option<&str>,
            duration_secs: Option<f64>,
        ) {
            if NEEDS_TASKBAR_REATTACH.swap(false, Ordering::Relaxed) {
                self.thumb_bar = None;
                self.attach_attempts = 0;
            }
            self.ensure_window_integrations();

            if let Some(ref mut bar) = self.thumb_bar {
                bar.set_playing(playing);
            }

            if let Some(ref mut smtc) = self.smtc {
                let key = format!(
                    "{}|{}|{}|{}",
                    title.unwrap_or(""),
                    artist.unwrap_or(""),
                    album.unwrap_or(""),
                    cover_url.unwrap_or("")
                );
                if key != self.last_smtc_key && title.is_some() {
                    self.last_smtc_key = key;
                    let _ = smtc.set_metadata(MediaMetadata {
                        title,
                        artist,
                        album,
                        cover_url,
                        duration: duration_secs
                            .filter(|&d| d > 0.5)
                            .map(Duration::from_secs_f64),
                    });
                }
                let st_code: i8 = if playing {
                    1
                } else if stopped {
                    0
                } else {
                    2
                };
                if self.last_smtc_state != Some(st_code) {
                    self.last_smtc_state = Some(st_code);
                    let pb = if playing {
                        MediaPlayback::Playing { progress: None }
                    } else if stopped {
                        MediaPlayback::Stopped
                    } else {
                        MediaPlayback::Paused { progress: None }
                    };
                    let _ = smtc.set_playback(pb);
                }
            }
        }

        pub fn poll(&self) -> Vec<PlatformEvent> {
            if let Ok(mut q) = events_queue().lock() {
                if !q.is_empty() {
                    return q.drain(..).collect();
                }
            }
            Vec::new()
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::PlatformEvent;
    pub fn set_app_id() {}
    pub fn apply_dark_rounded_frame() -> bool {
        true
    }
    pub fn apply_rounded_window_region(_window_title: &str, _radius_px: i32) {}
    pub fn set_borderless_fullscreen(_enable: bool) {}
    pub fn restore_and_focus_window() {}
    pub fn trim_working_set() {}
    pub struct PlatformBridge;
    impl PlatformBridge {
        pub fn new(_ctx: &egui::Context, _icon_rgba: &[u8], _w: u32, _h: u32) -> Self {
            Self
        }
        pub fn sync_playback(
            &mut self,
            _playing: bool,
            _stopped: bool,
            _title: Option<&str>,
            _artist: Option<&str>,
            _album: Option<&str>,
            _duration_secs: Option<f64>,
        ) {
        }
        pub fn poll(&self) -> Vec<PlatformEvent> {
            Vec::new()
        }
    }
}

pub use imp::{
    apply_dark_rounded_frame, apply_rounded_window_region, restore_and_focus_window, set_app_id,
    set_borderless_fullscreen, trim_working_set, PlatformBridge,
};
