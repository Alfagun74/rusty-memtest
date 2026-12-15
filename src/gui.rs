#![allow(
    non_snake_case,
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::too_many_arguments,
    clippy::manual_checked_ops
)]

use rusty_memtest::{
    format_bytes, memory_info, planned_target, MemoryError, RunMode, RunOptions, RunOutcome,
    RunSession, GIB, MIB,
};
use std::env;
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HMENU = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HFONT = *mut c_void;
type HDC = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
type LPCWSTR = *const u16;

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLORBTN: u32 = 0x0135;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_TIMER: u32 = 0x0113;
const WM_NCCREATE: u32 = 0x0081;
const WM_NCDESTROY: u32 = 0x0082;
const WM_SHOWWINDOW: u32 = 0x0018;
const WM_KEYDOWN: u32 = 0x0100;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const PBM_SETRANGE32: u32 = 0x0406;
const PBM_SETPOS: u32 = 0x0402;
const PBM_SETSTATE: u32 = 0x0410;
const PBST_NORMAL: usize = 1;
const PBST_ERROR: usize = 2;
const PBM_SETBARCOLOR: u32 = 0x0409;
const PBM_SETBKCOLOR: u32 = 0x2001;

const BN_CLICKED: u16 = 0;
const EN_CHANGE: u16 = 0x0300;

const ID_CHECK_AUTO: i32 = 101;
const ID_EDIT_RESERVE: i32 = 102;
const ID_EDIT_MB: i32 = 103;
const ID_BTN_START: i32 = 104;
const ID_BTN_STOP: i32 = 105;
const ID_BTN_ABOUT: i32 = 106;
const ID_LABEL_MEMORY: i32 = 107;
const ID_LABEL_STATUS: i32 = 108;
const ID_LABEL_DETAILS: i32 = 109;
const ID_PROGRESS: i32 = 110;
const ID_BTN_HELP: i32 = 111;
const ID_BTN_VIEW_REPORT: i32 = 112;
const IDOK: i32 = 1;
const IDCANCEL: i32 = 2;
const IDYES: i32 = 6;

const GWLP_USERDATA: i32 = -21;
const TIMER_ID: usize = 1;
const MB_OK: u32 = 0x0;
const MB_YESNO: u32 = 0x4;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONQUESTION: u32 = 0x20;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_ICONWARNING: u32 = 0x30;
const MB_DEFBUTTON2: u32 = 0x100;

const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_NUMBER: u32 = 0x2000;
const BS_PUSHBUTTON: u32 = 0x0000;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const SS_LEFT: u32 = 0x0000;
const SS_RIGHT: u32 = 0x0002;
const SS_LEFTNOWORDWRAP: u32 = 0x000C;
const SS_ETCHEDHORZ: u32 = 0x0010;
const SS_NOPREFIX: u32 = 0x0080;

const COLOR_BTNFACE: i32 = 15;
const WHITE_BRUSH: i32 = 0;
const TRANSPARENT: i32 = 1;
const RGB_BLACK: u32 = 0;
const RGB_WHITE: u32 = 0x00FF_FFFF;
const RGB_GRAY: u32 = 0x0060_6060;
const RGB_STATUS_WORKING: u32 = 0x00B2_9108;
const RGB_STATUS_SUCCESS: u32 = 0x0057_7804;
const RGB_STATUS_ERROR: u32 = 0x001C_1CB9;

const SW_SHOW: i32 = 5;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: WNDPROC,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: LPCWSTR,
    lpszClassName: LPCWSTR,
    hIconSm: HICON,
}

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct CREATESTRUCTW {
    lpCreateParams: *mut c_void,
    hInstance: HINSTANCE,
    hMenu: HMENU,
    hwndParent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: i32,
    lpszName: LPCWSTR,
    lpszClass: LPCWSTR,
    dwExStyle: u32,
}

#[repr(C)]
struct INITCOMMONCONTROLSEX {
    dwSize: u32,
    dwICC: u32,
}

#[repr(C)]
struct SYSTEMTIME {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: LPCWSTR,
        window_name: LPCWSTR,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(window: HWND) -> i32;
    fn DefWindowProcW(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn GetMessageW(message: *mut MSG, window: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const MSG) -> i32;
    fn DispatchMessageW(message: *const MSG) -> LRESULT;
    fn IsDialogMessageW(window: HWND, message: *mut MSG) -> i32;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(window: HWND, command: i32) -> i32;
    fn UpdateWindow(window: HWND) -> i32;
    fn SetWindowTextW(window: HWND, text: LPCWSTR) -> i32;
    fn GetWindowTextW(window: HWND, buffer: *mut u16, max_count: i32) -> i32;
    fn GetWindowTextLengthW(window: HWND) -> i32;
    fn GetWindowLongPtrW(window: HWND, index: i32) -> isize;
    fn SetWindowLongPtrW(window: HWND, index: i32, value: isize) -> isize;
    fn SendMessageW(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn EnableWindow(window: HWND, enable: i32) -> i32;
    fn SetFocus(window: HWND) -> HWND;
    fn SetTimer(window: HWND, id: usize, period: u32, timer_proc: *mut c_void) -> usize;
    fn KillTimer(window: HWND, id: usize) -> i32;
    fn LoadIconW(instance: HINSTANCE, name: LPCWSTR) -> HICON;
    fn LoadCursorW(instance: HINSTANCE, name: LPCWSTR) -> HCURSOR;
    fn GetSystemMetrics(index: i32) -> i32;
    fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, ex_style: u32) -> i32;
    fn MessageBoxW(window: HWND, text: LPCWSTR, caption: LPCWSTR, flags: u32) -> i32;
    fn MessageBeep(kind: u32) -> i32;
    fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetSysColorBrush(index: i32) -> HBRUSH;
    fn SetForegroundWindow(window: HWND) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: LPCWSTR) -> HINSTANCE;
    fn GetLastError() -> u32;
    fn GetLocalTime(time: *mut SYSTEMTIME);
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: LPCWSTR,
    ) -> HFONT;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn GetStockObject(index: i32) -> *mut c_void;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetBkColor(hdc: HDC, color: u32) -> u32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControlsEx(info: *const INITCOMMONCONTROLSEX) -> i32;
}

