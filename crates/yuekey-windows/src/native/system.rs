use super::wide;
use crate::weasel::{self, RegistryValue, System};
use anyhow::{Context, Result, ensure};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Environment::*, LibraryLoader::*, Registry::*, Threading::*},
    UI::Shell::*,
};
pub struct WindowsSystem;
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn open_key(machine: bool, key: &str, view: u32) -> Result<Option<Key>> {
    unsafe {
        let mut handle = std::ptr::null_mut();
        let status = RegOpenKeyExW(
            if machine {
                HKEY_LOCAL_MACHINE
            } else {
                HKEY_CURRENT_USER
            },
            wide(key).as_ptr(),
            0,
            KEY_READ | view,
            &mut handle,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        ensure!(status == 0, "Registry key could not be opened ({status})");
        Ok(Some(Key(handle)))
    }
}
impl System for WindowsSystem {
    fn key_exists(&self, machine: bool, key: &str, view: u32) -> Result<bool> {
        Ok(open_key(machine, key, view)?.is_some())
    }
    fn registry(
        &self,
        machine: bool,
        key: &str,
        name: &str,
        view: u32,
    ) -> Result<Option<RegistryValue>> {
        unsafe {
            let Some(open) = open_key(machine, key, view)? else {
                return Ok(None);
            };
            let handle = open.0;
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
            ensure!(
                status == 0 && size <= 1024 * 1024,
                "Invalid registry value ({status})"
            );
            let mut bytes = vec![0u8; size as usize];
            let status = RegQueryValueExW(
                handle,
                wide(name).as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut size,
            );
            ensure!(status == 0, "Registry value could not be read ({status})");
            bytes.truncate(size as usize);
            Ok(match kind {
                REG_SZ | REG_EXPAND_SZ => {
                    ensure!(bytes.len() % 2 == 0, "Invalid registry string");
                    let mut units = bytes
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect::<Vec<_>>();
                    while units.last() == Some(&0) {
                        units.pop();
                    }
                    Some(RegistryValue::Text(String::from_utf16(&units)?))
                }
                REG_DWORD if bytes.len() == 4 => Some(RegistryValue::Number(u32::from_le_bytes(
                    bytes.try_into().unwrap(),
                ))),
                _ => None,
            })
        }
    }
    fn elevate(&self, path: &Path, parameters: &str, component: &str) -> Result<()> {
        unsafe {
            use windows_sys::Win32::System::Com::*;
            let initialized = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            // ShellExecuteEx is called on a fresh STA, not the UIA MTA.
            ensure!(
                initialized >= 0,
                "Windows could not initialize the installer thread (0x{:08X})",
                initialized as u32
            );
            struct Com;
            impl Drop for Com {
                fn drop(&mut self) {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
            let _com = Com;
            let verb = wide("runas");
            let file = wide(path);
            let params = wide(parameters);
            let folder = wide(path.parent().context("Invalid installer location")?);
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of_val(&info) as u32;
            info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file.as_ptr();
            info.lpParameters = params.as_ptr();
            info.lpDirectory = folder.as_ptr();
            info.nShow = 1;
            if ShellExecuteExW(&mut info) == 0 {
                if GetLastError() == ERROR_CANCELLED {
                    anyhow::bail!("Installation was cancelled. Choose Set up typing to try again.");
                }
                return Err(std::io::Error::last_os_error().into());
            }
            ensure!(
                !info.hProcess.is_null(),
                "Windows did not return a handle for the typing installer."
            );
            struct Process(HANDLE);
            impl Drop for Process {
                fn drop(&mut self) {
                    unsafe {
                        CloseHandle(self.0);
                    }
                }
            }
            let _process = Process(info.hProcess);
            ensure!(
                WaitForSingleObject(info.hProcess, 600_000) == WAIT_OBJECT_0,
                "Finish the Weasel installer, then try again."
            );
            let mut code = 0;
            ensure!(
                GetExitCodeProcess(info.hProcess, &mut code) != 0,
                "{}",
                std::io::Error::last_os_error()
            );
            ensure!(
                code == 0,
                "{component} setup returned {code}. Run YueKey setup again."
            );
            Ok(())
        }
    }
    fn deploy(&self, root: &Path) -> Result<()> {
        let mut process = Command::new(root.join("WeaselDeployer.exe"))
            .arg("/deploy")
            .current_dir(root)
            .creation_flags(0x08000000)
            .spawn()?;
        let start = Instant::now();
        loop {
            if let Some(status) = process.try_wait()? {
                ensure!(
                    status.success(),
                    "Weasel could not deploy the profile. Wait for other deployment to finish, then retry."
                );
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(180) {
                let _ = process.kill();
                let _ = process.wait();
                anyhow::bail!(
                    "Weasel deployment timed out. Wait for other deployment to finish, then retry."
                );
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    fn start_server(&self, root: &Path) -> Result<()> {
        Command::new(root.join("WeaselServer.exe"))
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()?;
        Ok(())
    }
    fn profile_enabled(&self, language: u16) -> Result<bool> {
        super::typing::profile(language, false)
            .context("無法確認目前帳戶的輸入法 · Could not check Weasel in Windows text services")
    }
    fn enable_language_profile(&self, language: u16) -> Result<()> {
        super::typing::profile(language, true).map(|_| ())
    }
    fn probe(&self, root: &Path) -> Result<weasel::ServerState> {
        super::typing::probe(root).context("無法確認小狼毫服務 · Could not verify WeaselServer")
    }
    fn enable_profile(&self, profile: &str) -> Result<()> {
        unsafe {
            let system = std::env::var_os("SystemRoot").context("SystemRoot is not set")?;
            let library =
                LoadLibraryW(wide(Path::new(&system).join("System32/input.dll")).as_ptr());
            ensure!(!library.is_null(), "Could not load Windows input support");
            struct Library(HMODULE);
            impl Drop for Library {
                fn drop(&mut self) {
                    unsafe {
                        FreeLibrary(self.0);
                    }
                }
            }
            let _lib = Library(library);
            let address = GetProcAddress(library, c"InstallLayoutOrTip".as_ptr().cast())
                .context("Windows input support is unavailable")?;
            let function: unsafe extern "system" fn(*const u16, u32) -> i32 =
                std::mem::transmute(address);
            ensure!(
                function(wide(profile).as_ptr(), 0) != 0,
                "Windows could not enable Weasel. Add it in Windows input settings."
            );
            Ok(())
        }
    }
}
pub fn resources() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .context("Application folder is missing")?
        .to_path_buf())
}
pub fn data_directory() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?)
            .join("YueKey"),
    )
}
pub fn rime_directory() -> Result<PathBuf> {
    if let Some(value) =
        weasel::registry_text(&WindowsSystem, false, weasel::WEASEL_KEY, "RimeUserDir")?
    {
        unsafe {
            let value = wide(value);
            let size = ExpandEnvironmentStringsW(value.as_ptr(), std::ptr::null_mut(), 0);
            ensure!(size > 0 && size < 32768, "Invalid typing directory");
            let mut expanded = vec![0u16; size as usize];
            ensure!(
                ExpandEnvironmentStringsW(value.as_ptr(), expanded.as_mut_ptr(), size) == size,
                "Could not expand typing directory"
            );
            expanded.pop();
            return Ok(PathBuf::from(String::from_utf16(&expanded)?));
        }
    }
    Ok(PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is not set")?).join("Rime"))
}
