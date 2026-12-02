use serde::{Deserialize, Serialize};
use std::{io, io::Write, path::PathBuf};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::WindowsAndMessaging::IsZoomed,
};
#[cfg(windows)]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    monitor::MonitorHandle,
    window::Window,
};

pub const MIN_SIZE: LogicalSize<u32> = LogicalSize::new(520, 400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorkArea {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl WorkArea {
    fn of(monitor: &MonitorHandle) -> Self {
        let position = monitor.position();
        let size = monitor.size();
        Self {
            left: position.x,
            top: position.y,
            right: position.x.saturating_add(size.width as i32),
            bottom: position.y.saturating_add(size.height as i32),
        }
    }

    fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WindowPlacement {
    x: i32,
    y: i32,
    width: f64,
    height: f64,
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            x: 300,
            y: 65,
            width: 1261.0,
            height: 863.0,
        }
    }
}

impl WindowPlacement {
    pub fn load() -> Self {
        preferences_path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|placement| {
                placement.width.is_finite()
                    && placement.height.is_finite()
                    && placement.width > 0.0
                    && placement.height > 0.0
            })
            .unwrap_or_default()
    }

    pub fn save(self) -> io::Result<()> {
        let Some(path) = preferences_path() else {
            return Ok(());
        };
        let directory = path.parent().expect("preferences directory");
        std::fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(file.as_file_mut(), &self)?;
        file.as_file_mut().flush()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn capture(window: &Window) -> Option<Self> {
        if maximized(window)?
            || window.is_minimized() == Some(true)
            || window.fullscreen().is_some()
        {
            return None;
        }
        let position = window.outer_position().ok()?;
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        (size.width > 0.0 && size.height > 0.0).then_some(Self {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        })
    }

    pub fn initial_position(self) -> PhysicalPosition<i32> {
        if let Some(area) = self.work_area() {
            // Place the small hidden window on the target monitor before measuring its frame.
            PhysicalPosition::new(area.left, area.top)
        } else {
            PhysicalPosition::new(self.x, self.y)
        }
    }

    pub fn apply(self, window: &Window) {
        let scale = window.scale_factor();
        if let Some(area) = self.work_area().or_else(|| self.monitor_area(window)) {
            let inner = window.inner_size();
            let outer = window.outer_size();
            let frame = PhysicalSize::new(
                outer.width.saturating_sub(inner.width),
                outer.height.saturating_sub(inner.height),
            );
            let (position, size, minimum) = self.fit(area, scale, frame);
            window.set_min_inner_size(Some(minimum.to_logical::<f64>(scale)));
            let _ = window.request_inner_size(size);
            window.set_outer_position(position);
        } else {
            let _ = window.request_inner_size(LogicalSize::new(self.width, self.height));
        }
    }

    fn monitor_area(self, window: &Window) -> Option<WorkArea> {
        window
            .available_monitors()
            .map(|monitor| WorkArea::of(&monitor))
            .find(|area| area.contains(self.x, self.y))
            .or_else(|| {
                window
                    .primary_monitor()
                    .or_else(|| window.current_monitor())
                    .map(|monitor| WorkArea::of(&monitor))
            })
            .filter(|area| !area.is_empty())
    }

    #[cfg(not(windows))]
    fn work_area(self) -> Option<WorkArea> {
        None
    }

    #[cfg(windows)]
    fn work_area(self) -> Option<WorkArea> {
        let point = POINT {
            x: self.x,
            y: self.y,
        };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            return None;
        }
        let area = WorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        };
        (!area.is_empty()).then_some(area)
    }

    fn fit(
        self,
        area: WorkArea,
        scale: f64,
        frame: PhysicalSize<u32>,
    ) -> (PhysicalPosition<i32>, PhysicalSize<u32>, PhysicalSize<u32>) {
        let available = PhysicalSize::new(
            ((area.right - area.left) as u32)
                .saturating_sub(frame.width)
                .max(1),
            ((area.bottom - area.top) as u32)
                .saturating_sub(frame.height)
                .max(1),
        );
        let minimum = MIN_SIZE.to_physical::<u32>(scale);
        let minimum = PhysicalSize::new(
            minimum.width.min(available.width),
            minimum.height.min(available.height),
        );
        let requested = LogicalSize::new(self.width, self.height).to_physical::<u32>(scale);
        let size = PhysicalSize::new(
            requested.width.clamp(minimum.width, available.width),
            requested.height.clamp(minimum.height, available.height),
        );
        let position = PhysicalPosition::new(
            self.x.clamp(
                area.left,
                (area.right - (size.width + frame.width) as i32).max(area.left),
            ),
            self.y.clamp(
                area.top,
                (area.bottom - (size.height + frame.height) as i32).max(area.top),
            ),
        );
        (position, size, minimum)
    }
}

#[cfg(windows)]
fn maximized(window: &Window) -> Option<bool> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // Winit's requested maximize flag can lag a native title-bar action.
    Some(unsafe { IsZoomed(handle.hwnd.get() as _) } != 0)
}

#[cfg(not(windows))]
fn maximized(window: &Window) -> Option<bool> {
    Some(window.is_maximized())
}

#[cfg(windows)]
fn preferences_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Pigment Studio")
            .join("window.json")
    })
}

#[cfg(target_os = "macos")]
fn preferences_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library/Application Support/Pigment Studio")
            .join("window.json")
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn preferences_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|root| root.join("pigment-studio").join("window.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_launch_matches_the_captured_window_at_100_percent() {
        let area = WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        let (position, size, _) =
            WindowPlacement::default().fit(area, 1.0, PhysicalSize::new(16, 39));
        assert_eq!(position, PhysicalPosition::new(300, 65));
        assert_eq!(size, PhysicalSize::new(1261, 863));
    }

    #[test]
    fn restore_fits_a_smaller_work_area_after_a_display_change() {
        let saved = WindowPlacement {
            x: 2250,
            y: 200,
            ..WindowPlacement::default()
        };
        let area = WorkArea {
            left: -1280,
            top: 40,
            right: 0,
            bottom: 800,
        };
        let (position, size, _) = saved.fit(area, 1.5, PhysicalSize::new(24, 58));
        assert_eq!(position, PhysicalPosition::new(-1280, 40));
        assert_eq!(size, PhysicalSize::new(1256, 702));
    }
}
