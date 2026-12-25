//! Windows 11 native integration: AppUserModelID, DWM dark/rounded frame, synced window/taskbar icon,
//! Taskbar hover thumbnail controls (ITaskbarList3), Windows SMTC (souvlaki), true borderless fullscreen,
//! global media keys, system tray, and idle RAM working-set trimming.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformEvent {
    PlayPause,
    Play,
    Pause,
    Next,
    Prev,
    Stop,
    SeekTo(f64),
    SeekBy(f64),
    SetVolume(f32),
    ShowWindow,
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::PlatformEvent;
    use crate::config::APP_ID;
    use global_hotkey::hotkey::{Code, HotKey};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, ChangeWindowMessageFilterEx, CreateIcon, DestroyIcon, EnumWindows,
        GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowLongW, GetWindowPlacement,
        GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
        LoadImageW, PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
        SetWindowLongPtrW, SetWindowLongW, SetWindowPos, ShowWindow, GWLP_WNDPROC, GWL_EXSTYLE,
        GWL_STYLE, GW_HWNDPREV, HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT,
        HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_TOP, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED,
        MSGFLT_ALLOW, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
        SW_RESTORE, WINDOWPLACEMENT, WM_CLOSE, WM_COMMAND, WM_NCCALCSIZE,
        WM_NCHITTEST, WM_SETICON, WNDPROC, WS_CAPTION, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(
            hprocess: HANDLE,
            dwminimumworkingsetsize: usize,
            dwmaximumworkingsetsize: usize,
        ) -> BOOL;
        fn GetCurrentThread() -> HANDLE;
        fn SetThreadPriority(hthread: HANDLE, npriority: i32) -> BOOL;
        fn SetProcessInformation(
            hprocess: HANDLE,
            processinformationclass: u32,
            processinformation: *const c_void,
            processinformationsize: u32,
        ) -> BOOL;
    }

    #[repr(C)]
    struct ProcessPowerThrottlingState {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }

    #[link(name = "comctl32")]
    extern "system" {
        fn ImageList_Create(cx: i32, cy: i32, flags: u32, c_initial: i32, c_grow: i32) -> *mut c_void;
        fn ImageList_ReplaceIcon(himl: *mut c_void, i: i32, hicon: HICON) -> i32;
        fn ImageList_Destroy(himl: *mut c_void) -> BOOL;
    }

    #[repr(C)]
    struct TrackMouseEventData {
        cb_size: u32,
        dw_flags: u32,
        hwnd_track: HWND,
        dw_hover_time: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn ScreenToClient(hwnd: HWND, lp_point: *mut WinPoint) -> BOOL;
        fn TrackMouseEvent(lp_event_track: *mut TrackMouseEventData) -> BOOL;
    }

    const ILC_MASK: u32 = 0x0001;
    const ILC_COLOR32: u32 = 0x0020;

    const THBN_CLICKED: u16 = 0x1800;
    const THB_BITMAP: u32 = 0x1;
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
        thumb_bar_set_image_list:
            unsafe extern "system" fn(*mut c_void, HWND, *mut c_void) -> HRESULT,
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
    static SAVED_WINDOW_PLACEMENT: OnceLock<Mutex<Option<WINDOWPLACEMENT>>> = OnceLock::new();
    static SAVED_WINDOW_RECT: OnceLock<Mutex<Option<RECT>>> = OnceLock::new();
    static SAVED_WINDOW_STYLE: AtomicI32 = AtomicI32::new(0);
    static IS_BORDERLESS_FULLSCREEN: AtomicBool = AtomicBool::new(false);
    // Physical client-pixel rect of the custom Maximize/Restore button for Windows 11 Snap Layouts (HTMAXBUTTON)
    static MAX_BTN_LEFT: AtomicI32 = AtomicI32::new(0);
    static MAX_BTN_TOP: AtomicI32 = AtomicI32::new(0);
    static MAX_BTN_RIGHT: AtomicI32 = AtomicI32::new(0);
    static MAX_BTN_BOTTOM: AtomicI32 = AtomicI32::new(0);
    static MAX_BTN_HOVERED: AtomicBool = AtomicBool::new(false);
    static MAX_BTN_PRESSED: AtomicBool = AtomicBool::new(false);

    fn events_queue() -> &'static Mutex<Vec<PlatformEvent>> {
        SHARED_EVENTS.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn saved_placement_store() -> &'static Mutex<Option<WINDOWPLACEMENT>> {
        SAVED_WINDOW_PLACEMENT.get_or_init(|| Mutex::new(None))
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

    const WM_ACTIVATE: u32 = 0x0006;
    const WM_KILLFOCUS: u32 = 0x0008;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_GETMINMAXINFO: u32 = 0x0024;
    const WM_NCPAINT: u32 = 0x0085;
    const WM_NCACTIVATE: u32 = 0x0086;
    const WM_NCMOUSEMOVE: u32 = 0x00A0;
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const WM_NCLBUTTONUP: u32 = 0x00A2;
    const WM_NCLBUTTONDBLCLK: u32 = 0x00A3;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_CAPTURECHANGED: u32 = 0x0215;
    const WM_NCMOUSELEAVE: u32 = 0x02A2;
    const HTMAXBUTTON: LRESULT = 9;
    const TME_LEAVE: u32 = 0x0000_0002;
    const TME_NONCLIENT: u32 = 0x0000_0010;
    const SC_MINIMIZE: usize = 0xF020;
    const SC_MAXIMIZE: usize = 0xF030;
    const SC_RESTORE: usize = 0xF120;
    const WS_POPUP_BIT: i32 = 0x8000_0000u32 as i32;
    const SW_SHOW_WINDOW: i32 = 5;
    const SWP_NOCOPYBITS: u32 = 0x0100;
    const WM_APP_SET_FULLSCREEN: u32 = 0x8001;

    #[repr(C)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct MinMaxInfo {
        pt_reserved: WinPoint,
        pt_max_size: WinPoint,
        pt_max_position: WinPoint,
        pt_min_track_size: WinPoint,
        pt_max_track_size: WinPoint,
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
        if msg == WM_APP_SET_FULLSCREEN {
            apply_borderless_fullscreen_now(hwnd, wparam != 0);
            return 0;
        }
        if msg == WM_ERASEBKGND {
            // OpenGL/DWM owns the full client surface; suppress GDI background erasure so
            // resize, maximize, restore, and minimize transitions never flash an intermediate frame.
            return 1;
        }
        if msg == WM_NCPAINT {
            // Client area fills 100% of the window via WM_NCCALCSIZE; suppress GDI non-client
            // frame painting so touchpad Task View / Alt+Tab gestures never flash a white strip.
            return 0;
        }
        if msg == WM_NCACTIVATE && IsIconic(hwnd) == 0 {
            // Allow activation state change without letting DefWindowProcW paint a classic caption bar.
            return 1;
        }
        if msg == WM_GETMINMAXINFO
            && lparam != 0
            && !IS_BORDERLESS_FULLSCREEN.load(Ordering::Relaxed)
        {
            // Let winit populate pt_min_track_size first, then constrain maximized bounds to
            // the monitor work area so maximized Beats never covers the taskbar or matches
            // full rcMonitor (which causes WGL drivers to promote to exclusive fullscreen).
            let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
            if orig != 0 {
                let proc: WNDPROC = std::mem::transmute(orig);
                let _ = CallWindowProcW(proc, hwnd, msg, wparam, lparam);
            }
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) != 0 {
                let mmi = &mut *(lparam as *mut MinMaxInfo);
                let work = mi.rcWork;
                let mon_rc = mi.rcMonitor;
                let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
                let fx = GetSystemMetrics(SM_CXSIZEFRAME) + pad;
                let fy = GetSystemMetrics(SM_CYSIZEFRAME) + pad;
                mmi.pt_max_position.x = (work.left - mon_rc.left) - fx;
                mmi.pt_max_position.y = (work.top - mon_rc.top) - fy;
                mmi.pt_max_size.x = (work.right - work.left) + fx * 2;
                mmi.pt_max_size.y = (work.bottom - work.top) + fy * 2;
            }
            return 0;
        }
        if msg == WM_NCCALCSIZE && wparam != 0 {
            if !IS_BORDERLESS_FULLSCREEN.load(Ordering::Relaxed) && IsZoomed(hwnd) != 0 {
                let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
                let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
                let fx = GetSystemMetrics(SM_CXSIZEFRAME) + pad;
                let fy = GetSystemMetrics(SM_CYSIZEFRAME) + pad;
                params.rgrc[0].left += fx;
                params.rgrc[0].top += fy;
                params.rgrc[0].right -= fx;
                params.rgrc[0].bottom -= fy;
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    let w = mi.rcWork;
                    let m = mi.rcMonitor;
                    params.rgrc[0].left = params.rgrc[0].left.max(w.left);
                    params.rgrc[0].top = params.rgrc[0].top.max(w.top);
                    params.rgrc[0].right = params.rgrc[0].right.min(w.right);
                    params.rgrc[0].bottom = params.rgrc[0].bottom.min(w.bottom);
                    // With an auto-hide taskbar (rcWork == rcMonitor), inset 1 px from the bottom
                    // so the taskbar can reveal on hover and OpenGL stays DWM-composited instead
                    // of triggering exclusive-fullscreen display-mode blackouts.
                    if params.rgrc[0].left == m.left
                        && params.rgrc[0].top == m.top
                        && params.rgrc[0].right == m.right
                        && params.rgrc[0].bottom == m.bottom
                    {
                        params.rgrc[0].bottom -= 1;
                    }
                }
            }
            return 0;
        }
        if msg == WM_NCHITTEST && !IS_BORDERLESS_FULLSCREEN.load(Ordering::Relaxed) {
            let x = (lparam as i32 & 0xFFFF) as i16 as i32;
            let y = ((lparam as i32 >> 16) & 0xFFFF) as i16 as i32;
            if IsZoomed(hwnd) == 0 {
                let mut rc: RECT = std::mem::zeroed();
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    let b = 6;
                    let left = x < rc.left + b;
                    let right = x >= rc.right - b;
                    let top = y < rc.top + b;
                    let bottom = y >= rc.bottom - b;
                    if top && left {
                        return HTTOPLEFT as LRESULT;
                    }
                    if top && right {
                        return HTTOPRIGHT as LRESULT;
                    }
                    if bottom && left {
                        return HTBOTTOMLEFT as LRESULT;
                    }
                    if bottom && right {
                        return HTBOTTOMRIGHT as LRESULT;
                    }
                    if left {
                        return HTLEFT as LRESULT;
                    }
                    if right {
                        return HTRIGHT as LRESULT;
                    }
                    if top {
                        return HTTOP as LRESULT;
                    }
                    if bottom {
                        return HTBOTTOM as LRESULT;
                    }
                }
            }
            // Return HTMAXBUTTON over Beats's custom rounded Maximize/Restore button so Windows 11
            // natively displays the 6-grid Snap Layouts flyout on hover while Beats draws the button.
            let ml = MAX_BTN_LEFT.load(Ordering::Relaxed);
            let mt = MAX_BTN_TOP.load(Ordering::Relaxed);
            let mr = MAX_BTN_RIGHT.load(Ordering::Relaxed);
            let mb = MAX_BTN_BOTTOM.load(Ordering::Relaxed);
            if mr > ml && mb > mt {
                let mut pt = WinPoint { x, y };
                if ScreenToClient(hwnd, &mut pt) != 0
                    && pt.x >= ml
                    && pt.x < mr
                    && pt.y >= mt
                    && pt.y < mb
                {
                    return HTMAXBUTTON;
                }
            }
        }
        if msg == WM_NCMOUSEMOVE {
            if wparam == HTMAXBUTTON as WPARAM {
                if !MAX_BTN_HOVERED.swap(true, Ordering::Relaxed) {
                    let mut tme = TrackMouseEventData {
                        cb_size: std::mem::size_of::<TrackMouseEventData>() as u32,
                        dw_flags: TME_LEAVE | TME_NONCLIENT,
                        hwnd_track: hwnd,
                        dw_hover_time: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    if let Some(ctx) = EGUI_CTX.get() {
                        ctx.request_repaint();
                    }
                }
                return 0;
            } else if MAX_BTN_HOVERED.swap(false, Ordering::Relaxed) {
                if let Some(ctx) = EGUI_CTX.get() {
                    ctx.request_repaint();
                }
            }
        }
        if msg == WM_NCMOUSELEAVE {
            let was_h = MAX_BTN_HOVERED.swap(false, Ordering::Relaxed);
            let was_p = MAX_BTN_PRESSED.swap(false, Ordering::Relaxed);
            if was_h || was_p {
                if let Some(ctx) = EGUI_CTX.get() {
                    ctx.request_repaint();
                }
            }
            return 0;
        }
        if msg == WM_NCLBUTTONDOWN && wparam == HTMAXBUTTON as WPARAM {
            // Handle press ourselves so DefWindowProcW never paints a classic grey Win32 button.
            MAX_BTN_PRESSED.store(true, Ordering::Relaxed);
            if let Some(ctx) = EGUI_CTX.get() {
                ctx.request_repaint();
            }
            return 0;
        }
        if msg == WM_NCLBUTTONUP && wparam == HTMAXBUTTON as WPARAM {
            let was_pressed = MAX_BTN_PRESSED.swap(false, Ordering::Relaxed);
            if let Some(ctx) = EGUI_CTX.get() {
                ctx.request_repaint();
            }
            if was_pressed {
                toggle_maximize_window();
            }
            return 0;
        }
        if msg == WM_NCLBUTTONDBLCLK && wparam == HTMAXBUTTON as WPARAM {
            return 0;
        }
        if msg == WM_MOUSEMOVE {
            let mut dirty = MAX_BTN_HOVERED.swap(false, Ordering::Relaxed);
            // Clear stale pressed highlight if the user dragged off and released outside the window.
            if (wparam & 0x0001) == 0 {
                dirty |= MAX_BTN_PRESSED.swap(false, Ordering::Relaxed);
            }
            if dirty {
                if let Some(ctx) = EGUI_CTX.get() {
                    ctx.request_repaint();
                }
            }
        }
        if msg == WM_LBUTTONUP
            || msg == WM_CAPTURECHANGED
            || msg == WM_KILLFOCUS
            || (msg == WM_ACTIVATE && (wparam & 0xFFFF) == 0)
        {
            let mut dirty = MAX_BTN_PRESSED.swap(false, Ordering::Relaxed);
            if msg == WM_KILLFOCUS || (msg == WM_ACTIVATE && (wparam & 0xFFFF) == 0) {
                dirty |= MAX_BTN_HOVERED.swap(false, Ordering::Relaxed);
            }
            if dirty {
                if let Some(ctx) = EGUI_CTX.get() {
                    ctx.request_repaint();
                }
            }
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

    unsafe fn ensure_wndproc_subclass(hwnd: HWND) {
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
    }

    struct TaskbarThumbBar {
        hwnd: HWND,
        tbl: *mut ITaskbarList3,
        himl: *mut c_void,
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

                ensure_wndproc_subclass(hwnd);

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

                let himl = ImageList_Create(16, 16, ILC_COLOR32 | ILC_MASK, 4, 0);
                if himl.is_null() {
                    ((*(*tbl).vtbl).release)(raw);
                    let _ = DestroyIcon(ico_prev);
                    let _ = DestroyIcon(ico_play);
                    let _ = DestroyIcon(ico_pause);
                    let _ = DestroyIcon(ico_next);
                    return None;
                }
                // Indices: 0 = Prev, 1 = Play, 2 = Pause, 3 = Next
                ImageList_ReplaceIcon(himl, -1, ico_prev);
                ImageList_ReplaceIcon(himl, -1, ico_play);
                ImageList_ReplaceIcon(himl, -1, ico_pause);
                ImageList_ReplaceIcon(himl, -1, ico_next);
                let _ = DestroyIcon(ico_prev);
                let _ = DestroyIcon(ico_play);
                let _ = DestroyIcon(ico_pause);
                let _ = DestroyIcon(ico_next);

                let il_hr = ((*(*tbl).vtbl).thumb_bar_set_image_list)(raw, hwnd, himl);
                if il_hr < 0 {
                    let _ = ImageList_Destroy(himl);
                    ((*(*tbl).vtbl).release)(raw);
                    return None;
                }

                let buttons = [
                    ThumbButton {
                        dw_mask: THB_BITMAP | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PREV_ID,
                        i_bitmap: 0,
                        h_icon: std::ptr::null_mut(),
                        sz_tip: make_tip("Previous Track"),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_BITMAP | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_PLAY_ID,
                        i_bitmap: 1,
                        h_icon: std::ptr::null_mut(),
                        sz_tip: make_tip("Play"),
                        dw_flags: THBF_ENABLED,
                    },
                    ThumbButton {
                        dw_mask: THB_BITMAP | THB_TOOLTIP | THB_FLAGS,
                        i_id: BTN_NEXT_ID,
                        i_bitmap: 3,
                        h_icon: std::ptr::null_mut(),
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
                    let _ = ImageList_Destroy(himl);
                    ((*(*tbl).vtbl).release)(raw);
                    return None;
                }

                Some(Self {
                    hwnd,
                    tbl,
                    himl,
                    last_playing: Some(false),
                })
            }
        }

        fn set_playing(&mut self, playing: bool) {
            if self.last_playing == Some(playing) {
                return;
            }
            unsafe {
                let btn = ThumbButton {
                    dw_mask: THB_BITMAP | THB_TOOLTIP | THB_FLAGS,
                    i_id: BTN_PLAY_ID,
                    i_bitmap: if playing { 2 } else { 1 },
                    h_icon: std::ptr::null_mut(),
                    sz_tip: make_tip(if playing { "Pause" } else { "Play" }),
                    dw_flags: THBF_ENABLED,
                };
                let hr = ((*(*self.tbl).vtbl).thumb_bar_update_buttons)(
                    self.tbl as *mut c_void,
                    self.hwnd,
                    1,
                    &btn,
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
                if !self.himl.is_null() {
                    let _ = ImageList_Destroy(self.himl);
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
            let caption_color: u32 = 0x00000000;
            let _ = DwmSetWindowAttribute(
                hwnd,
                35, // DWMWA_CAPTION_COLOR (pure AMOLED black fallback during DWM transitions)
                &caption_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            // Install custom WndProc BEFORE enabling standard window styles so WM_NCCALCSIZE
            // suppresses the native titlebar while unlocking native Win11 minimize/maximize/Snap animations.
            ensure_wndproc_subclass(hwnd);
            let cur_style = GetWindowLongW(hwnd, GWL_STYLE);
            let native_bits = (WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU) as i32;
            // Strip WS_POPUP (set by winit for decorations=false) so Windows treats the window as
            // a true overlapped app window and maximizes cleanly to rcWork instead of rcMonitor.
            let desired_style = (cur_style & !WS_POPUP_BIT) | native_bits;
            if cur_style != desired_style {
                let _ = SetWindowLongW(hwnd, GWL_STYLE, desired_style);
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            sync_hwnd_icon(hwnd);
        }
        true
    }

    pub fn minimize_window() {
        let hwnd = find_main_hwnd();
        if !hwnd.is_null() {
            unsafe {
                // Post asynchronously so eframe::App::update finishes cleanly before Win32
                // runs the minimize transition (prevents mid-frame WndProc re-entry flicker).
                let _ = PostMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE, 0);
            }
        }
    }

    pub fn toggle_maximize_window() {
        let hwnd = find_main_hwnd();
        if !hwnd.is_null() {
            unsafe {
                let cmd = if IsZoomed(hwnd) != 0 { SC_RESTORE } else { SC_MAXIMIZE };
                let _ = PostMessageW(hwnd, WM_SYSCOMMAND, cmd, 0);
            }
        }
    }

    pub fn is_window_maximized() -> bool {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return false;
        }
        unsafe { IsZoomed(hwnd) != 0 }
    }

    /// Update the physical client-pixel bounds of the custom Maximize/Restore button
    /// so `WM_NCHITTEST` can return `HTMAXBUTTON` for the native Windows 11 Snap Layouts flyout.
    pub fn set_max_button_rect(left: i32, top: i32, right: i32, bottom: i32) {
        MAX_BTN_LEFT.store(left, Ordering::Relaxed);
        MAX_BTN_TOP.store(top, Ordering::Relaxed);
        MAX_BTN_RIGHT.store(right, Ordering::Relaxed);
        MAX_BTN_BOTTOM.store(bottom, Ordering::Relaxed);
        if right <= left || bottom <= top {
            MAX_BTN_HOVERED.store(false, Ordering::Relaxed);
            MAX_BTN_PRESSED.store(false, Ordering::Relaxed);
        }
    }

    /// Returns `(hovered, pressed)` state tracked via `WM_NCMOUSEMOVE` / `WM_NCLBUTTONDOWN`
    /// while Windows owns `HTMAXBUTTON` for Snap Layouts.
    pub fn max_button_visual_state() -> (bool, bool) {
        (
            MAX_BTN_HOVERED.load(Ordering::Relaxed),
            MAX_BTN_PRESSED.load(Ordering::Relaxed),
        )
    }

    /// Returns true when the main window is minimized, invisible, or completely covered
    /// by another opaque top-level window above it in Z-order.
    pub fn is_window_occluded() -> bool {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return false;
        }
        unsafe {
            if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
                return true;
            }
            if GetForegroundWindow() == hwnd {
                return false;
            }
            let mut my_rc: RECT = std::mem::zeroed();
            if DwmGetWindowAttribute(
                hwnd,
                9, // DWMWA_EXTENDED_FRAME_BOUNDS
                &mut my_rc as *mut RECT as *mut c_void,
                std::mem::size_of::<RECT>() as u32,
            ) != 0
            {
                if GetWindowRect(hwnd, &mut my_rc) == 0 {
                    return false;
                }
            }
            if my_rc.right <= my_rc.left || my_rc.bottom <= my_rc.top {
                return true;
            }
            let my_pid = GetCurrentProcessId();
            let mut cur = GetWindow(hwnd, GW_HWNDPREV);
            let mut steps = 0usize;
            while !cur.is_null() && steps < 64 {
                steps += 1;
                if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                    let mut pid: u32 = 0;
                    GetWindowThreadProcessId(cur, &mut pid);
                    if pid != my_pid {
                        let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
                        let skip_ex = (ex & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED)) != 0;
                        if !skip_ex {
                            let mut cloaked: u32 = 0;
                            let _ = DwmGetWindowAttribute(
                                cur,
                                14, // DWMWA_CLOAKED
                                &mut cloaked as *mut u32 as *mut c_void,
                                std::mem::size_of::<u32>() as u32,
                            );
                            if cloaked == 0 {
                                let mut other: RECT = std::mem::zeroed();
                                let got = DwmGetWindowAttribute(
                                    cur,
                                    9, // DWMWA_EXTENDED_FRAME_BOUNDS
                                    &mut other as *mut RECT as *mut c_void,
                                    std::mem::size_of::<RECT>() as u32,
                                ) == 0
                                    || GetWindowRect(cur, &mut other) != 0;
                                if got
                                    && other.left <= my_rc.left
                                    && other.top <= my_rc.top
                                    && other.right >= my_rc.right
                                    && other.bottom >= my_rc.bottom
                                {
                                    return true;
                                }
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDPREV);
            }
            false
        }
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

    /// Returns whether the native Win32 borderless fullscreen transition has been applied.
    pub fn is_borderless_fullscreen() -> bool {
        IS_BORDERLESS_FULLSCREEN.load(Ordering::SeqCst)
    }

    /// Zero-jitter, zero-flash borderless edge-to-edge fullscreen stretching over the entire monitor.
    /// Dispatches asynchronously via `PostMessageW(WM_APP_SET_FULLSCREEN)` so the active
    /// `eframe::App::update()` finishes swapping its current-size OpenGL frame cleanly before
    /// Win32 mutates window styles and resizes the HWND (eliminating 1-2 frame stretch/smear).
    pub fn set_borderless_fullscreen(enable: bool) {
        let hwnd = find_main_hwnd();
        if hwnd.is_null() {
            return;
        }
        unsafe {
            if SUBCLASSED_HWND.load(Ordering::Relaxed) == hwnd as isize {
                let _ = PostMessageW(hwnd, WM_APP_SET_FULLSCREEN, usize::from(enable), 0);
            } else {
                apply_borderless_fullscreen_now(hwnd, enable);
            }
        }
    }

    unsafe fn apply_borderless_fullscreen_now(hwnd: HWND, enable: bool) {
        if IS_BORDERLESS_FULLSCREEN.load(Ordering::SeqCst) == enable {
            return;
        }
        const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWCP_DONOTROUND: i32 = 1;
        const DWMWCP_ROUND: i32 = 2;

        let disable_anim: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &disable_anim as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );

        if enable {
            IS_BORDERLESS_FULLSCREEN.store(true, Ordering::SeqCst);
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut wp) != 0 {
                if let Ok(mut saved) = saved_placement_store().lock() {
                    if saved.is_none() {
                        *saved = Some(wp);
                    }
                }
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            if SAVED_WINDOW_STYLE.load(Ordering::Relaxed) == 0 {
                SAVED_WINDOW_STYLE.store(style, Ordering::Relaxed);
            }
            if (style & (WS_MAXIMIZE as i32)) == 0 {
                let mut rc: RECT = std::mem::zeroed();
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    if let Ok(mut saved_rc) = saved_rect_store().lock() {
                        if saved_rc.is_none() {
                            *saved_rc = Some(rc);
                        }
                    }
                }
            }
            // Minimal style mutation: WM_NCCALCSIZE already provides a full borderless client area,
            // so avoid stripping WS_CAPTION/WS_THICKFRAME/WS_MAXIMIZEBOX (which forces frame churn).
            // Only clear WS_MAXIMIZE when transitioning from a maximized window.
            let was_max = (style & (WS_MAXIMIZE as i32)) != 0;
            if was_max {
                let _ = SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZE as i32));
            }

            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );

            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) != 0 {
                let r = mi.rcMonitor;
                // +1px height keeps DWM composited borderless fullscreen so OpenGL never triggers
                // an exclusive-fullscreen display-mode switch (eliminates black screen & brightness flash).
                // SWP_NOCOPYBITS prevents Win32 from blitting old-size client pixels across the new bounds.
                let mut flags = SWP_NOCOPYBITS | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                if was_max {
                    flags |= SWP_FRAMECHANGED;
                }
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    (r.bottom - r.top) + 1,
                    flags,
                );
            }
            mark_taskbar_fullscreen(hwnd, true);
        } else {
            IS_BORDERLESS_FULLSCREEN.store(false, Ordering::SeqCst);
            let orig_style = SAVED_WINDOW_STYLE.swap(0, Ordering::Relaxed);
            let was_maximized = (orig_style & (WS_MAXIMIZE as i32)) != 0;
            if was_maximized && orig_style != 0 {
                let _ = SetWindowLongW(hwnd, GWL_STYLE, orig_style);
            }
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
            let saved_wp = saved_placement_store().lock().ok().and_then(|mut g| g.take());
            let saved_rc = saved_rect_store().lock().ok().and_then(|mut g| g.take());
            let target_rect = if was_maximized {
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(mon, &mut mi) != 0 {
                    let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
                    let fx = GetSystemMetrics(SM_CXSIZEFRAME) + pad;
                    let fy = GetSystemMetrics(SM_CYSIZEFRAME) + pad;
                    let mut r = mi.rcWork;
                    r.left -= fx;
                    r.top -= fy;
                    r.right += fx;
                    r.bottom += fy;
                    Some(r)
                } else {
                    saved_rc.or_else(|| saved_wp.map(|wp| wp.rcNormalPosition))
                }
            } else {
                saved_rc.or_else(|| saved_wp.map(|wp| wp.rcNormalPosition))
            };
            if let Some(r) = target_rect {
                let mut flags = SWP_NOCOPYBITS | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                if was_maximized {
                    flags |= SWP_FRAMECHANGED;
                }
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    (r.right - r.left).max(620),
                    (r.bottom - r.top).max(500),
                    flags,
                );
            }
            // Release taskbar fullscreen AFTER window has already moved back above the taskbar.
            mark_taskbar_fullscreen(hwnd, false);
        }

        let enable_anim: i32 = 0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &enable_anim as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        if let Some(ctx) = EGUI_CTX.get() {
            ctx.request_repaint();
        }
    }

    /// Reliably restore and bring the main Beats window to the foreground (e.g. from System Tray).
    pub fn restore_and_focus_window() {
        let hwnd = find_main_hwnd();
        if !hwnd.is_null() {
            unsafe {
                if IsIconic(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW_WINDOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    /// Ask Windows to trim unused working-set pages when idle/minimized (paused) to keep RAM minimal.
    pub fn trim_working_set() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    /// Prevent Windows 11 EcoQoS / background execution-speed throttling from starving
    /// audio decoding and render threads while minimized, while keeping timer coalescing enabled.
    pub fn disable_power_throttling() {
        const PROCESS_POWER_THROTTLING_CLASS: u32 = 4;
        const PROCESS_POWER_THROTTLING_CURRENT_VERSION: u32 = 1;
        const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;
        // Disable execution-speed throttling only so minimized audio threads stay glitch-free,
        // while allowing Windows 11 timer resolution coalescing to save laptop battery power.
        let state = ProcessPowerThrottlingState {
            version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            control_mask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            state_mask: 0,
        };
        unsafe {
            let _ = SetProcessInformation(
                GetCurrentProcess(),
                PROCESS_POWER_THROTTLING_CLASS,
                (&state as *const ProcessPowerThrottlingState).cast::<c_void>(),
                std::mem::size_of::<ProcessPowerThrottlingState>() as u32,
            );
        }
    }

    /// Elevate audio thread priority so decoding and WASAPI rendering never glitch under load.
    pub fn elevate_audio_thread_priority(realtime_render: bool) {
        // THREAD_PRIORITY_HIGHEST = 2, THREAD_PRIORITY_ABOVE_NORMAL = 1
        let prio = if realtime_render { 2 } else { 1 };
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), prio);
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
        last_smtc_pos: f64,
        last_smtc_sync: Instant,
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
                last_smtc_pos: -10.0,
                last_smtc_sync: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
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
                            MediaControlEvent::SetPosition(pos) => {
                                Some(PlatformEvent::SeekTo(pos.0.as_secs_f64()))
                            }
                            MediaControlEvent::Seek(dir) => {
                                let delta = match dir {
                                    SeekDirection::Forward => 10.0,
                                    SeekDirection::Backward => -10.0,
                                };
                                Some(PlatformEvent::SeekBy(delta))
                            }
                            MediaControlEvent::SeekBy(dir, dur) => {
                                let secs = dur.as_secs_f64();
                                let delta = match dir {
                                    SeekDirection::Forward => secs,
                                    SeekDirection::Backward => -secs,
                                };
                                Some(PlatformEvent::SeekBy(delta))
                            }
                            MediaControlEvent::SetVolume(vol) => {
                                Some(PlatformEvent::SetVolume((vol as f32).clamp(0.0, 1.0)))
                            }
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
            position_secs: f64,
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
                let mut track_changed = false;
                if key != self.last_smtc_key && title.is_some() {
                    self.last_smtc_key = key;
                    track_changed = true;
                    let _ = smtc.set_metadata(MediaMetadata {
                        title,
                        artist,
                        album,
                        cover_url,
                        duration: duration_secs
                            .filter(|&d| d.is_finite() && d > 0.5)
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
                let pos = if position_secs.is_finite() && position_secs > 0.0 { position_secs } else { 0.0 };
                let elapsed = self.last_smtc_sync.elapsed().as_secs_f64();
                let expected = if playing { self.last_smtc_pos + elapsed } else { self.last_smtc_pos };
                let seeked = (pos - expected).abs() > 1.5;
                let periodic = playing && elapsed >= 2.0;

                if self.last_smtc_state != Some(st_code) || track_changed || seeked || periodic {
                    self.last_smtc_state = Some(st_code);
                    self.last_smtc_pos = pos;
                    self.last_smtc_sync = Instant::now();
                    let progress = Some(MediaPosition(Duration::from_secs_f64(pos)));
                    let pb = if playing {
                        MediaPlayback::Playing { progress }
                    } else if stopped {
                        MediaPlayback::Stopped
                    } else {
                        MediaPlayback::Paused { progress }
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
    static NON_WIN_FULLSCREEN: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    pub fn set_borderless_fullscreen(enable: bool) {
        NON_WIN_FULLSCREEN.store(enable, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn is_borderless_fullscreen() -> bool {
        NON_WIN_FULLSCREEN.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub fn restore_and_focus_window() {}
    pub fn trim_working_set() {}
    pub fn disable_power_throttling() {}
    pub fn elevate_audio_thread_priority(_realtime_render: bool) {}
    pub fn minimize_window() {}
    pub fn toggle_maximize_window() {}
    pub fn is_window_maximized() -> bool { false }
    pub fn is_window_occluded() -> bool { false }
    pub fn set_max_button_rect(_left: i32, _top: i32, _right: i32, _bottom: i32) {}
    pub fn max_button_visual_state() -> (bool, bool) { (false, false) }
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
            _cover_url: Option<&str>,
            _duration_secs: Option<f64>,
            _position_secs: f64,
        ) {
        }
        pub fn poll(&self) -> Vec<PlatformEvent> {
            Vec::new()
        }
    }
}

pub use imp::{
    apply_dark_rounded_frame, disable_power_throttling, elevate_audio_thread_priority,
    is_borderless_fullscreen, is_window_maximized, is_window_occluded, max_button_visual_state,
    minimize_window, restore_and_focus_window, set_app_id, set_borderless_fullscreen,
    set_max_button_rect, toggle_maximize_window, trim_working_set, PlatformBridge,
};

/// Returns the current local clock hour (0..=23) for time-of-day greetings.
pub fn local_hour() -> u32 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTime);
        }
        unsafe {
            let mut st: SystemTime = std::mem::zeroed();
            GetLocalTime(&mut st);
            st.hour as u32
        }
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        ((secs / 3600) % 24) as u32
    }
}
