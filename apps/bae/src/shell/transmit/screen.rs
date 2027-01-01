//! An output belongs to the physical monitor, not its index or desktop position.

use bae_ui::settings::VideoDevice;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowLevel};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Screen {
    pub device: VideoDevice,
    pos: PhysicalPosition<i32>,
    monitor: MonitorHandle,
    pub rate: Option<u32>,
    half: bool,
}

#[cfg(windows)]
fn describe(m: &MonitorHandle) -> Option<(String, String, [u32; 2])> {
    use windows::Win32::Graphics::Gdi::{
        DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
    use winit::platform::windows::MonitorHandleExtWindows as _;

    // winit's Windows size() and name() unwrap GetMonitorInfoW. A removed
    // monitor can disappear between enumeration and this call.
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut device = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: both out structures are sized. szDevice is NUL terminated on success.
    unsafe {
        GetMonitorInfoW(HMONITOR(m.hmonitor() as _), &mut info.monitorInfo)
            .ok()
            .ok()?;
        let _ = EnumDisplayDevicesW(
            windows_core::PCWSTR(info.szDevice.as_ptr()),
            0,
            &mut device,
            EDD_GET_DEVICE_INTERFACE_NAME,
        );
    }
    let text =
        |s: &[u16]| String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default());
    let mut id = text(&device.DeviceID);
    let mut name = text(&device.DeviceString);
    if id.is_empty() {
        id = text(&info.szDevice);
    }
    if name.is_empty() {
        name = text(&info.szDevice);
    }
    let r = info.monitorInfo.rcMonitor;
    Some((
        id,
        name,
        [(r.right - r.left) as u32, (r.bottom - r.top) as u32],
    ))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn describe(m: &MonitorHandle) -> Option<(String, String, [u32; 2])> {
    let name = m.name()?;
    Some((name.clone(), name, m.size().into()))
}

pub(super) fn list(window: &Window) -> Vec<Screen> {
    let Some(editor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    else {
        return Vec::new();
    };
    let mut screens = Vec::new();
    for (i, monitor) in window.available_monitors().enumerate() {
        #[cfg(target_os = "macos")]
        let Some((id, name, rate)) = super::super::mac_panels::video_display(&monitor) else {
            continue;
        };
        #[cfg(target_os = "macos")]
        let (size, rate): ([u32; 2], _) = (monitor.size().into(), Some(rate));
        #[cfg(not(target_os = "macos"))]
        let rate = monitor.refresh_rate_millihertz();
        #[cfg(not(target_os = "macos"))]
        let Some((id, name, size)) = describe(&monitor) else {
            continue;
        };
        if size.contains(&0) {
            continue;
        }
        let main = monitor == editor;
        let name = format!("{} {} · {name}", bae_ui::tr("Monitor"), i + 1);
        let device = VideoDevice {
            id,
            name,
            size,
            main,
        };
        screens.push(Screen {
            device,
            pos: monitor.position(),
            rate,
            monitor,
            half: false,
        });
    }
    // Real second window for single-screen acceptance runners. Never persist an
    // alias of a physical monitor in a test profile.
    if std::env::var_os("BAE_TEST_TRANSMIT_HALF").is_some_and(|s| s == "1")
        && let Some(mut screen) = screens.iter().find(|s| s.device.main).cloned()
    {
        let device = &mut screen.device;
        device.main = false;
        device.id = "test-half".into();
        device.size[0] /= 2;
        device.name = format!("{} ½", device.name);
        screen.pos.x += device.size[0] as i32;
        screen.half = true;
        screens.retain(|s| s.device.main);
        screens.push(screen);
    }
    screens
}

impl Screen {
    pub fn window(&self, event_loop: &ActiveEventLoop) -> anyhow::Result<Window> {
        let [w, h] = self.device.size;
        let attrs = Window::default_attributes()
            .with_title("")
            .with_visible(false)
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(self.pos)
            .with_inner_size(PhysicalSize::new(w, h));
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows as _;
            attrs.with_skip_taskbar(true)
        };
        let window = event_loop.create_window(attrs)?;
        #[cfg(target_os = "macos")]
        super::super::mac_panels::video_window(&window, &self.monitor, self.half)
            .ok_or_else(|| anyhow::anyhow!("display removed"))?;
        #[cfg(not(target_os = "macos"))]
        window.set_visible(true);
        #[cfg(windows)]
        {
            // Apply after the initial SW_SHOWNOACTIVATE. winit rewrites
            // extended styles on visibility changes.
            use windows::Win32::UI::WindowsAndMessaging::{
                GWL_EXSTYLE, GetWindowLongW, HWND_TOPMOST, SWP_NOACTIVATE, SetWindowLongW,
                SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            };
            let hwnd = super::super::dialogs::hwnd(&window)
                .ok_or_else(|| anyhow::anyhow!("missing video window handle"))?;
            // SAFETY: setting styles on our own HWND on the window thread.
            unsafe {
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                SetWindowLongW(
                    hwnd,
                    GWL_EXSTYLE,
                    (style | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as i32,
                );
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    self.pos.x,
                    self.pos.y,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE,
                )?;
            }
        }
        Ok(window)
    }

    pub fn under_pointer(&self, window: &Window) -> bool {
        let Some(pointer) = super::super::floating::os_pointer(window, 1.0) else {
            return false;
        };
        let p = pointer.pos * window.scale_factor() as f32;
        let [w, h] = self.device.size;
        let x = p.x - self.pos.x as f32;
        let y = p.y - self.pos.y as f32;
        x >= 0.0 && y >= 0.0 && x < w as f32 && y < h as f32
    }
}
