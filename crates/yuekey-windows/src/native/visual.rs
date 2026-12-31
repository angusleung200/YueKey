//! Disposable-runner diagnostics. Refuses captures of another process's window.
use anyhow::{Result, ensure};
use std::{fs, path::Path};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, Storage::Xps::PrintWindow,
    System::Threading::GetCurrentProcessId, UI::WindowsAndMessaging::*,
};
/// Writes a standard uncompressed 32-bit BMP without a screenshot dependency.
///
/// # Safety
/// The caller must keep the test window or its owning server alive during capture.
pub unsafe fn capture_window(
    hwnd: HWND,
    destination: &Path,
    expected_pid: Option<u32>,
) -> Result<()> {
    unsafe {
        ensure!(
            std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true"),
            "Visual diagnostics are restricted to disposable CI runners"
        );
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        ensure!(
            process == expected_pid.unwrap_or_else(|| GetCurrentProcessId()),
            "Unexpected window owner"
        );
        let mut rect = std::mem::zeroed();
        ensure!(
            GetWindowRect(hwnd, &mut rect) != 0,
            "Window bounds are unavailable"
        );
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        ensure!(
            width > 0 && height > 0 && width <= 16384 && height <= 16384,
            "Invalid capture dimensions"
        );
        let dc = GetWindowDC(hwnd);
        ensure!(!dc.is_null(), "Window DC is unavailable");
        struct Resources {
            hwnd: HWND,
            dc: HDC,
            memory: HDC,
            bitmap: HBITMAP,
            previous: HGDIOBJ,
        }
        impl Drop for Resources {
            fn drop(&mut self) {
                unsafe {
                    if !self.previous.is_null() {
                        SelectObject(self.memory, self.previous);
                    }
                    if !self.bitmap.is_null() {
                        DeleteObject(self.bitmap);
                    }
                    if !self.memory.is_null() {
                        DeleteDC(self.memory);
                    }
                    ReleaseDC(self.hwnd, self.dc);
                }
            }
        }
        let mut resources = Resources {
            hwnd,
            dc,
            memory: CreateCompatibleDC(dc),
            bitmap: CreateCompatibleBitmap(dc, width, height),
            previous: std::ptr::null_mut(),
        };
        ensure!(
            !resources.memory.is_null() && !resources.bitmap.is_null(),
            "Could not allocate window capture"
        );
        resources.previous = SelectObject(resources.memory, resources.bitmap);
        ensure!(
            !resources.previous.is_null(),
            "Could not select capture bitmap"
        );
        ensure!(
            PrintWindow(hwnd, resources.memory, 0) != 0,
            "Could not render YueKey window"
        );
        SelectObject(resources.memory, resources.previous);
        resources.previous = std::ptr::null_mut();
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = 40;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        ensure!(
            GetDIBits(
                resources.memory,
                resources.bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS
            ) == height,
            "Could not read window capture"
        );
        let mut bmp = Vec::with_capacity(54 + pixels.len());
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&width.to_le_bytes());
        bmp.extend_from_slice(&(-height).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        bmp.extend(pixels);
        fs::write(destination, bmp)?;
        Ok(())
    }
}