const ICC_PROGRESS_CLASS: u32 = 0x20;

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_text(window: HWND, text: &str) {
    let wide = to_wide(text);
    unsafe {
        SetWindowTextW(window, wide.as_ptr());
    }
}

fn get_text(window: HWND) -> String {
    let length = unsafe { GetWindowTextLengthW(window) };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let copied = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..copied as usize])
}

fn parse_edit_number(window: HWND) -> Option<u64> {
    let text = get_text(window);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

fn is_checked(window: HWND) -> bool {
    unsafe { SendMessageW(window, BM_GETCHECK, 0, 0) == 1 }
}

fn set_checked(window: HWND, checked: bool) {
    unsafe {
        SendMessageW(window, BM_SETCHECK, usize::from(checked), 0);
    }
}

fn enable(window: HWND, enabled: bool) {
    unsafe {
        EnableWindow(window, i32::from(enabled));
    }
}

fn set_progress(window: HWND, position: usize, state: usize) {
    unsafe {
        SendMessageW(window, PBM_SETPOS, position, 0);
        SendMessageW(window, PBM_SETSTATE, state, 0);
    }
}

fn message_box(window: HWND, text: &str, caption: &str, flags: u32) -> i32 {
    let text = to_wide(text);
    let caption = to_wide(caption);
    unsafe { MessageBoxW(window, text.as_ptr(), caption.as_ptr(), flags) }
}

struct Fonts {
    heading: HFONT,
    subtitle: HFONT,
    section: HFONT,
    body: HFONT,
    body_bold: HFONT,
    small: HFONT,
    mono: HFONT,
}

impl Fonts {
    fn create(dpi: u32) -> Self {
        let scale =
            |value: i32| -> i32 { ((value as f64) * (dpi as f64) / 96.0).round().max(1.0) as i32 };
        Self {
            heading: create_font(scale(30), 600, "Segoe UI"),
            subtitle: create_font(scale(14), 400, "Segoe UI"),
            section: create_font(scale(12), 600, "Segoe UI"),
            body: create_font(scale(14), 400, "Segoe UI"),
            body_bold: create_font(scale(14), 600, "Segoe UI"),
            small: create_font(scale(11), 400, "Segoe UI"),
            mono: create_font(scale(12), 400, "Consolas"),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [
            self.heading,
            self.subtitle,
            self.section,
            self.body,
            self.body_bold,
            self.small,
            self.mono,
        ] {
            if !font.is_null() {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }
}

fn create_font(height: i32, weight: i32, face: &str) -> HFONT {
    let face = to_wide(face);
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            face.as_ptr(),
        )
    }
}

const ERROR_STEPS: &str = "What to do next\r\n1. Restart the PC and run the test again. If the error returns, treat it as real.\r\n2. If you can, test one RAM module at a time. Reseat modules and try different slots.\r\n3. Turn off XMP/EXPO or other memory overclocking in BIOS/UEFI, then retest.\r\n4. Back up important files. If errors continue, contact the PC or memory manufacturer.";

fn local_time() -> SYSTEMTIME {
    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut time);
    }
    time
}

fn timestamp_strings(time: &SYSTEMTIME) -> (String, String) {
    let readable = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    );
    let compact = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
        time.year, time.month, time.day, time.hour, time.minute, time.second, time.milliseconds
    );
    (readable, compact)
}

