//! Lightweight Win32 startup window that stays responsive during GPU initialization.
use std::{mem::zeroed, ptr::null, ptr::null_mut, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub struct Splash {
    window: usize,
    thread: thread::JoinHandle<()>,
}

impl Splash {
    pub fn show() -> Option<Self> {
        let (ready, receive) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("startup-splash".into())
            .spawn(move || unsafe { run(ready) })
            .ok()?;
        let window = receive.recv().ok()?;
        Some(Self { window, thread })
    }
}

impl Drop for Splash {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        // The thread owns the window and handles destruction on its message loop.
        // Dropping the join handle lets Studio show even if a drag is still ending.
        let _ = &self.thread;
    }
}

unsafe fn run(ready: mpsc::SyncSender<usize>) {
    let class = wide("PigmentStudioStartup");
    let title = wide("Pigment Studio — Loading");
    let instance = GetModuleHandleW(null());
    let mut descriptor: WNDCLASSW = zeroed();
    descriptor.hInstance = instance;
    descriptor.lpszClassName = class.as_ptr();
    descriptor.lpfnWndProc = Some(window_proc);
    descriptor.hCursor = LoadCursorW(null_mut(), IDC_SIZEALL);
    if RegisterClassW(&descriptor) == 0 {
        return;
    }

    let mut area: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
    let screen = GetDC(null_mut());
    let dpi = if screen.is_null() {
        96
    } else {
        let dpi = GetDeviceCaps(screen, LOGPIXELSX as i32).max(96);
        ReleaseDC(null_mut(), screen);
        dpi
    };
    let width = 480 * dpi / 96;
    let height = 230 * dpi / 96;
    let window = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        area.left + (area.right - area.left - width) / 2,
        area.top + (area.bottom - area.top - height) / 2,
        width,
        height,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if !window.is_null() {
        ShowWindow(window, SW_SHOWNOACTIVATE);
        UpdateWindow(window);
        if ready.send(window as usize).is_ok() {
            let mut message: MSG = zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        } else {
            DestroyWindow(window);
        }
    }
    UnregisterClassW(class.as_ptr(), instance);
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => HTCAPTION as LRESULT,
        WM_PAINT => {
            let mut info: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(window, &mut info);
            let mut area: RECT = zeroed();
            GetClientRect(window, &mut area);
            if !dc.is_null() {
                paint(dc, area.right, area.bottom);
            }
            EndPaint(window, &info);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

unsafe fn paint(dc: HDC, width: i32, height: i32) {
    let x = |n| n * width / 480;
    let y = |n| n * height / 230;
    let fill = |left, top, right, bottom, color| {
        let rect = RECT {
            left: x(left),
            top: y(top),
            right: x(right),
            bottom: y(bottom),
        };
        let brush = CreateSolidBrush(color);
        if !brush.is_null() {
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
        }
    };
    fill(0, 0, 480, 230, rgb(111, 83, 55));
    fill(1, 1, 479, 229, rgb(24, 27, 35));
    for (index, color) in [
        rgb(44, 73, 107),
        rgb(71, 137, 129),
        rgb(183, 132, 73),
        rgb(221, 208, 181),
    ]
    .into_iter()
    .enumerate()
    {
        let left = 35 + index as i32 * 30;
        fill(left, 37, left + 24, 46, color);
    }

    SetBkMode(dc, TRANSPARENT as i32);
    text(
        dc,
        "Pigment Studio",
        x(35),
        y(71),
        y(49),
        600,
        rgb(243, 234, 215),
    );
    fill(35, 151, 445, 152, rgb(67, 64, 65));
    text(
        dc,
        "Loading painting workspace…",
        x(35),
        y(170),
        y(19),
        400,
        rgb(190, 201, 201),
    );
}

unsafe fn text(dc: HDC, label: &str, x: i32, y: i32, size: i32, weight: i32, color: u32) {
    let font_name = wide("Segoe UI");
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        font_name.as_ptr(),
    );
    let previous = if font.is_null() {
        null_mut()
    } else {
        SelectObject(dc, font)
    };
    let label: Vec<_> = label.encode_utf16().collect();
    SetTextColor(dc, color);
    TextOutW(dc, x, y, label.as_ptr(), label.len() as i32);
    if !previous.is_null() {
        SelectObject(dc, previous);
    }
    if !font.is_null() {
        DeleteObject(font);
    }
}

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
