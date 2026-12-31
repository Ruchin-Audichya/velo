//! Snow on the Windows taskbar, for as long as a flurry in the window lasts.
//!
//! A window of its own over the taskbar and a finger's width above it. No
//! click, no key and no focus ever reaches it: Windows hands all of them to
//! what is underneath. It is a picture handed over some twenty-five times a
//! second and it is gone, thread and all, when the last flake has melted.
//!
//! It stays away when something fills the screen or a presentation runs, in
//! battery saver, over a remote connection, when Windows is told to show no
//! animations, and when the taskbar is hidden or not at the bottom.

/// Whether the computer is told to save its battery.
pub fn saving_power() -> bool {
    #[cfg(windows)]
    return imp::saving_power();
    #[cfg(not(windows))]
    false
}

pub fn fall() {
    #[cfg(windows)]
    imp::fall();
}

pub fn stop() {
    #[cfg(windows)]
    imp::stop();
}

#[cfg(windows)]
mod imp {
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
        GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromWindow, SelectObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Shell::{
        QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
        GetSystemMetrics, GetWindowRect, HWND_TOPMOST, IsWindowVisible, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassW, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION,
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE,
        SetWindowPos, ShowWindow, SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };
    use windows_sys::w;

    use crate::winter::unit;

    /// The last flake lands, and what lies there has melted.
    const LANDED: f32 = 17.;
    const MELTED: f32 = 21.;
    const FRAME: Duration = Duration::from_millis(40);

    /// The flurry that is wanted. Any other one ends at its next frame.
    static WANTED: AtomicU32 = AtomicU32::new(0);

    pub(super) fn fall() {
        // The tests' windows are not on anybody's desktop.
        if cfg!(test) && std::env::var_os("VELO_REVIEW_SNOW").is_none() {
            return;
        }
        let number = WANTED.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let thread = std::thread::Builder::new()
            .name("taskbar-snow".into())
            .spawn(move || run(number));
        if let Err(error) = thread {
            log::debug!("no snow on the taskbar: {error}");
        }
    }