fn format_elapsed(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

fn save_error_report(body: &str, compact_time: &str) -> Result<String, String> {
    let filename = format!("RustyMemtest-error-{compact_time}.txt");
    let mut directories: Vec<PathBuf> = Vec::new();
    if let Some(profile) = env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        directories.push(profile.join("Documents"));
        directories.push(profile.join("Desktop"));
        directories.push(profile);
    }
    if let Some(one_drive) = env::var_os("OneDrive") {
        directories.push(PathBuf::from(one_drive).join("Documents"));
    }
    directories.push(env::temp_dir());
    let mut last_error = String::new();
    for directory in directories {
        if !directory.is_dir() {
            continue;
        }
        let path = directory.join(&filename);
        match fs::write(&path, body.as_bytes()) {
            Ok(()) => return Ok(path.display().to_string()),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(if last_error.is_empty() {
        "no writable folder was found".into()
    } else {
        last_error
    })
}

fn build_error_report(
    error: &MemoryError,
    allocated: u64,
    target: u64,
    threads: u32,
    elapsed: f64,
    mode: &str,
    generated: &str,
) -> String {
    let difference = error.actual ^ error.expected;
    let bit = 63u32.saturating_sub(difference.leading_zeros());
    let mut report = format!(
        "Rusty Memtest {} - memory error report\r\nGenerated: {generated}\r\nMode: {mode}\r\n\r\nTest: {}\r\nByte offset: 0x{:016x} ({:.2} MB)\r\nExpected: 0x{:016x}\r\nRead:     0x{:016x}\r\nDifference: 0x{:016x} (bit {bit})\r\nThread: {}\r\nMemory tested: {}\r\nRequested: {}\r\nThreads: {}\r\nTesting time: {}\r\n",
        env!("CARGO_PKG_VERSION"),
        error.test,
        error.offset,
        error.offset as f64 / MIB as f64,
        error.expected,
        error.actual,
        difference,
        error.thread,
        format_bytes(allocated),
        format_bytes(target),
        threads,
        format_elapsed(elapsed),
    );
    if let Some(pattern) = error.pattern {
        report.push_str(&format!("Pattern: 0x{pattern:016x}\r\n"));
    }
    report.push_str(
        "\r\nWHAT HAPPENED\r\nThe tester wrote a pattern to RAM and read back a different value. This is a hardware-level mismatch, not a Windows error. A faulty module, a bad slot, or unstable memory settings can cause it.\r\n\r\n",
    );
    report.push_str(ERROR_STEPS);
    report
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusTone {
    Normal,
    Working,
    Success,
    Error,
}

struct Controls {
    memory_info: HWND,
    auto_check: HWND,
    reserve_edit: HWND,
    mb_edit: HWND,
    start: HWND,
    stop: HWND,
    view_report: HWND,
    progress: HWND,
    status: HWND,
    details: HWND,
}

struct App {
    dpi: u32,
    fonts: Option<Fonts>,
    controls: Option<Controls>,
    session: Option<RunSession>,
    testing_started_at: Option<Instant>,
    close_when_done: bool,
    stop_requested: bool,
    focused_once: bool,
    status_tone: StatusTone,
    last_report: Option<String>,
    run_description: String,
}

impl App {
    fn new(dpi: u32) -> Self {
        Self {
            dpi,
            fonts: None,
            controls: None,
            session: None,
            testing_started_at: None,
            close_when_done: false,
            stop_requested: false,
            focused_once: false,
            status_tone: StatusTone::Normal,
            last_report: None,
            run_description: String::new(),
        }
    }

    fn set_status(&mut self, text: &str, tone: StatusTone) {
        self.status_tone = tone;
        set_text(self.controls().status, text);
    }

    fn controls(&self) -> &Controls {
        self.controls.as_ref().expect("controls exist")
    }

    fn child(
        &self,
        parent: HWND,
        class: &str,
        text: &str,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        id: i32,
        font: HFONT,
    ) -> HWND {
        let class = to_wide(class);
        let text = to_wide(text);
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                style,
                x,
                y,
                width,
                height,
                parent,
                id as usize as HMENU,
                instance,
                ptr::null_mut(),
            )
        };
        if !window.is_null() && !font.is_null() {
            unsafe {
                SendMessageW(window, WM_SETFONT, font as usize, 1);
            }
        }
        window
    }

    fn label(
        &self,
        parent: HWND,
        text: &str,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        font: HFONT,
    ) -> HWND {
        self.child(
            parent,
            "STATIC",
            text,
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            width,
            height,
            0,
            font,
        )
    }

    fn create_ui(&mut self, window: HWND) -> bool {
        let initial = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS,
        };
        unsafe {
            InitCommonControlsEx(&initial);
        }

        let fonts = Fonts::create(self.dpi);
        let s = |value: i32| -> i32 {
            ((value as f64) * (self.dpi as f64) / 96.0).round().max(1.0) as i32
        };
        let margin = s(32);
        let content_width = s(696);

        let _heading = self.label(
            window,
            "Rusty Memtest",
            SS_LEFT | SS_NOPREFIX,
            margin,
            s(18),
            content_width,
            s(40),
            fonts.heading,
        );
        let _subtitle = self.label(
            window,
            "Test your PC's memory for errors before they cause crashes or corrupt files.",
            SS_LEFT | SS_NOPREFIX | SS_LEFTNOWORDWRAP,
            margin + s(2),
            s(60),
            content_width,
            s(22),
            fonts.subtitle,
        );
        let _divider_top = self.label(
            window,
            "",
            SS_ETCHEDHORZ,
            margin,
            s(92),
            content_width,
            s(2),
            fonts.small,
        );
        let _section = self.label(
            window,
            "SYSTEM MEMORY",
            SS_LEFT | SS_NOPREFIX,
            margin,
            s(104),
            content_width,
            s(18),
            fonts.section,
        );
        let memory_info = self.child(
            window,
            "STATIC",
            "",
            WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX | SS_LEFTNOWORDWRAP,
            margin,
            s(124),
            content_width,
            s(22),
            ID_LABEL_MEMORY,
            fonts.body,
        );

        let auto_check = self.child(
            window,
            "BUTTON",
            "Test all unused RAM (recommended)",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
            margin,
            s(158),
            s(300),
            s(24),
            ID_CHECK_AUTO,
            fonts.body,
        );
        let _reserve_label = self.label(
            window,
            "Leave free for Windows (MB):",
            SS_RIGHT | SS_NOPREFIX,
            s(356),
            s(161),
            s(224),
            s(20),
            fonts.body,
        );
        let reserve_edit = self.child(
            window,
            "EDIT",
            "512",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL | ES_NUMBER,
            s(586),
            s(155),
            s(64),
            s(26),
            ID_EDIT_RESERVE,
            fonts.body,
        );
        let _custom_label = self.label(
            window,
            "Custom size (MB):",
            SS_LEFT | SS_NOPREFIX | SS_LEFTNOWORDWRAP,
            margin,
            s(194),
            s(140),
            s(22),
            fonts.body,
        );
        let mb_edit = self.child(
            window,
            "EDIT",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL | ES_NUMBER,
            s(176),
            s(188),
            s(100),
            s(26),
            ID_EDIT_MB,
            fonts.body,
        );
        let _hint = self.label(
            window,
            "Only used when all-RAM mode is off.",
            SS_LEFT | SS_NOPREFIX | SS_LEFTNOWORDWRAP,
            s(288),
            s(195),
            s(438),
            s(20),
            fonts.small,
        );

        let start = self.child(
            window,
            "BUTTON",
            "&Start Test",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON,
            margin,
            s(232),
            s(128),
            s(38),
            ID_BTN_START,
            fonts.body_bold,
        );
        let stop = self.child(
            window,
            "BUTTON",
            "&Stop",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            s(172),
            s(232),
            s(128),
            s(38),
            ID_BTN_STOP,
            fonts.body_bold,
        );
        let _help = self.child(
            window,
            "BUTTON",
            "&How to use",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            s(316),
            s(232),
            s(120),
            s(38),
            ID_BTN_HELP,
            fonts.body,
        );
        let view_report = self.child(
            window,
            "BUTTON",
            "&View report",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            s(448),
            s(232),
            s(144),
            s(38),
            ID_BTN_VIEW_REPORT,
            fonts.body,
        );
        let _about = self.child(
            window,
            "BUTTON",
            "&About",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            s(600),
            s(232),
            s(128),
            s(38),
            ID_BTN_ABOUT,
            fonts.body,
        );
        let progress = self.child(
            window,
            "msctls_progress32",
            "",
            WS_CHILD | WS_VISIBLE,
            margin,
            s(288),
            content_width,
            s(20),
            ID_PROGRESS,
            fonts.body,
        );
        let status = self.child(
            window,
            "STATIC",
            "Ready. Close other apps, then click Start Test.",
            WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX | SS_LEFTNOWORDWRAP,
            margin,
            s(316),
            content_width,
            s(26),
            ID_LABEL_STATUS,
            fonts.body_bold,
        );
        let details = self.child(
            window,
            "STATIC",
            "Tip: let the test run for at least 30 minutes. Overnight gives better confidence.",
            WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
            margin,
            s(344),
            content_width,
            s(46),
            ID_LABEL_DETAILS,
            fonts.mono,
        );
        let _divider_bottom = self.label(
            window,
            "",
            SS_ETCHEDHORZ,
            margin,
            s(404),
            content_width,
            s(2),
            fonts.small,
        );
        let _footer = self.label(
            window,
            "Close other apps before testing. The test repeats until you press Stop.\nIt sees only RAM Windows gives to normal programs; firmware-reserved memory is not visible.",
            SS_LEFT | SS_NOPREFIX,
            margin,
            s(416),
            content_width,
            s(46),
            fonts.small,
        );

        self.fonts = Some(fonts);
        self.controls = Some(Controls {
            memory_info,
            auto_check,
            reserve_edit,
            mb_edit,
            start,
            stop,
            view_report,
            progress,
            status,
            details,
        });

        if self.controls().start.is_null()
            || self.controls().stop.is_null()
            || self.controls().auto_check.is_null()
            || self.controls().progress.is_null()
            || self.controls().memory_info.is_null()
            || self.controls().status.is_null()
            || self.controls().details.is_null()
            || self.controls().view_report.is_null()
        {
            return false;
        }

        unsafe {
            SendMessageW(self.controls().progress, PBM_SETRANGE32, 0, 1000);
            SendMessageW(self.controls().progress, PBM_SETBARCOLOR, 0, 0x0099_5A2B);
            SendMessageW(self.controls().progress, PBM_SETBKCOLOR, 0, 0x00EC_E9E4);
        }
        set_checked(self.controls().auto_check, true);
        set_progress(self.controls().progress, 0, PBST_NORMAL);
        enable(self.controls().stop, false);
        enable(self.controls().view_report, false);
        enable(self.controls().mb_edit, false);
        enable(self.controls().reserve_edit, true);
        self.sync_auto_preview();
        self.update_memory_label();
        unsafe {
            SetTimer(window, TIMER_ID, 150, ptr::null_mut());
        }
        true
    }

    fn update_memory_label(&self) {
        let info = memory_info();
        let cpus = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        let text = format!(
            "{} installed   |   {} available   |   {} commit available   |   {} logical CPUs",
            format_bytes(info.total_phys),
            format_bytes(info.avail_phys),
            format_bytes(info.avail_commit),
            cpus
        );
        set_text(self.controls().memory_info, &text);
    }

    fn sync_auto_preview(&self) {
        let controls = self.controls();
        let reserve = parse_edit_number(controls.reserve_edit).unwrap_or(0);
        let options = RunOptions {
            mode: RunMode::Auto,
            reserve_mb: reserve,
            threads: 0,
            duration: None,
        };
        let target = planned_target(&options);
        set_text(controls.mb_edit, &(target / MIB).to_string());
    }

    fn update_auto_controls(&self) {
        let auto = is_checked(self.controls().auto_check);
        enable(self.controls().reserve_edit, auto);
        enable(self.controls().mb_edit, !auto);
        if auto {
            self.sync_auto_preview();
        }
    }

    fn options_from_fields(&self) -> Result<(RunOptions, u64), String> {
        let controls = self.controls();
        let auto = is_checked(controls.auto_check);
        if auto {
            let reserve = parse_edit_number(controls.reserve_edit).unwrap_or(0);
            if reserve > 16_777_216 {
                return Err("Reserve must be at most 16777216 MB.".into());
            }
            let options = RunOptions {
                mode: RunMode::Auto,
                reserve_mb: reserve,
                threads: 0,
                duration: None,
            };
            let target = planned_target(&options);
            Ok((options, target))
        } else {
            let mb = parse_edit_number(controls.mb_edit)
                .ok_or_else(|| "Enter a custom size in MB.".to_string())?;
            if mb == 0 || mb > 16_777_216 {
                return Err("Custom size must be between 1 and 16777216 MB.".into());
            }
            let options = RunOptions {
                mode: RunMode::FixedMb(mb),
                reserve_mb: 0,
                threads: 0,
                duration: None,
            };
            Ok((options, mb * MIB))
        }
    }

    fn start_test(&mut self, window: HWND) {
        if self.session.is_some() {
            return;
        }
        let (options, target) = match self.options_from_fields() {
            Ok(value) => value,
            Err(message) => {
                message_box(
                    window,
                    &message,
                    "Cannot start test",
                    MB_OK | MB_ICONWARNING,
                );
                return;
            }
        };
        if target < MIB {
            self.set_status("Not enough free memory to test.", StatusTone::Error);
            set_text(
                self.controls().details,
                "Close other apps, or lower \"Leave free for Windows\", then try again.",
            );
            return;
        }

        let auto = is_checked(self.controls().auto_check);
        let info = memory_info();
        let large_custom = target > info.avail_phys.saturating_mul(80) / 100;
        if auto || large_custom {
            let message = if auto {
                format!(
                    "This will use about {} of RAM and leave {} MB free for Windows.\r\n\r\nSave your work and close other apps first. Your PC may feel slow until you press Stop.\r\n\r\nStart the test?",
                    format_bytes(target),
                    options.reserve_mb
                )
            } else {
                format!(
                    "This custom test will use {}. Windows reports {} free right now.\r\n\r\nSave your work and close other apps first. Your PC may feel slow while the test runs.\r\n\r\nStart the test?",
                    format_bytes(target),
                    format_bytes(info.avail_phys)
                )
            };
            if message_box(
                window,
                &message,
                "Start memory test",
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDYES
            {
                return;
            }
        }

        if auto {
            set_text(self.controls().mb_edit, &(target / MIB).to_string());
        }
        self.run_description = match options.mode {
            RunMode::Auto => format!(
                "Test all unused RAM, leaving {} MB free for Windows",
                options.reserve_mb
            ),
            RunMode::FixedMb(mb) => format!("Custom test size: {mb} MB"),
        };
        self.last_report = None;
        self.status_tone = StatusTone::Working;
        let controls = self.controls();
        enable(controls.start, false);
        enable(controls.auto_check, false);
        enable(controls.reserve_edit, false);
        enable(controls.mb_edit, false);
        enable(controls.stop, true);
        enable(controls.view_report, false);
        set_progress(controls.progress, 0, PBST_NORMAL);
        set_text(controls.status, "Getting memory ready...");
        let detail = format!(
            "Reserving {}. This can take a moment. Leave the PC on while it runs.",
            format_bytes(target)
        );
        set_text(controls.details, &detail);

        self.session = Some(RunSession::start(options));
        self.testing_started_at = None;
        self.close_when_done = false;
        self.stop_requested = false;
    }

    fn request_stop(&mut self) {
        if self
            .session
            .as_ref()
            .is_some_and(|session| !session.is_finished())
        {
            if let Some(session) = &self.session {
                session.shared.stop.store(true, Ordering::Release);
            }
            self.stop_requested = true;
            self.set_status("Stopping test...", StatusTone::Working);
            enable(self.controls().stop, false);
        }
    }

    fn on_timer(&mut self, window: HWND) {
        let Some(session) = &self.session else {
            return;
        };
        let shared = Arc::clone(&session.shared);
        if shared.finished.load(Ordering::Acquire) {
            self.finish_session(window);
            return;
        }

        let phase = shared.phase();
        if phase == 2 && self.testing_started_at.is_none() {
            self.testing_started_at = Some(Instant::now());
        }
        let controls = self.controls();
        if phase == 1 {
            let target = shared.target_bytes.load(Ordering::Relaxed);
            if !self.stop_requested {
                set_text(controls.status, "Getting memory ready...");
            }
            let text = format!(
                "Reserving {}. This can take a moment.",
                format_bytes(target)
            );
            set_text(controls.details, &text);
            return;
        }

        if phase == 2 {
            let allocated = shared.allocated_bytes.load(Ordering::Relaxed);
            let work = shared.work.load(Ordering::Relaxed);
            let pass_bytes = shared.pass_bytes.load(Ordering::Relaxed);
            let (completed, percent) = if pass_bytes == 0 {
                (0, 0.0)
            } else {
                (
                    work / pass_bytes,
                    (work % pass_bytes) as f64 * 100.0 / pass_bytes as f64,
                )
            };
            let pass_number = if percent == 0.0 && completed > 0 {
                completed
            } else {
                completed + 1
            };
            let elapsed = self
                .testing_started_at
                .map(|value| value.elapsed().as_secs_f64())
                .unwrap_or(0.0)
                .max(0.001);
            let rate = work as f64 / elapsed;
            let position = if pass_bytes == 0 {
                0
            } else {
                ((work % pass_bytes) * 1000 / pass_bytes) as usize
            };
            set_progress(controls.progress, position, PBST_NORMAL);
            if !self.stop_requested {
                set_text(
                    controls.status,
                    &format!(
                        "Testing {} - round {} ({:.0}%)",
                        format_bytes(allocated),
                        pass_number,
                        percent
                    ),
                );
            }
            let rate_text = if rate >= GIB as f64 {
                format!("{:.1} GB/s", rate / GIB as f64)
            } else {
                format!("{:.1} MB/s", rate / MIB as f64)
            };
            set_text(
                controls.details,
                &format!(
                    "Verified {} at {}   |   {} elapsed   |   0 errors",
                    format_bytes(work),
                    rate_text,
                    format_elapsed(elapsed)
                ),
            );
        }
    }

    fn finish_session(&mut self, window: HWND) {
        let Some(session) = self.session.take() else {
            if self.close_when_done {
                self.close_when_done = false;
                unsafe {
                    DestroyWindow(window);
                }
            }
            return;
        };
        let shared = Arc::clone(&session.shared);
        let outcome = session.finish();

        let target = shared.target_bytes.load(Ordering::Acquire);
        let allocated = shared.allocated_bytes.load(Ordering::Acquire);
        let threads = shared.threads.load(Ordering::Acquire);
        let work = shared.work.load(Ordering::Acquire);
        let pass_bytes = shared.pass_bytes.load(Ordering::Acquire);
        let (completed, percent) = if pass_bytes == 0 {
            (0, 0.0)
        } else {
            (
                work / pass_bytes,
                (work % pass_bytes) as f64 * 100.0 / pass_bytes as f64,
            )
        };
        let test_elapsed = self
            .testing_started_at
            .map(|started| started.elapsed().as_secs_f64())
            .unwrap_or(0.0);

        self.enable_idle_controls();
        self.update_memory_label();
        if is_checked(self.controls().auto_check) {
            self.sync_auto_preview();
        }
        self.testing_started_at = None;
        self.stop_requested = false;

        if self.close_when_done {
            self.close_when_done = false;
            unsafe {
                DestroyWindow(window);
            }
            return;
        }

        match outcome {
            RunOutcome::MemoryError(error) => {
                let now = local_time();
                let (readable_time, compact_time) = timestamp_strings(&now);
                let report = build_error_report(
                    &error,
                    allocated,
                    target,
                    threads,
                    test_elapsed,
                    &self.run_description,
                    &readable_time,
                );
                let saved_path = save_error_report(&report, &compact_time);
                let mut message = format!("Memory error detected.\r\n\r\n{report}");
                match &saved_path {
                    Ok(path) => message.push_str(&format!("\r\n\r\nA copy was saved to:\r\n{path}")),
                    Err(_) => message.push_str(
                        "\r\n\r\nA copy could not be saved automatically. Press Ctrl+C to copy this message.",
                    ),
                }
                message.push_str(
                    "\r\n\r\nPress Ctrl+C to copy this message.\r\n\r\nThe test has stopped and its memory has been released.",
                );

                self.set_status("Memory error detected.", StatusTone::Error);
                let difference = error.actual ^ error.expected;
                let bit = 63u32.saturating_sub(difference.leading_zeros());
                set_text(
                    self.controls().details,
                    &format!(
                        "{} | offset 0x{:016x} ({:.2} MB) | bit {}\r\nExpected 0x{:016x} | read 0x{:016x} | use View report",
                        error.test,
                        error.offset,
                        error.offset as f64 / MIB as f64,
                        bit,
                        error.expected,
                        error.actual
                    ),
                );
                set_progress(self.controls().progress, 1000, PBST_ERROR);
                self.last_report = Some(message.clone());
                enable(self.controls().view_report, true);
                unsafe {
                    MessageBeep(MB_ICONERROR);
                }
                message_box(
                    window,
                    &message,
                    "Memory error detected",
                    MB_OK | MB_ICONERROR,
                );
            }
            RunOutcome::SetupError(error) => {
                set_progress(self.controls().progress, 0, PBST_ERROR);
                self.set_status("Test could not start.", StatusTone::Error);
                let mut detail = error.message.clone();
                if error.code != 0 {
                    detail.push_str(&format!("\r\nWindows error code: {}", error.code));
                }
                set_text(self.controls().details, &detail);
                let message = format!(
                    "The test could not start.\r\n\r\n{detail}\r\n\r\nTry closing other apps, or lower \"Leave free for Windows\", then start again."
                );
                message_box(window, &message, "Cannot start test", MB_OK | MB_ICONERROR);
            }
            RunOutcome::Completed => {
                let position = if pass_bytes == 0 {
                    0
                } else {
                    ((work % pass_bytes) * 1000 / pass_bytes) as usize
                };
                set_progress(self.controls().progress, position, PBST_NORMAL);
                self.set_status("Test stopped. No memory errors found.", StatusTone::Success);
                let detail = format!(
                    "{} tested for {} across {} threads | {} full rounds + {:.0}% | Longer runs find more faults.",
                    format_bytes(allocated),
                    format_elapsed(test_elapsed),
                    threads,
                    completed,
                    percent
                );
                set_text(self.controls().details, &detail);
            }
        }
    }

    fn enable_idle_controls(&self) {
        let controls = self.controls();
        enable(controls.start, true);
        enable(controls.stop, false);
        enable(controls.auto_check, true);
        let auto = is_checked(controls.auto_check);
        enable(controls.reserve_edit, auto);
        enable(controls.mb_edit, !auto);
    }

    fn toggle_auto(&self) {
        self.update_auto_controls();
    }

    fn show_help(&self, window: HWND) {
        let text = "How to use Rusty Memtest\r\n\r\n1. Save your work and close other apps.\r\n2. Leave \"Test all unused RAM\" checked for a normal test.\r\n   - \"Leave free for Windows\" keeps some RAM unused. Raise it if the PC feels slow.\r\n   - \"Custom size\" is only for a specific amount or a retest.\r\n3. Click Start Test. The test keeps running until you click Stop.\r\n   Leave it running for at least 30 minutes. Overnight gives better confidence.\r\n\r\nThe test writes private RAM and checks every byte. Your PC may feel slow while it runs.\r\n\r\nIf a memory error appears\r\nThe test stops and shows what to do next. Copy the report or use the saved copy. Common fixes: reseat the RAM, test one module at a time, turn off XMP/EXPO, or lower the memory speed.\r\n\r\nNo administrator rights are needed. Firmware-reserved RAM is not visible to this test.";
        message_box(
            window,
            text,
            "How to use Rusty Memtest",
            MB_OK | MB_ICONINFORMATION,
        );
    }

    fn show_last_report(&self, window: HWND) {
        if let Some(report) = &self.last_report {
            message_box(
                window,
                report,
                "Last memory error report",
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn show_about(&self, window: HWND) {
        let text = format!(
            "Rusty Memtest {}\r\n\r\nA simple 64-bit memory tester for Windows 10 and 11.\r\n\r\nThe direct descendant of the classic 32-bit Windows memory tester, rebuilt from scratch in Rust.\r\n\r\nMIT License. Fully open source.\r\nhttps://github.com/alfagun74/rusty-memtest",
            env!("CARGO_PKG_VERSION")
        );
        message_box(
            window,
            &text,
            "About Rusty Memtest",
            MB_OK | MB_ICONINFORMATION,
        );
    }

    /// Returns true when the close request was handled (the window is still alive).
    fn handle_close(&mut self, window: HWND) -> bool {
        if let Some(session) = &self.session {
            if !session.is_finished() {
                let answer = message_box(
                    window,
                    "A memory test is running.\n\nStop the test and exit?",
                    "Rusty Memtest",
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                );
                if answer != IDYES {
                    return true;
                }
                session.shared.stop.store(true, Ordering::Release);
                self.stop_requested = true;
                self.close_when_done = true;
                set_text(self.controls().status, "Stopping test...");
                enable(self.controls().stop, false);
                return true;
            }
        }
        if let Some(session) = self.session.take() {
            let _ = session.finish();
        }
        false
    }

    fn handle_command(&mut self, window: HWND, wparam: WPARAM) -> bool {
        let id = (wparam & 0xFFFF) as i32;
        let code = ((wparam >> 16) & 0xFFFF) as u16;
        if id == IDOK {
            self.start_test(window);
            return true;
        }
        if id == IDCANCEL {
            self.request_stop();
            return true;
        }
        if code == BN_CLICKED {
            match id {
                ID_CHECK_AUTO => {
                    self.toggle_auto();
                }
                ID_BTN_START => {
                    self.start_test(window);
                }
                ID_BTN_STOP => {
                    self.request_stop();
                }
                ID_BTN_HELP => {
                    self.show_help(window);
                }
                ID_BTN_VIEW_REPORT => {
                    self.show_last_report(window);
                }
                ID_BTN_ABOUT => {
                    self.show_about(window);
                }
                _ => {}
            }
            return true;
        }
        if code == EN_CHANGE && id == ID_EDIT_RESERVE && is_checked(self.controls().auto_check) {
            self.sync_auto_preview();
            return true;
        }
        false
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = lparam as *const CREATESTRUCTW;
        if !create.is_null() {
            let app = (*create).lpCreateParams;
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, app as isize);
            }
        }
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }

    let pointer = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *mut App;
    if pointer.is_null() {
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    let app = unsafe { &mut *pointer };

    match message {
        WM_CREATE => {
            if app.create_ui(window) {
                0
            } else {
                -1
            }
        }
        WM_TIMER => {
            if wparam == TIMER_ID && app.controls.is_some() {
                app.on_timer(window);
            }
            0
        }
        WM_COMMAND => {
            if app.controls.is_none() {
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            } else if app.handle_command(window, wparam) {
                0
            } else {
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
        WM_CLOSE => {
            if app.handle_close(window) {
                0
            } else {
                unsafe {
                    DestroyWindow(window);
                }
                0
            }
        }
        WM_SHOWWINDOW => {
            if wparam != 0 && !app.focused_once && app.controls.is_some() {
                app.focused_once = true;
                unsafe {
                    SetFocus(app.controls().start);
                }
            }
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_KEYDOWN => {
            if wparam == 0x1B {
                // Escape: stop a running test.
                if app.session.is_some() {
                    app.request_stop();
                    return 0;
                }
            }
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let tone_color = if lparam as HWND == app.controls().status {
                match app.status_tone {
                    StatusTone::Normal => RGB_BLACK,
                    StatusTone::Working => RGB_STATUS_WORKING,
                    StatusTone::Success => RGB_STATUS_SUCCESS,
                    StatusTone::Error => RGB_STATUS_ERROR,
                }
            } else {
                RGB_BLACK
            };
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, tone_color);
                GetSysColorBrush(COLOR_BTNFACE) as LRESULT
            }
        }
        WM_CTLCOLORBTN => unsafe { GetSysColorBrush(COLOR_BTNFACE) as LRESULT },
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            unsafe {
                SetBkColor(hdc, RGB_WHITE);
                SetTextColor(hdc, RGB_GRAY);
                GetStockObject(WHITE_BRUSH) as LRESULT
            }
        }
        WM_DESTROY => {
            unsafe {
                KillTimer(window, TIMER_ID);
            }
            if let Some(mut session) = app.session.take() {
                session.shared.stop.store(true, Ordering::Release);
                session.join();
            }
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            }
            let result = unsafe { DefWindowProcW(window, message, wparam, lparam) };
            if !pointer.is_null() {
                drop(unsafe { Box::from_raw(pointer) });
            }
            result
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

pub fn run() {
    unsafe {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        SetProcessDpiAwarenessContext(-4isize);
    }
    let mut dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 {
        dpi = 96;
    }
    let scale =
        |value: i32| -> i32 { ((value as f64) * (dpi as f64) / 96.0).round().max(1.0) as i32 };

    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let class_name = to_wide("RustyMemtestWindowClass");
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0x0003, // CS_HREDRAW | CS_VREDRAW
        lpfnWndProc: window_proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: unsafe { LoadIconW(ptr::null_mut(), 32512 as LPCWSTR) },
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), 32512 as LPCWSTR) },
        hbrBackground: (COLOR_BTNFACE + 1) as isize as HBRUSH,
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
        hIconSm: unsafe { LoadIconW(ptr::null_mut(), 32512 as LPCWSTR) },
    };
    let atom = unsafe { RegisterClassExW(&class) };
    if atom == 0 {
        let error = unsafe { GetLastError() };
        if error != 1410 {
            message_box(
                ptr::null_mut(),
                "Could not register the window class.",
                "Rusty Memtest",
                MB_OK | MB_ICONERROR,
            );
            return;
        }
    }

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let ex_style = WS_EX_CONTROLPARENT | WS_EX_APPWINDOW;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: scale(760),
        bottom: scale(478),
    };
    unsafe {
        AdjustWindowRectEx(&mut rect, style, 0, ex_style);
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let screen_width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((screen_width - width) / 2).max(0);
    let y = ((screen_height - height) / 2).max(0);

    let app = Box::new(App::new(dpi));
    let app_pointer = Box::into_raw(app);
    let title = to_wide("Rusty Memtest - Windows Memory Test");

    let window = unsafe {
        CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            app_pointer.cast::<c_void>(),
        )
    };
    if window.is_null() {
        message_box(
            ptr::null_mut(),
            "Could not create the main window.",
            "Rusty Memtest",
            MB_OK | MB_ICONERROR,
        );
        return;
    }

    unsafe {
        ShowWindow(window, SW_SHOW);
        UpdateWindow(window);
        SetForegroundWindow(window);
    }

    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        let handled = unsafe { IsDialogMessageW(window, &mut message) };
        if handled == 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
