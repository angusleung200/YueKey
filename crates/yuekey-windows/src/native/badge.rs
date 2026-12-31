//! A click-through, nonactivating physical-pixel indicator beside the caret.
use super::wide;
use crate::state::{Rect, RequestState, Target, indicator_position};
use anyhow::{Result, ensure};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
struct DrawState {
    finishing: bool,
    level: f64,
    scale: f64,
}
pub struct Badge {
    hwnd: usize,
    draw: Box<DrawState>,
}
impl Badge {
    pub fn new() -> Result<Self> {
        unsafe {
            let class = wide("YueKey.DictationBadge");
            let instance = GetModuleHandleW(std::ptr::null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(procedure);
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_LAYERED,
                class.as_ptr(),
                wide("粵鍵 · Listening").as_ptr(),
                WS_POPUP,
                0,
                0,
                64,
                24,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            ensure!(
                !hwnd.is_null(),
                "Could not create dictation badge: {}",
                std::io::Error::last_os_error()
            );
            let mut draw = Box::new(DrawState {
                finishing: false,
                level: 0.0,
                scale: 1.0,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *draw as *mut DrawState) as isize);
            SetLayeredWindowAttributes(hwnd, 0x030201, 255, LWA_COLORKEY);
            Ok(Self {
                hwnd: hwnd as usize,
                draw,
            })
        }
    }
    pub fn hwnd(&self) -> HWND {
        self.hwnd as HWND
    }
    pub fn show(&mut self, target: Option<&Target>, state: RequestState, level: f64) {
        unsafe {
            let Some((target, anchor)) =
                target.and_then(|t| t.anchor.filter(|r| r.valid()).map(|a| (t, a)))
            else {
                self.hide();
                return;
            };
            let rect = RECT {
                left: anchor.x.round() as i32,
                top: anchor.y.round() as i32,
                right: (anchor.x + anchor.width).round() as i32,
                bottom: (anchor.y + anchor.height).round() as i32,
            };
            let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of_val(&info) as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                self.hide();
                return;
            }
            let scale = (GetDpiForWindow(target.window as HWND) as f64 / 96.0).max(1.0);
            let width = (64.0 * scale).round() as i32;
            let height = (24.0 * scale).round() as i32;
            let gap = (6.0 * scale).round();
            let area = Rect {
                x: info.rcWork.left as f64,
                y: info.rcWork.top as f64,
                width: (info.rcWork.right - info.rcWork.left) as f64,
                height: (info.rcWork.bottom - info.rcWork.top) as f64,
            };
            let (x, y) = indicator_position(anchor, area, width as f64, height as f64, gap);
            self.draw.finishing = state == RequestState::Finishing;
            self.draw.level = level.clamp(0.0, 1.0);
            self.draw.scale = scale;
            SetWindowTextW(
                self.hwnd(),
                wide(if self.draw.finishing {
                    "粵鍵 · 辨識 Recognizing"
                } else {
                    "粵鍵 · 收音 Listening"
                })
                .as_ptr(),
            );
            SetWindowPos(
                self.hwnd(),
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd(), std::ptr::null(), 1);
            UpdateWindow(self.hwnd());
        }
    }
    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.hwnd(), SW_HIDE);
        }
    }
    pub fn pump() {
        unsafe {
            let mut msg = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
impl Drop for Badge {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd(), GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd());
        }
    }
}
unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_NCHITTEST => HTTRANSPARENT as isize,
            WM_PAINT => {
                let mut paint = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const DrawState;
                if !data.is_null() {
                    draw(dc, &*data);
                }
                EndPaint(hwnd, &paint);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
unsafe fn draw(dc: HDC, state: &DrawState) {
    unsafe {
        let s = state.scale;
        let n = |v: f64| (v * s).round() as i32;
        let background = CreateSolidBrush(0x030201);
        let bounds = RECT {
            left: 0,
            top: 0,
            right: n(64.0),
            bottom: n(24.0),
        };
        FillRect(dc, &bounds, background);
        DeleteObject(background);
        let green = CreateSolidBrush(0x4aa316);
        let old_brush = SelectObject(dc, green);
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(dc, 0, 0, n(64.0), n(24.0), n(24.0), n(24.0));
        let pen = CreatePen(PS_SOLID, n(1.35).max(1), 0xffffff);
        SelectObject(dc, pen);
        let line = |x1: f64, y1: f64, x2: f64, y2: f64| {
            MoveToEx(dc, n(x1), n(y1), std::ptr::null_mut());
            LineTo(dc, n(x2), n(y2));
        };
        line(32.0, 0.0, 32.0, 24.0);
        let white = CreateSolidBrush(0xffffff);
        if state.finishing {
            SelectObject(dc, white);
            SelectObject(dc, GetStockObject(NULL_PEN));
            for i in 0..3 {
                let x = 9.0 + i as f64 * 5.5;
                Ellipse(dc, n(x), n(10.5), n(x + 3.0), n(13.5));
            }
        } else {
            SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
            RoundRect(dc, n(13.4), n(4.9), n(18.6), n(13.9), n(5.2), n(5.2));
            line(11.1, 10.9, 11.1, 13.0);
            line(11.1, 13.0, 12.0, 15.5);
            line(12.0, 15.5, 16.0, 16.9);
            line(16.0, 16.9, 20.0, 15.5);
            line(20.0, 15.5, 20.9, 13.0);
            line(20.9, 13.0, 20.9, 10.9);
            line(16.0, 16.9, 16.0, 19.1);
            line(13.4, 19.1, 18.6, 19.1);
            if state.level > 0.0 {
                line(16.0, 12.0, 16.0, 12.0 - state.level * 5.0);
            }
        }
        let font = CreateFontW(
            -n(12.0),
            0,
            0,
            0,
            700,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let old_font = SelectObject(dc, font);
        SetTextColor(dc, 0xffffff);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut textrect = RECT {
            left: n(32.0),
            top: 0,
            right: n(64.0),
            bottom: n(24.0),
        };
        let mut text = wide("粵");
        DrawTextW(
            dc,
            text.as_mut_ptr(),
            1,
            &mut textrect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, old_font);
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        DeleteObject(font);
        DeleteObject(pen);
        DeleteObject(green);
        DeleteObject(white);
    }
}