    pub(super) fn stop() {
        WANTED.fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn saving_power() -> bool {
        let mut status = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut status) != 0 && status.SystemStatusFlag == 1 }
    }

    /// Whether this is a moment to draw on somebody's desktop.
    fn welcome() -> bool {
        let mut animations: i32 = 1;
        let mut state = 0;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&raw mut animations).cast(),
                0,
            );
            let known = SHQueryUserNotificationState(&mut state) == 0;
            animations != 0
                && GetSystemMetrics(SM_REMOTESESSION) == 0
                && !(known
                    && [
                        QUNS_BUSY,
                        QUNS_RUNNING_D3D_FULL_SCREEN,
                        QUNS_PRESENTATION_MODE,
                    ]
                    .contains(&state))
        }
    }

    /// The main taskbar, when it is on the screen and at its foot.
    fn taskbar() -> Option<(RECT, f32)> {
        unsafe {
            let bar = FindWindowW(w!("Shell_TrayWnd"), null());
            let mut rect = RECT::default();
            if bar.is_null() || IsWindowVisible(bar) == 0 || GetWindowRect(bar, &mut rect) == 0 {
                return None;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY), &mut info) == 0 {
                return None;
            }
            let screen = info.rcMonitor;
            let (wide, high) = (rect.right - rect.left, rect.bottom - rect.top);
            // At a side, at the top, or slid out of sight.
            let there = high > 0
                && wide > high * 4
                && rect.top > (screen.top + screen.bottom) / 2
                && screen.bottom - rect.top >= high * 3 / 4;
            there.then(|| (rect, GetDpiForWindow(bar).max(96) as f32 / 96.))
        }
    }

    fn light_taskbar() -> bool {
        let (mut value, mut size) = (0u32, 4u32);
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut value).cast(),
                &mut size,
            ) == 0
                && value == 1
        }
    }

    /// The window and the picture in it. Both go when this does.
    struct Sheet {
        hwnd: HWND,
        dc: HDC,
        bitmap: HBITMAP,
        before: HGDIOBJ,
        bits: *mut u32,
        width: i32,
        height: i32,
        at: POINT,
    }

    impl Sheet {
        fn new(at: POINT, width: i32, height: i32) -> Option<Self> {
            unsafe {
                let instance = GetModuleHandleW(null());
                let class = WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: instance,
                    lpszClassName: w!("VeloTaskbarSnow"),
                    ..std::mem::zeroed()
                };
                // It is there already from the second flurry on.
                RegisterClassW(&class);
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    w!("VeloTaskbarSnow"),
                    null(),
                    WS_POPUP,
                    at.x,
                    at.y,
                    width,
                    height,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if hwnd.is_null() {
                    return None;
                }
                let dc = CreateCompatibleDC(null_mut());
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width,
                        // Rows from the top.
                        biHeight: -height,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    },
                    ..std::mem::zeroed()
                };
                let mut bits = null_mut();
                let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if bitmap.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    DestroyWindow(hwnd);
                    return None;
                }
                let before = SelectObject(dc, bitmap);
                Some(Self {
                    hwnd,
                    dc,
                    bitmap,
                    before,
                    bits: bits.cast(),
                    width,
                    height,
                    at,
                })
            }
        }

        fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: the section is `width * height` pixels of four bytes, is
            // zeroed by Windows, and lives until `drop`. GDI is done with it
            // after the flush.
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
            }
        }

        fn show(&self) -> bool {
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let from = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            unsafe {
                UpdateLayeredWindow(
                    self.hwnd,
                    null_mut(),
                    &self.at,
                    &size,
                    self.dc,
                    &from,
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0
            }
        }
    }

    impl Drop for Sheet {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.before);
                DeleteObject(self.bitmap);
                DeleteDC(self.dc);
                DestroyWindow(self.hwnd);
            }
        }
    }

    fn run(number: u32) {
        let Some((bar, scale)) = taskbar().filter(|_| welcome()) else {
            return;
        };
        let above = (34. * scale) as i32;
        let (width, height) = (bar.right - bar.left, bar.bottom - bar.top + above);
        let at = POINT {
            x: bar.left,
            y: bar.top - above,
        };
        let Some(mut sheet) = Sheet::new(at, width, height) else {
            return;
        };
        let ink = if light_taskbar() {
            [104., 146., 196.]
        } else {
            [240., 247., 255.]
        };
        let start = wacore::time::Instant::now();
        let mut frame = 0u32;
        while WANTED.load(Ordering::Acquire) == number {
            let t = start.elapsed().as_secs_f32();
            if t >= MELTED {
                break;
            }
            // Twice a second: is it still winter, has the taskbar moved, or does something fill
            // the screen? And above the taskbar again, which comes forward
            // when it is clicked.
            if frame.is_multiple_of(12) {
                let still = taskbar().is_some_and(|(now, _)| {
                    (now.left, now.top, now.right, now.bottom)
                        == (bar.left, bar.top, bar.right, bar.bottom)
                });
                if !still || !welcome() || !crate::winter::season() {
                    break;
                }
                unsafe {
                    SetWindowPos(
                        sheet.hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING,
                    );
                }
            }
            let mut picture = Picture {
                pixels: sheet.pixels(),
                width,
                height,
                ink,
            };
            picture.draw(t, above as f32, scale);
            if !sheet.show() {
                break;
            }
            unsafe {
                if frame == 0 {
                    ShowWindow(sheet.hwnd, SW_SHOWNOACTIVATE);
                }
                let mut message = MSG::default();
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            frame += 1;
            std::thread::sleep(FRAME);
        }
    }

    struct Picture<'a> {
        pixels: &'a mut [u32],
        width: i32,
        height: i32,
        ink: [f32; 3],
    }

    impl Picture<'_> {
        /// Lay the ink over a pixel, `a` strong. The colours are multiplied by
        /// their alpha already, as Windows wants them.
        fn dot(&mut self, x: i32, y: i32, a: f32) {
            if x < 0 || y < 0 || x >= self.width || y >= self.height || a <= 0. {
                return;
            }
            let pixel = &mut self.pixels[(y * self.width + x) as usize];
            let old = pixel.to_le_bytes().map(f32::from);
            let over = |new: f32, old: f32| (new * a + old * (1. - a) + 0.5) as u8;
            *pixel = u32::from_le_bytes([
                over(self.ink[2], old[0]),
                over(self.ink[1], old[1]),
                over(self.ink[0], old[2]),
                over(255., old[3]),
            ]);
        }

        fn disc(&mut self, x: f32, y: f32, radius: f32, alpha: f32) {
            let reach = radius + 1.;
            for row in (y - reach).floor() as i32..=(y + reach).ceil() as i32 {
                for column in (x - reach).floor() as i32..=(x + reach).ceil() as i32 {
                    let far = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                    self.dot(column, row, (radius + 0.5 - far).clamp(0., 1.) * alpha);
                }
            }
        }

        /// The taskbar's upper edge is `edge` pixels down.
        fn draw(&mut self, t: f32, edge: f32, scale: f32) {
            self.pixels.fill(0);
            let melting = ((MELTED - t) / (MELTED - LANDED)).clamp(0., 1.);
            // What lies on the edge, a little higher here and there.
            let lying = (t / LANDED).min(1.) * melting;
            for x in 0..self.width {
                let at = x as f32 / scale;
                let wave = (at / 61.).sin() * 0.3 + (at / 23. + 1.).sin() * 0.18;
                let top = edge - lying * (3.4 + 2.4 * wave) * scale;
                for y in top.floor() as i32..edge as i32 {
                    self.dot(x, y, (y as f32 + 1. - top).clamp(0., 1.) * 0.9 * melting);
                }
            }
            let count = (self.width as f32 / scale / 20.) as u32;
            for i in 0..count {
                let of = |what: u32| unit(i * 8 + what + 1000);
                let near = of(0);
                let life = 4.6 - 1.8 * near;
                let way = (t - of(1) * (LANDED - life)) / life;
                if !(0. ..1.).contains(&way) {
                    continue;
                }
                // Two of three come to rest on the edge, the others fall past.
                let foot = if i % 3 == 0 { self.height as f32 } else { edge };
                let sway = (t * (0.8 + of(3)) + of(4) * 6.).sin() * 5. * scale;
                self.disc(
                    of(2) * self.width as f32 + sway,
                    way * foot,
                    (0.9 + 1.2 * near) * scale,
                    (0.5 + 0.4 * near) * (way * 8.).min(1.) * ((1. - way) * 10.).min(1.),
                );
            }
        }
    }
}
