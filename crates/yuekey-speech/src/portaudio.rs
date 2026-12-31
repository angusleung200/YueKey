use anyhow::Result;
#[cfg(windows)]
use anyhow::{Context, ensure};

#[cfg(not(windows))]
pub fn microphones() -> Result<Vec<(String, String)>> {
    Ok(vec![("default".into(), "系統預設 · System default".into())])
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::{MAX_SECONDS, RATE, WINDOW, load_library};
    use libloading::Library;
    use std::{
        ffi::{CStr, c_char, c_int, c_ulong, c_void},
        ptr,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };
    #[repr(C)]
    struct Device {
        version: c_int,
        name: *const c_char,
        host: c_int,
        inputs: c_int,
        outputs: c_int,
        low_in: f64,
        low_out: f64,
        high_in: f64,
        high_out: f64,
        rate: f64,
    }
    #[repr(C)]
    struct Host {
        version: c_int,
        kind: c_int,
        name: *const c_char,
        count: c_int,
        default_in: c_int,
        default_out: c_int,
    }
    #[repr(C)]
    struct Parameters {
        device: c_int,
        channels: c_int,
        format: c_ulong,
        latency: f64,
        info: *mut c_void,
    }
    // PaWasapiStreamInfo v1 from pa_win_wasapi.h. DWORD/unsigned long is
    // 32-bit on every Windows architecture, including ARM64.
    #[repr(C)]
    struct Wasapi {
        size: c_ulong,
        host: c_int,
        version: c_ulong,
        flags: c_ulong,
        mask: c_ulong,
        out: *mut c_void,
        input: *mut c_void,
        priority: c_int,
        category: c_int,
        option: c_int,
    }
    struct Api {
        init: unsafe extern "C" fn() -> c_int,
        terminate: unsafe extern "C" fn() -> c_int,
        count: unsafe extern "C" fn() -> c_int,
        device: unsafe extern "C" fn(c_int) -> *const Device,
        host: unsafe extern "C" fn(c_int) -> *const Host,
        default: unsafe extern "C" fn() -> c_int,
        error: unsafe extern "C" fn(c_int) -> *const c_char,
        open: unsafe extern "C" fn(
            *mut *mut c_void,
            *const Parameters,
            *const c_void,
            f64,
            c_ulong,
            c_ulong,
            *const c_void,
            *mut c_void,
        ) -> c_int,
        start: unsafe extern "C" fn(*mut c_void) -> c_int,
        abort: unsafe extern "C" fn(*mut c_void) -> c_int,
        close: unsafe extern "C" fn(*mut c_void) -> c_int,
        available: unsafe extern "C" fn(*mut c_void) -> std::ffi::c_long,
        read: unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_int,
        _lib: Library,
    }
    impl Api {
        fn load() -> Result<Self> {
            let lib = load_library("portaudio.dll")?;
            macro_rules! f {
                ($name:literal) => {
                    unsafe { *lib.get(concat!($name, "\0").as_bytes())? }
                };
            }
            let api = Self {
                init: f!("Pa_Initialize"),
                terminate: f!("Pa_Terminate"),
                count: f!("Pa_GetDeviceCount"),
                device: f!("Pa_GetDeviceInfo"),
                host: f!("Pa_GetHostApiInfo"),
                default: f!("Pa_GetDefaultInputDevice"),
                error: f!("Pa_GetErrorText"),
                open: f!("Pa_OpenStream"),
                start: f!("Pa_StartStream"),
                abort: f!("Pa_AbortStream"),
                close: f!("Pa_CloseStream"),
                available: f!("Pa_GetStreamReadAvailable"),
                read: f!("Pa_ReadStream"),
                _lib: lib,
            };
            api.check(unsafe { (api.init)() })?;
            Ok(api)
        }
        fn check(&self, code: c_int) -> Result<()> {
            if code < 0 {
                let message = unsafe { CStr::from_ptr((self.error)(code)) }.to_string_lossy();
                anyhow::bail!("PortAudio: {message}. Check Windows microphone access.");
            }
            Ok(())
        }
        fn devices(&self) -> Result<Vec<(c_int, String, String)>> {
            let count = unsafe { (self.count)() };
            self.check(count)?;
            let mut result = Vec::new();
            for index in 0..count {
                unsafe {
                    let d = (self.device)(index);
                    if d.is_null() || (*d).inputs == 0 {
                        continue;
                    }
                    let h = (self.host)((*d).host);
                    if h.is_null() {
                        continue;
                    }
                    result.push((
                        index,
                        CStr::from_ptr((*h).name).to_string_lossy().into_owned(),
                        CStr::from_ptr((*d).name).to_string_lossy().into_owned(),
                    ));
                }
            }
            Ok(result)
        }
    }
    impl Drop for Api {
        fn drop(&mut self) {
            unsafe {
                (self.terminate)();
            }
        }
    }
    pub fn microphones() -> Result<Vec<(String, String)>> {
        let api = Api::load()?;
        let mut result = vec![("default".into(), "系統預設 · System default".into())];
        for (_, host, name) in api.devices()? {
            let value = serde_json::to_string(&[&host, &name])?;
            if !result.iter().any(|(v, _)| v == &value) {
                result.push((value, format!("{name} · {host}")));
            }
        }
        Ok(result)
    }
    pub(crate) struct Capture {
        api: Api,
        stream: *mut c_void,
    }
    impl Capture {
        pub(crate) fn new(value: &str) -> Result<Self> {
            let api = Api::load()?;
            let device = if value == "default" {
                unsafe { (api.default)() }
            } else if value.bytes().all(|c| c.is_ascii_digit()) {
                value.parse::<i32>()?
            } else {
                let [host, name]: [String; 2] = serde_json::from_str(value)
                    .context("Choose a microphone again in YueKey settings")?;
                let found: Vec<_> = api
                    .devices()?
                    .into_iter()
                    .filter(|(_, h, n)| h == &host && n == &name)
                    .collect();
                ensure!(
                    found.len() == 1,
                    "The selected microphone is missing or ambiguous. Choose it again in YueKey settings."
                );
                found[0].0
            };
            let info = unsafe { (api.device)(device) };
            ensure!(!info.is_null(), "No input microphone is available");
            let host = unsafe { (api.host)((*info).host) };
            ensure!(!host.is_null(), "Microphone host unavailable");
            let mut wasapi = Wasapi {
                size: std::mem::size_of::<Wasapi>() as c_ulong,
                host: 13,
                version: 1,
                flags: 1 << 6,
                mask: 0,
                out: ptr::null_mut(),
                input: ptr::null_mut(),
                priority: 0,
                category: 0,
                option: 0,
            };
            let params = Parameters {
                device,
                channels: 1,
                format: 8,
                latency: unsafe { (*info).high_in },
                info: if unsafe { (*host).kind } == 13 {
                    (&mut wasapi as *mut Wasapi).cast()
                } else {
                    ptr::null_mut()
                },
            };
            let mut stream = ptr::null_mut();
            api.check(unsafe {
                (api.open)(
                    &mut stream,
                    &params,
                    ptr::null(),
                    RATE as f64,
                    WINDOW as c_ulong,
                    0,
                    ptr::null(),
                    ptr::null_mut(),
                )
            })?;
            let capture = Self { api, stream };
            capture.api.check(unsafe { (capture.api.start)(stream) })?;
            Ok(capture)
        }
        pub(crate) fn read(
            &mut self,
            stopped: &Arc<AtomicBool>,
            started: Instant,
            output: &mut [u8; WINDOW * 2],
        ) -> Result<usize> {
            loop {
                if started.elapsed() >= Duration::from_secs(MAX_SECONDS as u64) {
                    stopped.store(true, Ordering::Release);
                }
                if stopped.load(Ordering::Acquire) {
                    return Ok(0);
                }
                let available = unsafe { (self.api.available)(self.stream) };
                self.api.check(available as i32)?;
                if available >= WINDOW as _ {
                    self.api.check(unsafe {
                        (self.api.read)(self.stream, output.as_mut_ptr().cast(), WINDOW as c_ulong)
                    })?;
                    return Ok(output.len());
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    impl Drop for Capture {
        fn drop(&mut self) {
            unsafe {
                (self.api.abort)(self.stream);
                (self.api.close)(self.stream);
            }
        }
    }
}
#[cfg(windows)]
pub(crate) use native::Capture;
#[cfg(windows)]
pub use native::microphones;
