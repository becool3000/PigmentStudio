use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    mem::MaybeUninit,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Input::Pointer::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hover,
    HoverLeave,
    Down,
    Move,
    Up,
    Cancel,
    MouseCaptureLost,
    UiDown,
    UiMove,
    UiUp,
    UiCancel,
}

#[derive(Clone, Copy)]
pub struct PenSample {
    pub position: [f32; 2],
    pub pressure: f32,
    pub timestamp_ms: u32,
    pub phase: Phase,
}

type SampleKey = (u64, u32, i32, i32, u32);

#[derive(Default)]
struct Input {
    track_hover: Cell<bool>,
    surfaces: Cell<[Option<egui::Rect>; 3]>,
    overlay: Cell<Option<egui::Rect>>,
    windows: RefCell<Vec<egui::Rect>>,
    active: Cell<Option<u32>>,
    pressed: Cell<bool>,
    ui_contact: Cell<bool>,
    native_press: Cell<bool>,
    promoted_gesture: Cell<Option<bool>>,
    trace_enabled: bool,
    trace: RefCell<VecDeque<String>>,
    last_sample: Cell<Option<SampleKey>>,
    samples: RefCell<Vec<PenSample>>,
}

pub struct PenInput {
    hwnd: HWND,
    input: Box<Input>,
}

impl PenInput {
    pub fn track_hover(&self, enabled: bool) {
        self.input.track_hover.set(enabled);
    }

    pub fn has_contact(&self) -> bool {
        self.input.active.get().is_some() && !self.input.ui_contact.get()
    }

    pub fn attach(window: &winit::window::Window) -> Result<Self, String> {
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err("The painting window does not expose a Win32 handle.".into());
        };
        let hwnd = handle.hwnd.get() as HWND;
        let input = Box::new(Input {
            trace_enabled: std::env::var_os("PIGMENT_INPUT_TRACE").is_some(),
            ..Input::default()
        });
        // The window and the boxed state are owned on the UI thread. Drop removes
        // the callback before it frees the pointer passed to comctl32.
        let installed = unsafe {
            SetWindowSubclass(
                hwnd,
                Some(window_proc),
                1,
                (&*input as *const Input) as usize,
            )
        };
        if installed == 0 {
            return Err("Could not connect Windows pen input. Restart the app.".into());
        }
        Ok(Self { hwnd, input })
    }

    pub fn surfaces(&self, surfaces: [Option<egui::Rect>; 3], overlay: Option<egui::Rect>) {
        self.input.surfaces.set(surfaces);
        self.input.overlay.set(overlay);
    }

    pub fn update_windows(&self, ctx: &egui::Context) {
        self.input.windows.replace(window_regions(ctx));
    }

    pub fn over_window(&self, point: egui::Pos2) -> bool {
        over_window(&self.input, point)
    }

    pub fn drain(&self) -> Vec<PenSample> {
        self.input.samples.take()
    }

    pub fn defer(&self, samples: &[PenSample]) {
        self.input
            .samples
            .borrow_mut()
            .splice(0..0, samples.iter().copied());
    }

    pub fn trace(&self, message: std::fmt::Arguments<'_>) {
        trace(&self.input, message);
    }

    pub fn save_trace(&self) -> Result<std::path::PathBuf, String> {
        let path = std::env::temp_dir().join("pigment-input-trace.txt");
        if !self.input.trace_enabled {
            return Err("Input tracing is disabled for this session.".into());
        }
        let text = self
            .input
            .trace
            .borrow()
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn reset_contact(&self) {
        // Retain promoted gesture ownership until its release, even when undo
        // cancels native paint contact. The release must follow its press.
        trace(&self.input, format_args!("reset contact"));
        let was_ui_pressed = self.input.ui_contact.get() && self.input.pressed.get();
        self.input.active.set(None);
        self.input.pressed.set(false);
        self.input.ui_contact.set(false);
        self.input.last_sample.set(None);
        self.input.samples.borrow_mut().clear();
        if was_ui_pressed {
            self.input.samples.borrow_mut().push(PenSample {
                position: [0.; 2],
                pressure: 0.,
                timestamp_ms: 0,
                phase: Phase::UiCancel,
            });
        }
    }
}

