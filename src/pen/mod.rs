#[cfg(not(windows))]
mod pointer;
#[cfg(windows)]
mod win32;

#[cfg(not(windows))]
pub use pointer::PenInput;
#[cfg(windows)]
pub use win32::PenInput;

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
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
