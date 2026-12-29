//! Windows memory budgets are sampled between jobs. DXGI usage is process-local.
use windows::Win32::Graphics::Dxgi::*;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

pub fn free_ram() -> Option<u64> {
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullAvailPhys.min(m.ullAvailPageFile)) }
}

pub fn painting() -> bool {
    let mut title = [0u16; 512];
    let len = unsafe {
        GetWindowTextW(
            GetForegroundWindow(),
            title.as_mut_ptr(),
            title.len() as i32,
        )
    };
    let title = String::from_utf16_lossy(&title[..len.max(0) as usize]);
    title == "Pigment Studio" || title.ends_with(" — Pigment Studio")
}

pub fn video(info: &wgpu::AdapterInfo) -> Option<(u64, u64)> {
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory1().ok()?;
        for index in 0..32 {
            let adapter: IDXGIAdapter3 = factory
                .EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
                .ok()?;
            let desc = adapter.GetDesc1().ok()?;
            if desc.VendorId == info.vendor && desc.DeviceId == info.device {
                let mut stats = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                adapter
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut stats)
                    .ok()?;
                return (stats.Budget > 0).then_some((stats.Budget, stats.CurrentUsage));
            }
        }
        None
    }
}
