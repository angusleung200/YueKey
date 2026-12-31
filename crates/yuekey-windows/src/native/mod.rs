//! Windows handles and COM objects stay on their owning threads.
pub mod badge;
pub mod input;
pub mod self_test;
pub mod system;
mod typing;
pub mod visual;
pub use badge::Badge;
pub use input::WindowsInput;
pub use system::{WindowsSystem, data_directory, resources, rime_directory};
pub fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.as_ref().encode_wide().chain(Some(0)).collect()
}
pub fn dpi_awareness() {
    unsafe {
        let _ = windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
}
pub struct Instance(windows_sys::Win32::Foundation::HANDLE);
impl Instance {
    pub fn acquire() -> anyhow::Result<Self> {
        unsafe {
            use windows_sys::Win32::{
                Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
                System::Threading::CreateMutexW,
            };
            let handle = CreateMutexW(
                std::ptr::null(),
                0,
                wide(r"Local\YueKey.Companion").as_ptr(),
            );
            anyhow::ensure!(!handle.is_null(), "{}", std::io::Error::last_os_error());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                anyhow::bail!("粵鍵已在執行 · YueKey is already running");
            }
            Ok(Self(handle))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
pub fn open(value: impl AsRef<std::ffi::OsStr>) -> anyhow::Result<()> {
    unsafe {
        let code = windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            wide("open").as_ptr(),
            wide(value).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        ) as usize;
        anyhow::ensure!(code > 32, "Windows could not open this location ({code})");
        Ok(())
    }
}
pub fn error_dialog(message: &str) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("粵鍵 YueKey").as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        );
    }
}