impl Drop for PenInput {
    fn drop(&mut self) {
        if self.input.trace_enabled {
            let _ = self.save_trace();
        }
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(window_proc), 1);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let input = unsafe { &*(data as *const Input) };
    let pointer_id = (wparam & 0xffff) as u32;

    match message {
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            let queued = !input.samples.borrow().is_empty();
            let message_contact = (wparam >> 16) as u32 & POINTER_MESSAGE_FLAG_INCONTACT != 0;
            let handled =
                unsafe { read_pointer(input, hwnd, pointer_id, message, message_contact) };
            if !queued && !input.samples.borrow().is_empty() {
                unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
            }
            if handled {
                return 0;
            }
        }
        WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED if input.active.get() == Some(pointer_id) => {
            end_contact(input, None);
            unsafe {
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
        }
        WM_POINTERLEAVE if input.track_hover.get() => {
            let mut pen = MaybeUninit::uninit();
            if unsafe { GetPointerPenInfo(pointer_id, pen.as_mut_ptr()) } != 0 {
                input.samples.borrow_mut().push(PenSample {
                    position: [0.; 2],
                    pressure: 0.,
                    timestamp_ms: 0,
                    phase: Phase::HoverLeave,
                });
                unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
            }
        }
        WM_KILLFOCUS | WM_CANCELMODE => {
            end_contact(input, None);
            unsafe {
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
        }
        WM_CAPTURECHANGED => input.samples.borrow_mut().push(PenSample {
            position: [0.; 2],
            pressure: 0.,
            timestamp_ms: 0,
            phase: Phase::MouseCaptureLost,
        }),
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE => {
            // Route the promoted press and release together, even if the pen
            // crosses from a widget to the canvas before lifting.
            let extra = unsafe { GetMessageExtraInfo() } as u32;
            let promoted_pen = (extra & 0xffff_ff80) == 0xff51_5700;
            let point = egui::pos2(
                (lparam as u32 & 0xffff) as i16 as f32,
                ((lparam as u32 >> 16) & 0xffff) as i16 as f32,
            );
            let suppress =
                promoted_pen && route_promoted(input, message, hit_surface(input, point));
            trace(input, format_args!("mouse msg={message:#x} promoted={promoted_pen} suppress={suppress} point={point:?}"));
            if suppress {
                if message == WM_LBUTTONUP && input.active.get().is_some() {
                    end_contact(input, None);
                    unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
                }
                return 0;
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

// Snapshot after egui finishes layout. Native pointer callbacks must not lock egui.
fn window_regions(ctx: &egui::Context) -> Vec<egui::Rect> {
    let scale = ctx.pixels_per_point();
    ctx.memory(|mem| {
        if mem.any_popup_open() {
            return vec![egui::Rect::EVERYTHING];
        }
        mem.layer_ids()
            .filter(|layer| {
                matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
                    && mem.areas().visible_last_frame(layer)
            })
            .filter_map(|layer| mem.area_rect(layer.id))
            .map(|rect| {
                let rect = rect.expand(5.);
                egui::Rect::from_min_max(
                    (rect.min.to_vec2() * scale).to_pos2(),
                    (rect.max.to_vec2() * scale).to_pos2(),
                )
            })
            .collect()
    })
}

fn over_window(input: &Input, point: egui::Pos2) -> bool {
    input
        .windows
        .borrow()
        .iter()
        .any(|rect| rect.contains(point))
}

fn hit_surface(input: &Input, point: egui::Pos2) -> bool {
    !over_window(input, point)
        && !input.overlay.get().is_some_and(|rect| rect.contains(point))
        && input
            .surfaces
            .get()
            .iter()
            .flatten()
            .any(|rect| rect.contains(point))
}

fn trace(input: &Input, message: std::fmt::Arguments<'_>) {
    if !input.trace_enabled {
        return;
    }
    let mut trace = input.trace.borrow_mut();
    if trace.len() == 4096 {
        trace.pop_front();
    }
    trace.push_back(format!("{} {message}", unsafe { GetMessageTime() }));
}

// Decide ownership once at press, including presses promoted before native pen
// delivery. Moving between chrome and canvas must not change release routing.
fn route_promoted(input: &Input, message: u32, on_surface: bool) -> bool {
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let suppress = input.active.get().is_some() || on_surface;
            input.promoted_gesture.set(Some(suppress));
            suppress
        }
        WM_LBUTTONUP => {
            let fallback = input.native_press.replace(false);
            input.promoted_gesture.take().unwrap_or(fallback)
        }
        WM_MOUSEMOVE => input
            .promoted_gesture
            .get()
            .unwrap_or(input.active.get().is_some()),
        _ => false,
    }
}

fn contact_phase(input: &Input, pressure: f32) -> Option<Phase> {
    // Ignore the 1–8/1024 residual pressure captured during tablet hover.
    // A higher start threshold prevents chatter around the release threshold.
    let threshold = if input.pressed.get() { 8.0 } else { 16.0 } / 1024.0;
    let pressed = pressure > threshold;
    match (input.pressed.replace(pressed), pressed) {
        (false, true) => Some(Phase::Down),
        (true, true) => Some(Phase::Move),
        (true, false) => Some(Phase::Cancel),
        (false, false) => None,
    }
}

fn ui_phase(phase: Phase, ui: bool) -> Phase {
    if !ui {
        return phase;
    }
    match phase {
        Phase::Down => Phase::UiDown,
        Phase::Move => Phase::UiMove,
        Phase::Up => Phase::UiUp,
        Phase::Cancel => Phase::UiCancel,
        other => other,
    }
}

fn end_contact(input: &Input, release: Option<(egui::Pos2, u32)>) {
    let was_ui = input.ui_contact.replace(false);
    input.active.set(None);
    input.last_sample.set(None);
    if input.pressed.replace(false) {
        let (position, timestamp_ms, phase) = match release {
            Some((point, time)) => ([point.x, point.y], time, Phase::Up),
            None => ([0.; 2], 0, Phase::Cancel),
        };
        input.samples.borrow_mut().push(PenSample {
            position,
            pressure: 0.,
            timestamp_ms,
            phase: ui_phase(phase, was_ui),
        });
    } else if let Some((point, timestamp_ms)) = release.filter(|_| input.track_hover.get()) {
        input.samples.borrow_mut().push(PenSample {
            position: [point.x, point.y],
            pressure: 0.,
            timestamp_ms,
            phase: Phase::Hover,
        });
    }
}

unsafe fn read_pointer(
    input: &Input,
    hwnd: HWND,
    id: u32,
    message: u32,
    message_contact: bool,
) -> bool {
    let active = input.active.get() == Some(id);
    if message != WM_POINTERDOWN && !active {
        if input.track_hover.get() || input.trace_enabled {
            let mut hover = MaybeUninit::uninit();
            if unsafe { GetPointerPenInfo(id, hover.as_mut_ptr()) } != 0 {
                let hover = unsafe { hover.assume_init() };
                let flags = hover.pointerInfo.pointerFlags;
                if input.track_hover.get()
                    && message == WM_POINTERUPDATE
                    && !message_contact
                    && flags & (POINTER_FLAG_INCONTACT | POINTER_FLAG_CANCELED) == 0
                    && flags & POINTER_FLAG_INRANGE != 0
                {
                    if let Some(pos) = client_position(hwnd, hover.pointerInfo.ptPixelLocation) {
                        input.samples.borrow_mut().push(PenSample {
                            position: [pos.x, pos.y],
                            pressure: 0.,
                            timestamp_ms: hover.pointerInfo.dwTime,
                            phase: Phase::Hover,
                        });
                    }
                }
                trace(input, format_args!(
                    "unowned pen msg={message:#x} id={id} flags={:#x} message_contact={message_contact} pressure={} mask={:#x}",
                    hover.pointerInfo.pointerFlags, hover.pressure, hover.penMask
                ));
            }
        }
        return false;
    }

    let mut current = MaybeUninit::uninit();
    if unsafe { GetPointerPenInfo(id, current.as_mut_ptr()) } == 0 {
        if active && (message == WM_POINTERUP || !message_contact) {
            end_contact(input, None);
        }
        return active;
    }
    let current = unsafe { current.assume_init() };
    let flags = current.pointerInfo.pointerFlags;
    if flags & POINTER_FLAG_CANCELED != 0 {
        if active {
            end_contact(input, None);
        }
        return active;
    }
    trace(input, format_args!(
        "pen msg={message:#x} id={id} flags={flags:#x} message_contact={message_contact} pressure={} mask={:#x} active={active} history={}",
        current.pressure, current.penMask, current.pointerInfo.historyCount
    ));
    if message == WM_POINTERDOWN {
        if input.promoted_gesture.get() == Some(false) {
            return false;
        }
        if active {
            end_contact(input, None);
        }
        if input.active.get().is_some() {
            return false;
        }
        input.native_press.set(false);
        let Some(pos) = client_position(hwnd, current.pointerInfo.ptPixelLocation) else {
            return false;
        };
        if !message_contact || !in_contact(flags) {
            return false;
        }
        let ui = !hit_surface(input, pos);
        input.ui_contact.set(ui);
        trace(input, format_args!("native gesture point={pos:?} ui={ui}"));
        input.active.set(Some(id));
        input.native_press.set(true);
        push_contact(input, hwnd, &current);
        return true;
    }
    if message == WM_POINTERUP || flags & POINTER_FLAG_UP != 0 {
        let release = client_position(hwnd, current.pointerInfo.ptPixelLocation)
            .map(|point| (point, current.pointerInfo.dwTime));
        end_contact(input, release);
        return true;
    }
    if !message_contact || !in_contact(flags) {
        end_contact(input, None);
        return true;
    }

    // The current record already supplies the required capacity. Win32 writes
    // newest-first and may report fewer entries than requested.
    let mut count = current.pointerInfo.historyCount.clamp(1, 8192);
    if count == 1 {
        push_contact(input, hwnd, &current);
        return true;
    }
    let mut history = vec![current; count as usize];
    if unsafe { GetPointerPenInfoHistory(id, &mut count, history.as_mut_ptr()) } == 0 {
        push_contact(input, hwnd, &current);
    } else {
        let available = history.len().min(count as usize);
        for record in history[..available].iter().rev() {
            let record_flags = record.pointerInfo.pointerFlags;
            if in_contact(record_flags) && record_flags & POINTER_FLAG_UPDATE != 0 {
                push_contact(input, hwnd, record);
            }
        }
    }
    true
}

fn in_contact(flags: u32) -> bool {
    flags & (POINTER_FLAG_INCONTACT | POINTER_FLAG_UP | POINTER_FLAG_CANCELED)
        == POINTER_FLAG_INCONTACT
}

fn client_position(hwnd: HWND, mut point: POINT) -> Option<egui::Pos2> {
    (unsafe { ScreenToClient(hwnd, &mut point) } != 0)
        .then(|| egui::pos2(point.x as f32, point.y as f32))
}

fn push_contact(input: &Input, hwnd: HWND, record: &POINTER_PEN_INFO) {
    let pointer = &record.pointerInfo;
    let position = pointer.ptPixelLocation;
    let key = (
        pointer.PerformanceCount,
        pointer.dwTime,
        position.x,
        position.y,
        record.pressure,
    );
    if let Some(last) = input.last_sample.get() {
        let older = if key.0 != 0 && last.0 != 0 {
            key.0 < last.0
        } else {
            (key.1.wrapping_sub(last.1) as i32) < 0
        };
        if older || key == last {
            return;
        }
    }
    let Some(position) = client_position(hwnd, position) else {
        return;
    };
    input.last_sample.set(Some(key));
    let pressure = if record.penMask & PEN_MASK_PRESSURE != 0 {
        record.pressure.min(1024) as f32 / 1024.
    } else {
        0.65
    };
    let Some(phase) = contact_phase(input, pressure) else {
        return;
    };
    input.samples.borrow_mut().push(PenSample {
        position: [position.x, position.y],
        pressure,
        timestamp_ms: pointer.dwTime,
        phase: ui_phase(phase, input.ui_contact.get()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_contact_waits_for_pressure_and_recovers_after_zero() {
        let input = Input::default();
        input.active.set(Some(1));
        assert_eq!(contact_phase(&input, 0.), None);
        assert_eq!(contact_phase(&input, 0.001), None);
        assert_eq!(contact_phase(&input, 0.02), Some(Phase::Down));
        assert_eq!(contact_phase(&input, 0.2), Some(Phase::Move));
        assert_eq!(contact_phase(&input, 0.), Some(Phase::Cancel));
        assert_eq!(input.active.get(), Some(1));
        assert_eq!(contact_phase(&input, 0.), None);
        assert_eq!(contact_phase(&input, 0.16), Some(Phase::Down));
    }

    #[test]
    fn lift_closes_contact_and_suppresses_its_promoted_release() {
        let input = Input::default();
        assert!(!route_promoted(&input, WM_LBUTTONDOWN, false));
        assert!(!route_promoted(&input, WM_LBUTTONUP, false));
        input.active.set(Some(1));
        input.native_press.set(true);
        assert!(route_promoted(&input, WM_LBUTTONDOWN, false));
        assert_eq!(contact_phase(&input, 0.3), Some(Phase::Down));

        end_contact(&input, Some((egui::pos2(160., 20.), 10)));
        assert_eq!(input.active.get(), None);
        let samples = input.samples.take();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].phase, Phase::Up);
        assert_eq!(samples[0].pressure, 0.);
        assert!(route_promoted(&input, WM_LBUTTONUP, false));
        assert!(!route_promoted(&input, WM_LBUTTONDOWN, false));
    }

    #[test]
    fn hover_and_cancelled_history_cannot_feed_paint() {
        assert!(in_contact(POINTER_FLAG_UPDATE | POINTER_FLAG_INCONTACT));
        assert!(!in_contact(POINTER_FLAG_UPDATE));
        assert!(!in_contact(POINTER_FLAG_INCONTACT | POINTER_FLAG_UP));
        assert!(!in_contact(POINTER_FLAG_INCONTACT | POINTER_FLAG_CANCELED));
    }

    #[test]
    fn promoted_canvas_press_stays_suppressed_after_lift_and_reset() {
        let input = Input::default();
        assert!(route_promoted(&input, WM_LBUTTONDOWN, true));
        // Native input can arrive after the promoted press.
        input.active.set(Some(7));
        input.native_press.set(true);
        assert_eq!(contact_phase(&input, 0.8), Some(Phase::Down));
        end_contact(&input, None);
        // Hover and release outside the surface remain with this gesture.
        assert!(route_promoted(&input, WM_MOUSEMOVE, false));
        assert!(route_promoted(&input, WM_LBUTTONUP, false));
        assert!(!route_promoted(&input, WM_MOUSEMOVE, false));
        assert_eq!(input.promoted_gesture.get(), None);
        assert!(!input.native_press.get());
    }

    #[test]
    fn promoted_widget_press_keeps_its_release_when_crossing_canvas() {
        let input = Input::default();
        assert!(!route_promoted(&input, WM_LBUTTONDOWN, false));
        assert_eq!(input.promoted_gesture.get(), Some(false));
        assert!(!route_promoted(&input, WM_MOUSEMOVE, true));
        assert!(!route_promoted(&input, WM_LBUTTONUP, true));
        assert_eq!(input.promoted_gesture.get(), None);
        assert!(route_promoted(&input, WM_LBUTTONDOWN, true));
        assert!(route_promoted(&input, WM_LBUTTONUP, true));
    }

    #[test]
    fn native_contact_before_promoted_press_retains_release_ownership() {
        let input = Input::default();
        input.active.set(Some(1));
        input.native_press.set(true);
        assert!(route_promoted(&input, WM_LBUTTONDOWN, false));
        input.active.set(None);
        input.pressed.set(false);
        input.samples.borrow_mut().clear();
        assert!(route_promoted(&input, WM_LBUTTONUP, false));
        assert!(!route_promoted(&input, WM_MOUSEMOVE, false));
        assert!(!route_promoted(&input, WM_LBUTTONDOWN, false));
    }

    #[test]
    fn captured_hover_pressure_cannot_start_or_extend_a_stroke() {
        let input = Input::default();
        for raw in [1, 2, 5, 8, 12, 16, 3, 0] {
            assert_eq!(contact_phase(&input, raw as f32 / 1024.0), None);
        }
        assert_eq!(contact_phase(&input, 32.0 / 1024.0), Some(Phase::Down));
        assert_eq!(contact_phase(&input, 12.0 / 1024.0), Some(Phase::Move));
        assert_eq!(contact_phase(&input, 8.0 / 1024.0), Some(Phase::Cancel));
        for raw in [7, 2, 14, 8, 0] {
            assert_eq!(contact_phase(&input, raw as f32 / 1024.0), None);
        }
        assert_eq!(contact_phase(&input, 24.0 / 1024.0), Some(Phase::Down));
    }

    #[test]
    fn native_ui_contact_releases_button_and_cancel_never_becomes_paint() {
        let input = Input::default();
        input.ui_contact.set(true);
        input.active.set(Some(3));
        assert_eq!(
            ui_phase(contact_phase(&input, 0.08).unwrap(), true),
            Phase::UiDown
        );
        end_contact(&input, Some((egui::pos2(900., 180.), 24)));
        let samples = input.samples.take();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].phase, Phase::UiUp);
        assert_eq!(samples[0].position, [900., 180.]);
        assert!(!input.ui_contact.get());
        input.ui_contact.set(true);
        input.pressed.set(true);
        end_contact(&input, None);
        assert_eq!(input.samples.borrow()[0].phase, Phase::UiCancel);
        for phase in [Phase::Down, Phase::Move, Phase::Up, Phase::Cancel] {
            assert_eq!(ui_phase(phase, false), phase);
        }
    }

    #[test]
    fn ui_contact_filters_residual_pressure_before_button_press() {
        let input = Input::default();
        input.ui_contact.set(true);
        for raw in [0, 1, 5, 16] {
            assert_eq!(contact_phase(&input, raw as f32 / 1024.0), None);
        }
        assert_eq!(
            ui_phase(contact_phase(&input, 24.0 / 1024.0).unwrap(), true),
            Phase::UiDown
        );
        assert_eq!(
            ui_phase(contact_phase(&input, 8.0 / 1024.0).unwrap(), true),
            Phase::UiCancel
        );
    }
}

#[test]
fn floating_controls_own_presses_only_while_visible() {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.);
    let input = Input::default();
    input
        .surfaces
        .set([Some(egui::Rect::EVERYTHING), None, None]);
    for show in [true, true, false] {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            if show {
                for (order, x) in [(egui::Order::Middle, 100.), (egui::Order::Foreground, 400.)] {
                    egui::Area::new(egui::Id::new(order))
                        .order(order)
                        .fixed_pos(egui::pos2(x, 100.))
                        .show(ctx, |ui| {
                            ui.allocate_space(egui::vec2(100., 100.));
                        });
                }
            }
        });
        input.windows.replace(window_regions(&ctx));
        for x in [300., 900.] {
            let pos = egui::pos2(x, 300.);
            assert_eq!(over_window(&input, pos), show);
            assert_eq!(hit_surface(&input, pos), !show);
        }
        assert!(hit_surface(&input, egui::pos2(600., 300.)));
    }
}
