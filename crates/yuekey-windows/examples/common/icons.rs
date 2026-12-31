//! Exact registry types and pixel resources, restricted to disposable CI.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Registry::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};
use yuekey_windows::{native::wide, weasel};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawValue {
    pub kind: u32,
    pub bytes: Vec<u8>,
}
pub type Values = BTreeMap<String, Option<RawValue>>;
pub type Registrations = BTreeMap<String, Values>;
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
pub fn raw(key: &str, name: &str, view: u32) -> Result<Option<RawValue>> {
    unsafe {
        let mut handle = std::ptr::null_mut();
        let status = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            0,
            KEY_READ | view,
            &mut handle,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        ensure!(status == 0, "Cannot read registry key ({status})");
        let _key = Key(handle);
        let mut kind = 0;
        let mut size = 0;
        let status = RegQueryValueExW(
            handle,
            wide(name).as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        ensure!(status == 0 && size <= 65536, "Invalid registry value");
        let mut bytes = vec![0; size as usize];
        ensure!(
            RegQueryValueExW(
                handle,
                wide(name).as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut size
            ) == 0,
            "Cannot read registry value"
        );
        bytes.truncate(size as usize);
        Ok(Some(RawValue { kind, bytes }))
    }
}
fn number(value: Option<RawValue>) -> Result<u32> {
    let value = value.context("Missing registry integer")?;
    ensure!(
        value.kind == REG_DWORD && value.bytes.len() == 4,
        "Invalid registry integer"
    );
    Ok(u32::from_le_bytes(value.bytes.try_into().unwrap()))
}
fn string(value: &RawValue) -> Result<String> {
    ensure!(
        matches!(value.kind, REG_SZ | REG_EXPAND_SZ) && value.bytes.len() % 2 == 0,
        "Invalid registry string"
    );
    let units = value
        .bytes
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|c| *c != 0)
        .collect::<Vec<_>>();
    Ok(String::from_utf16(&units)?)
}
fn set(key: &str, name: &str, view: u32, value: Option<RawValue>) -> Result<()> {
    unsafe {
        super::guard()?;
        let mut handle = std::ptr::null_mut();
        ensure!(
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                wide(key).as_ptr(),
                0,
                KEY_SET_VALUE | view,
                &mut handle
            ) == 0,
            "Cannot write CI registry key"
        );
        let _key = Key(handle);
        if let Some(value) = value {
            ensure!(
                RegSetValueExW(
                    handle,
                    wide(name).as_ptr(),
                    0,
                    value.kind,
                    value.bytes.as_ptr(),
                    value.bytes.len() as u32
                ) == 0,
                "Cannot set CI registry value"
            );
        } else {
            let status = RegDeleteValueW(handle, wide(name).as_ptr());
            ensure!(
                status == 0 || status == ERROR_FILE_NOT_FOUND,
                "Cannot remove CI registry value"
            );
        }
        Ok(())
    }
}
fn text(value: &str, kind: u32) -> RawValue {
    RawValue {
        kind,
        bytes: wide(value).into_iter().flat_map(u16::to_le_bytes).collect(),
    }
}
fn key_exists(key: &str, view: u32) -> Result<bool> {
    use weasel::System;
    yuekey_windows::native::WindowsSystem.key_exists(true, key, view)
}
pub fn registrations() -> Result<Registrations> {
    super::guard()?;
    let mut result = BTreeMap::new();
    for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        for key in weasel::profile_keys() {
            if key_exists(&key, view)? {
                let mut values = BTreeMap::new();
                for name in ["IconFile", "IconIndex"] {
                    values.insert(name.into(), raw(&key, name, view)?);
                }
                result.insert(format!("{view}|{key}"), values);
            }
        }
    }
    Ok(result)
}
pub fn backups() -> Result<Registrations> {
    super::guard()?;
    let mut result = BTreeMap::new();
    for id in registrations()?.keys() {
        let (view, key) = id.split_once('|').context("Invalid profile identifier")?;
        let view = view.parse::<u32>()?;
        let language = &key.split("0x0000").nth(1).context("Invalid profile path")?[..4];
        let side = if view == KEY_WOW64_32KEY { 0 } else { 1 };
        let backup = format!(r"{}\Backup\{side}\{language}", weasel::ICON_KEY);
        ensure!(
            number(raw(&backup, "Format", KEY_WOW64_32KEY)?)? == 1,
            "Invalid icon backup format"
        );
        let mut values = BTreeMap::new();
        for (name, kind_name) in [("IconFile", "FileKind"), ("IconIndex", "IndexKind")] {
            let kind = number(raw(&backup, kind_name, KEY_WOW64_32KEY)?)?;
            let value = if kind == 0 {
                None
            } else {
                let mut value =
                    raw(&backup, name, KEY_WOW64_32KEY)?.context("Missing original icon value")?;
                value.kind = kind;
                Some(value)
            };
            values.insert(name.into(), value);
        }
        result.insert(id.clone(), values);
    }
    Ok(result)
}
pub fn icon_pixels(path: &Path, size: i32) -> Result<Vec<u8>> {
    unsafe {
        let mut icon = std::ptr::null_mut();
        ensure!(
            SHDefExtractIconW(
                wide(path).as_ptr(),
                0,
                0,
                &mut icon,
                std::ptr::null_mut(),
                size as u32
            ) == 0
                && !icon.is_null(),
            "Could not extract {} at {size}px",
            path.display()
        );
        struct Resources {
            icon: HICON,
            dc: HDC,
            bitmap: HBITMAP,
            previous: HGDIOBJ,
        }
        impl Drop for Resources {
            fn drop(&mut self) {
                unsafe {
                    if !self.previous.is_null() {
                        SelectObject(self.dc, self.previous);
                    }
                    if !self.bitmap.is_null() {
                        DeleteObject(self.bitmap);
                    }
                    if !self.dc.is_null() {
                        DeleteDC(self.dc);
                    }
                    DestroyIcon(self.icon);
                }
            }
        }
        let mut r = Resources {
            icon,
            dc: CreateCompatibleDC(std::ptr::null_mut()),
            bitmap: std::ptr::null_mut(),
            previous: std::ptr::null_mut(),
        };
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = 40;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        r.bitmap = CreateDIBSection(
            r.dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ensure!(
            !r.dc.is_null() && !r.bitmap.is_null() && !bits.is_null(),
            "Cannot allocate icon surface"
        );
        r.previous = SelectObject(r.dc, r.bitmap);
        let length = size as usize * size as usize * 4;
        std::ptr::write_bytes(bits, 255, length);
        ensure!(
            DrawIconEx(
                r.dc,
                0,
                0,
                icon,
                size,
                size,
                0,
                std::ptr::null_mut(),
                DI_NORMAL
            ) != 0
                && GdiFlush() != 0,
            "Could not render keyboard icon"
        );
        Ok(std::slice::from_raw_parts(bits as *const u8, length).to_vec())
    }
}
pub fn verify_visuals(output: &Path, expected: &Path, resources: &Path) -> Result<()> {
    super::guard()?;
    std::fs::create_dir_all(output)?;
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(
        resources.join("prerequisites/keyboard-icon.json"),
    )?)?;
    let checksum = metadata["resource_sha256"]
        .as_str()
        .context("Missing icon resource checksum")?;
    ensure!(
        weasel::icon_ready(&yuekey_windows::native::WindowsSystem, checksum)?,
        "Shared keyboard icon registration is incomplete"
    );
    let mut paths = std::collections::BTreeSet::new();
    for values in registrations()?.values() {
        ensure!(
            number(values["IconIndex"].clone())? == 0,
            "Wrong icon index"
        );
        let value = values["IconFile"].as_ref().context("Missing icon path")?;
        ensure!(value.kind == REG_SZ, "Unexpected icon path registry type");
        paths.insert(string(value)?);
    }
    ensure!(paths.len() == 1, "Inconsistent registered icon paths");
    let resource = std::path::PathBuf::from(paths.into_iter().next().unwrap());
    for size in [16, 20, 24, 32, 40, 48] {
        let pixels = icon_pixels(&resource, size)?;
        ensure!(
            pixels == icon_pixels(expected, size)?,
            "Wrong keyboard glyph at {size}px"
        );
        let rgb = pixels
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>();
        ensure!(
            rgb.iter().min().is_some_and(|v| *v < 32) && rgb.iter().max() == Some(&255),
            "Keyboard icon rendered blank"
        );
        super::write_bmp(
            &output.join(format!("keyboard-identifier-{size}.bmp")),
            size,
            size,
            &pixels,
        )?;
    }
    std::fs::write(
        output.join("keyboard-identifier.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"glyph":"中","resource":resource,"mode_icons":["港","A"],"sizes":[16,20,24,32,40,48]}),
        )?,
    )?;
    Ok(())
}
pub fn verify_restore(output: &Path, original: &Registrations, resources: &Path) -> Result<()> {
    super::guard()?;
    let resource = string(
        &raw(weasel::ICON_KEY, "IconFile", KEY_WOW64_32KEY)?
            .context("Missing registered icon resource")?,
    )?;
    let uninstaller = Path::new(&resource)
        .parent()
        .context("Missing icon resource folder")?
        .join("unins000.exe");
    let installer = resources.join("prerequisites").join(weasel::ICON_INSTALLER);
    let run = |path: &Path, label: &str| -> Result<()> {
        super::run(
            path,
            &[
                "/VERYSILENT".into(),
                "/SUPPRESSMSGBOXES".into(),
                "/NORESTART".into(),
                "/SP-".into(),
                format!("/LOG={}", output.join(format!("{label}.log")).display()).into(),
            ],
            Duration::from_secs(120),
        )?;
        if path == uninstaller {
            let until = Instant::now() + Duration::from_secs(10);
            while path.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
            ensure!(!path.exists(), "Icon uninstaller did not finish cleanup");
        }
        Ok(())
    };
    run(&uninstaller, "keyboard-uninstall")?;
    ensure!(
        &registrations()? == original,
        "Original keyboard icons were not restored exactly"
    );
    ensure!(original.len() >= 2, "Expected both registry views");
    let id = original.keys().next().unwrap();
    let (view, key) = id.split_once('|').unwrap();
    let view = view.parse::<u32>()?;
    set(
        key,
        "IconFile",
        view,
        Some(text(r"%SystemRoot%\System32\imageres.dll", REG_EXPAND_SZ)),
    )?;
    set(key, "IconIndex", view, None)?;
    let customized = registrations()?;
    run(&installer, "keyboard-custom-install")?;
    let saved = backups()?;
    ensure!(
        saved == customized,
        "Previous expandable path/type or absent index was not backed up"
    );
    run(&installer, "keyboard-custom-repair")?;
    ensure!(backups()? == saved, "Repair replaced first icon backup");
    run(&uninstaller, "keyboard-custom-uninstall")?;
    ensure!(
        registrations()? == customized,
        "Restore changed types or recreated absent index"
    );
    run(&installer, "keyboard-preserve-install")?;
    set(
        key,
        "IconFile",
        view,
        Some(text(r"C:\User-custom-icon.dll", REG_SZ)),
    )?;
    set(
        key,
        "IconIndex",
        view,
        Some(RawValue {
            kind: REG_DWORD,
            bytes: 7u32.to_le_bytes().to_vec(),
        }),
    )?;
    let changed = registrations()?[id].clone();
    run(&uninstaller, "keyboard-preserve-uninstall")?;
    let restored = registrations()?;
    ensure!(
        restored[id] == changed,
        "Uninstall overwrote later customization"
    );
    for (other, values) in restored {
        if &other != id {
            ensure!(
                values == customized[&other] || values == changed,
                "Other profile icon was not restored"
            );
        }
    }
    Ok(())
}
