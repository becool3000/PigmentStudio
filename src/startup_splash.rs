//! Lightweight Win32 startup window that stays responsive during GPU initialization.
use crate::shader_progress::{self as shaders, Progress};
use std::{
    cell::OnceCell,
    mem::zeroed,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub struct Splash {
    pub progress: Progress,
    window: usize,
    thread: thread::JoinHandle<()>,
}

const WIDTH: i32 = 510;
const HEIGHT: i32 = 454;
const SAYINGS: &[&str] = &[
    "A blank canvas is just a very early draft.",
    "Checking the coffee for paintbrushes.",
    "Giving the shadows a little space.",
    "Asking the vanishing point to stay put.",
    "Teaching wet paint to take its time.",
    "Convincing the palette knife it’s a brush.",
    "Counting the bristles. One just moved.",
    "Making room for one more shade of blue.",
];

// The message loop has its own thread, including during a native window drag.
thread_local! {
    static VIEW: OnceCell<(Progress, Instant, usize)> = const { OnceCell::new() };
}

impl Splash {
    pub fn show() -> Option<Self> {
        let (ready, receive) = mpsc::sync_channel(0);
        let progress = Progress::default();
        let view = progress.clone();
        let thread = thread::Builder::new()
            .name("startup-splash".into())
            .spawn(move || {
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_millis();
                VIEW.with(|cell| {
                    cell.get_or_init(|| (view, Instant::now(), seed as usize));
                });
                unsafe { run(ready) }
            })
            .ok()?;
        let window = receive.recv().ok()?;
        Some(Self {
            progress,
            window,
            thread,
        })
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
    let dpi = dpi.min(((area.bottom - area.top) * 96 / HEIGHT).max(96));
    let width = WIDTH * dpi / 96;
    let height = HEIGHT * dpi / 96;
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
        SetTimer(window, 1, 33, None);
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
        WM_TIMER => {
            InvalidateRect(window, null(), 0);
            0
        }
        WM_PAINT => {
            let mut info: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(window, &mut info);
            let mut area: RECT = zeroed();
            GetClientRect(window, &mut area);
            if !dc.is_null() {
                VIEW.with(|cell| {
                    if let Some((progress, start, seed)) = cell.get() {
                        let stages = progress.snapshot();
                        let elapsed = start.elapsed();
                        let saying =
                            SAYINGS[(*seed + elapsed.as_secs() as usize / 4) % SAYINGS.len()];
                        paint(
                            dc,
                            area.right,
                            area.bottom,
                            stages,
                            elapsed.as_secs_f32(),
                            saying,
                        );
                    }
                });
            }
            EndPaint(window, &info);
            0
        }
        WM_DESTROY => {
            KillTimer(window, 1);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

unsafe fn paint(
    screen: HDC,
    width: i32,
    height: i32,
    stages: [u8; shaders::COUNT],
    time: f32,
    saying: &str,
) {
    // Composite the whole frame before presenting so the text never flickers.
    let dc = CreateCompatibleDC(screen);
    if dc.is_null() {
        return;
    }
    let bitmap = CreateCompatibleBitmap(screen, width, height);
    if bitmap.is_null() {
        DeleteDC(dc);
        return;
    }
    let old = SelectObject(dc, bitmap);
    let x = |n| n * width / WIDTH;
    let y = |n| n * height / HEIGHT;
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
    let teal = rgb(91, 201, 180);
    let gold = rgb(242, 182, 99);
    let ivory = rgb(248, 238, 217);
    let muted = rgb(163, 177, 187);
    let rule = rgb(57, 65, 74);
    fill(0, 0, WIDTH, HEIGHT, rgb(143, 103, 65));
    fill(1, 1, WIDTH - 1, HEIGHT - 1, rgb(24, 27, 35));
    SetBkMode(dc, TRANSPARENT as i32);
    let label = |s: &str, left, top, size, weight, color| {
        text(dc, s, x(left), y(top), y(size), weight, color);
    };
    label("Pigment Studio", 26, 16, 34, 600, ivory);

    // A brush sweeps back and forth, overpainting its previous stroke.
    let phase = time / 1.7;
    let tip = (62.0 - 62.0 * (phase * std::f32::consts::PI).cos()).round() as i32;
    let swatch = [teal, gold, rgb(117, 151, 229), rgb(239, 124, 108)];
    let pass = phase as usize;
    let curve = |i: i32| 57 - (6.0 * (i as f32 * 0.056).sin()) as i32;
    for i in 0..124 {
        let fresh = (i < tip) == (pass % 2 == 0);
        let color = swatch[(pass + if fresh { 0 } else { 3 }) % 4];
        let radius = 1 + (i.min(124 - i) / 6).min(4);
        fill(
            320 + i,
            curve(i) - radius,
            321 + i,
            curve(i) + radius,
            color,
        );
    }
    let point = |a, b| POINT {
        x: x(320 + tip + a),
        y: y(curve(tip) + b),
    };
    let stroke = |from, to, size, color| {
        let pen = CreatePen(PS_SOLID, x(size), color);
        if !pen.is_null() {
            let previous = SelectObject(dc, pen);
            Polyline(dc, [from, to].as_ptr(), 2);
            SelectObject(dc, previous);
            DeleteObject(pen);
        }
    };
    stroke(point(8, -12), point(27, -40), 5, rgb(193, 118, 66));
    stroke(point(0, 0), point(7, -10), 9, ivory);
    stroke(point(0, 0), point(2, -3), 8, swatch[pass % 4]);
    stroke(point(6, -9), point(11, -16), 9, muted);

    let ready = stages.iter().filter(|&&s| s == shaders::READY).count();
    let title = if ready == stages.len() {
        "Opening workspace"
    } else if stages == [shaders::QUEUED; shaders::COUNT] {
        "Starting Direct3D 12"
    } else {
        "Preparing shaders"
    };
    label(title, 28, 79, 17, 600, ivory);
    label(
        &format!("{ready} / {} ready", stages.len()),
        387,
        80,
        15,
        600,
        teal,
    );
    fill(28, 110, WIDTH - 28, 111, rule);
    for (i, stage) in stages.into_iter().enumerate() {
        let name = match i {
            shaders::UI => "UI vertex",
            i if i > shaders::UI => "UI pixel",
            i => shaders::PAINT[i],
        };
        let (status, color) = match stage {
            shaders::QUEUED => ("Queued", muted),
            shaders::PREPARING => ("Preparing", gold),
            shaders::CACHE => ("Cache lookup", gold),
            shaders::COMPILING => ("Compiling", gold),
            shaders::LINKING => ("Linking", gold),
            _ => ("Ready", teal),
        };
        let top = 119 + i as i32 * 27;
        label(
            name,
            28,
            top,
            16,
            500,
            if stage == shaders::QUEUED {
                muted
            } else {
                ivory
            },
        );
        label(status, 387, top + 1, 14, 500, color);
        let left = 161;
        let end = left + 210 * i32::from(stage) / i32::from(shaders::READY);
        fill(left, top + 8, left + 210, top + 14, rule);
        if stage != shaders::QUEUED {
            fill(left, top + 8, end, top + 14, color);
            if stage != shaders::READY {
                let offset = ((time * 110.0) as i32 + i as i32 * 17) % (end - left);
                fill(
                    left + offset,
                    top + 8,
                    (left + offset + 12).min(end),
                    top + 14,
                    ivory,
                );
            }
        }
    }
    fill(28, 398, WIDTH - 28, 399, rule);
    label(saying, 28, 412, 16, 400, ivory);
    BitBlt(screen, 0, 0, width, height, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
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
