//! Hooks never retain key text. A fresh, unchanged UIA identity gates each insertion.
use crate::state::{Rect, Target, editable, snapshot_valid};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::{Com::*, Ole::*, Variant::*},
        UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern2,
            UIA_ControlTypePropertyId, UIA_HasKeyboardFocusPropertyId, UIA_IsEnabledPropertyId,
            UIA_IsPasswordPropertyId, UIA_PROPERTY_ID, UIA_TextPattern2Id,
        },
    },
    core::Interface,
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub struct KeyEvent {
    pub key: u32,
    pub down: bool,
    pub at: Instant,
}
struct HookContext {
    events: Sender<KeyEvent>,
    activity: Arc<AtomicU64>,
}
thread_local! {static CONTEXT:RefCell<Option<HookContext>>=const{RefCell::new(None)};}
unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        unsafe {
            let event = &*(data as *const KBDLLHOOKSTRUCT);
            if event.flags & LLKHF_INJECTED == 0 {
                let down = message as u32 == WM_KEYDOWN || message as u32 == WM_SYSKEYDOWN;
                CONTEXT.with(|c| {
                    if let Some(c) = c.borrow().as_ref() {
                        if down && !matches!(event.vkCode, 0xA2 | 0xA3) {
                            c.activity.fetch_add(1, Ordering::SeqCst);
                        }
                        let key = if matches!(event.vkCode, 0xA2 | 0xA3) {
                            event.vkCode
                        } else {
                            0
                        };
                        let _ = c.events.send(KeyEvent {
                            key,
                            down,
                            at: Instant::now(),
                        });
                    }
                });
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, message, data) }
}
unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 && message as u32 != WM_MOUSEMOVE {
        activity();
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, message, data) }
}
fn activity() {
    CONTEXT.with(|c| {
        if let Some(c) = c.borrow().as_ref() {
            c.activity.fetch_add(1, Ordering::SeqCst);
        }
    });
}
unsafe extern "system" fn focus(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    activity();
}
struct Hooks {
    keys: HHOOK,
    mouse: HHOOK,
    foreground: HWINEVENTHOOK,
    focus: HWINEVENTHOOK,
}
impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            if !self.keys.is_null() {
                UnhookWindowsHookEx(self.keys);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            if !self.foreground.is_null() {
                UnhookWinEvent(self.foreground);
            }
            if !self.focus.is_null() {
                UnhookWinEvent(self.focus);
            }
        }
    }
}
#[derive(Clone)]
struct Snapshot {
    target: Option<Target>,
    checked: Instant,
}
pub struct WindowsInput {
    pub events: Receiver<KeyEvent>,
    activity: Arc<AtomicU64>,
    snapshot: Arc<Mutex<Snapshot>>,
    stopping: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    threads: Vec<JoinHandle<()>>,
}
impl WindowsInput {
    pub fn new() -> Result<Self> {
        let (events_tx, events) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let activity = Arc::new(AtomicU64::new(0));
        let stopping = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let snapshot = Arc::new(Mutex::new(Snapshot {
            target: None,
            checked: Instant::now(),
        }));
        let mut this = Self {
            events,
            activity: activity.clone(),
            snapshot: snapshot.clone(),
            stopping: stopping.clone(),
            error: error.clone(),
            threads: Vec::new(),
        };
        let stop = stopping.clone();
        let failed = error.clone();
        let counter = activity.clone();
        let ready_hook = ready_tx.clone();
        this.threads
            .push(
                thread::Builder::new()
                    .name("windows-hooks".into())
                    .spawn(move || {
                        CONTEXT.with(|c| {
                            *c.borrow_mut() = Some(HookContext {
                                events: events_tx,
                                activity: counter,
                            })
                        });
                        let result = (|| -> Result<()> {
                            unsafe {
                                let module = GetModuleHandleW(std::ptr::null());
                                let hooks = Hooks {
                                    keys: SetWindowsHookExW(
                                        WH_KEYBOARD_LL,
                                        Some(keyboard),
                                        module,
                                        0,
                                    ),
                                    mouse: SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0),
                                    foreground: SetWinEventHook(
                                        EVENT_SYSTEM_FOREGROUND,
                                        EVENT_SYSTEM_FOREGROUND,
                                        std::ptr::null_mut(),
                                        Some(focus),
                                        0,
                                        0,
                                        WINEVENT_OUTOFCONTEXT,
                                    ),
                                    focus: SetWinEventHook(
                                        EVENT_OBJECT_FOCUS,
                                        EVENT_OBJECT_FOCUS,
                                        std::ptr::null_mut(),
                                        Some(focus),
                                        0,
                                        0,
                                        WINEVENT_OUTOFCONTEXT,
                                    ),
                                };
                                ensure!(
                                    !hooks.keys.is_null()
                                        && !hooks.mouse.is_null()
                                        && !hooks.foreground.is_null()
                                        && !hooks.focus.is_null(),
                                    "Windows keyboard listener could not start: {}",
                                    std::io::Error::last_os_error()
                                );
                                let _ = ready_hook.send(Ok(()));
                                while !stop.load(Ordering::SeqCst) {
                                    let mut message = std::mem::zeroed();
                                    while PeekMessageW(
                                        &mut message,
                                        std::ptr::null_mut(),
                                        0,
                                        0,
                                        PM_REMOVE,
                                    ) != 0
                                    {
                                        TranslateMessage(&message);
                                        DispatchMessageW(&message);
                                    }
                                    thread::sleep(Duration::from_millis(3));
                                }
                                Ok(())
                            }
                        })();
                        if let Err(e) = result {
                            let text = e.to_string();
                            *failed.lock().unwrap() = Some(text.clone());
                            let _ = ready_hook.send(Err(text));
                        }
                        CONTEXT.with(|c| *c.borrow_mut() = None);
                    })?,
            );
        ready
            .recv_timeout(Duration::from_secs(5))
            .context("Windows keyboard listener did not start")?
            .map_err(anyhow::Error::msg)?;
        let stop = stopping.clone();
        let failed = error.clone();
        this.threads.push(
            thread::Builder::new()
                .name("windows-accessibility".into())
                .spawn(move || {
                    let result = (|| -> Result<()> {
                        unsafe {
                            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                            struct Apartment;
                            impl Drop for Apartment {
                                fn drop(&mut self) {
                                    unsafe {
                                        CoUninitialize();
                                    }
                                }
                            }
                            let _apartment = Apartment;
                            let automation: IUIAutomation =
                                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                            let _ = ready_tx.send(Ok(()));
                            while !stop.load(Ordering::SeqCst) {
                                let target = read_target(&automation, &activity).ok().flatten();
                                *snapshot.lock().unwrap() = Snapshot {
                                    target,
                                    checked: Instant::now(),
                                };
                                for _ in 0..5 {
                                    if stop.load(Ordering::SeqCst) {
                                        break;
                                    }
                                    thread::sleep(Duration::from_millis(10));
                                }
                            }
                            Ok(())
                        }
                    })();
                    if let Err(e) = result {
                        let text = e.to_string();
                        *failed.lock().unwrap() = Some(text.clone());
                        let _ = ready_tx.send(Err(text));
                    }
                })?,
        );
        ready
            .recv_timeout(Duration::from_secs(10))
            .context("Windows accessibility service did not start")?
            .map_err(anyhow::Error::msg)?;
        Ok(this)
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok()?.clone()
    }
    pub fn target(&self) -> Option<Target> {
        if self.error().is_some() {
            return None;
        }
        let snapshot = self.snapshot.lock().ok()?.clone();
        let target = snapshot.target?;
        snapshot_valid(
            &target,
            snapshot.checked.elapsed(),
            self.activity.load(Ordering::SeqCst),
            unsafe { GetForegroundWindow() } as usize,
        )
        .then_some(target)
    }
    pub fn modifiers_down(&self) -> bool {
        unsafe {
            [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|k| GetAsyncKeyState(*k as i32) as u16 & 0x8000 != 0)
        }
    }
    pub fn insert(&self, text: &str, target: &Target) -> bool {
        if text.is_empty() || self.modifiers_down() || self.target().as_ref() != Some(target) {
            return false;
        }
        let inputs = text
            .encode_utf16()
            .flat_map(|unit| {
                [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|flags| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: 0,
                            wScan: unit,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                })
            })
            .collect::<Vec<_>>();
        let Ok(count) = u32::try_from(inputs.len()) else {
            return false;
        };
        unsafe { SendInput(count, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) == count }
    }
}
impl Drop for WindowsInput {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // UIA providers may hang; never block window shutdown waiting for one.
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.threads.iter().any(|t| !t.is_finished()) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        for t in self.threads.drain(..) {
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}
unsafe fn array<T: Default + Copy>(raw: *mut SAFEARRAY, max: usize) -> Result<Vec<T>> {
    unsafe {
        ensure!(!raw.is_null(), "Missing accessibility array");
        struct Array(*mut SAFEARRAY);
        impl Drop for Array {
            fn drop(&mut self) {
                unsafe {
                    let _ = SafeArrayDestroy(self.0);
                }
            }
        }
        let _array = Array(raw);
        ensure!(
            SafeArrayGetDim(raw) == 1
                && SafeArrayGetElemsize(raw) as usize == std::mem::size_of::<T>(),
            "Invalid accessibility array"
        );
        let lo = SafeArrayGetLBound(raw, 1)?;
        let hi = SafeArrayGetUBound(raw, 1)?;
        ensure!(
            hi as i64 >= lo as i64 - 1 && (hi as i64 - lo as i64 + 1) as usize <= max,
            "Oversized accessibility array"
        );
        let mut result = Vec::new();
        for n in lo..=hi {
            let mut value = T::default();
            SafeArrayGetElement(raw, &n, (&mut value as *mut T).cast())?;
            result.push(value);
        }
        Ok(result)
    }
}
unsafe fn read_target(automation: &IUIAutomation, activity: &AtomicU64) -> Result<Option<Target>> {
    unsafe {
        let generation = activity.load(Ordering::SeqCst);
        let window = GetForegroundWindow();
        if window.is_null() {
            return Ok(None);
        }
        let element = automation.GetFocusedElement()?;
        if !editable(
            property_int(&element, UIA_ControlTypePropertyId),
            property_bool(&element, UIA_IsPasswordPropertyId),
            property_bool(&element, UIA_HasKeyboardFocusPropertyId),
            property_bool(&element, UIA_IsEnabledPropertyId),
        ) {
            return Ok(None);
        }
        let process = element.CurrentProcessId()?;
        if process <= 0 {
            return Ok(None);
        }
        let runtime_id = array::<i32>(element.GetRuntimeId()?, 4096)?;
        if runtime_id.is_empty() {
            return Ok(None);
        }
        let anchor = read_anchor(&element, window);
        if generation != activity.load(Ordering::SeqCst) {
            return Ok(None);
        }
        Ok(Some(Target {
            window: window as usize,
            process: process as u32,
            runtime_id,
            activity: generation,
            anchor,
        }))
    }
}
unsafe fn read_anchor(element: &IUIAutomationElement, window: HWND) -> Option<Rect> {
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        let thread = GetWindowThreadProcessId(window, std::ptr::null_mut());
        if GetGUIThreadInfo(thread, &mut info) != 0
            && !info.hwndCaret.is_null()
            && GetAncestor(info.hwndCaret, GA_ROOT) == window
        {
            let mut point = POINT {
                x: info.rcCaret.left,
                y: info.rcCaret.top,
            };
            if windows_sys::Win32::Graphics::Gdi::ClientToScreen(info.hwndCaret, &mut point) != 0 {
                let rect = Rect {
                    x: point.x as f64,
                    y: point.y as f64,
                    width: (info.rcCaret.right - info.rcCaret.left) as f64,
                    height: (info.rcCaret.bottom - info.rcCaret.top) as f64,
                };
                if rect.valid() {
                    return Some(rect);
                }
            }
        }
        if let Ok(pattern) = element
            .GetCurrentPattern(UIA_TextPattern2Id)
            .and_then(|p| p.cast::<IUIAutomationTextPattern2>())
        {
            let mut active = windows::core::BOOL::default();
            if let Ok(caret) = pattern.GetCaretRange(&mut active) {
                if active.as_bool() {
                    if let Ok(values) = caret.GetBoundingRectangles().and_then(|a| {
                        array::<f64>(a, 65536).map_err(|_| {
                            windows::core::Error::from_hresult(windows::core::HRESULT(
                                0x80004005u32 as i32,
                            ))
                        })
                    }) {
                        if values.len() >= 4 {
                            let rect = Rect {
                                x: values[0],
                                y: values[1],
                                width: values[2],
                                height: values[3],
                            };
                            if rect.valid() {
                                return Some(rect);
                            }
                        }
                    }
                }
            }
        }
        if let Ok(bounds) = element.CurrentBoundingRectangle() {
            let rect = Rect {
                x: bounds.left as f64,
                y: bounds.top as f64,
                width: (bounds.right - bounds.left) as f64,
                height: (bounds.bottom - bounds.top) as f64,
            };
            if rect.valid() {
                return Some(rect);
            }
        }
        let mut bounds = std::mem::zeroed();
        if GetWindowRect(window, &mut bounds) != 0 {
            Some(Rect {
                x: (bounds.left + 16) as f64,
                y: (bounds.bottom - 64) as f64,
                width: 0.0,
                height: 1.0,
            })
        } else {
            None
        }
    }
}

unsafe fn property_int(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<i32> {
    unsafe {
        let mut value = element.GetCurrentPropertyValueEx(id, true).ok()?;
        let data = &value.Anonymous.Anonymous;
        let result = (data.vt == VT_I4).then(|| data.Anonymous.lVal);
        let _ = VariantClear(&mut value);
        result
    }
}
unsafe fn property_bool(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<bool> {
    unsafe {
        let mut value = element.GetCurrentPropertyValueEx(id, true).ok()?;
        let data = &value.Anonymous.Anonymous;
        let result = if data.vt == VT_BOOL {
            match data.Anonymous.boolVal.0 {
                0 => Some(false),
                -1 => Some(true),
                _ => None,
            }
        } else {
            None
        };
        let _ = VariantClear(&mut value);
        result
    }
}
