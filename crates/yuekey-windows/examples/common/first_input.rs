//! Real layout switching and keyboard input, only on a disposable hosted desktop.
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        System::Com::*,
        UI::TextServices::{CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfiles},
    },
    core::GUID,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use yuekey_windows::{
    native::{self, Badge},
    weasel::{TIP_CLSID, TIP_PROFILE},
};

fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        Badge::pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn send(parent: HWND, field: HWND, keys: &[(u16, u32)]) -> Result<()> {
    let events = keys
        .iter()
        .map(|&(key, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        })
        .collect::<Vec<_>>();
    unsafe {
        ensure!(
            GetForegroundWindow() == parent && GetFocus() == field,
            "Lost focus on the test Edit control. Refusing to type."
        );
        ensure!(
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                std::mem::size_of::<INPUT>() as i32
            ) == events.len() as u32,
            "Windows rejected the test keyboard input"
        );
    }
    Ok(())
}

pub fn exercise() -> Result<()> {
    crate::common::guard()?;
    ensure!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted"),
        "Requires a disposable GitHub-hosted runner"
    );
    native::dpi_awareness();
    let clsid = GUID::try_from(TIP_CLSID.trim_matches(['{', '}']))?;
    let guid = GUID::try_from(TIP_PROFILE.trim_matches(['{', '}']))?;
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _com = Com;
        let profiles: ITfInputProcessorProfiles =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        let (window, normal, _) = native::self_test::test_controls()?;
        let parent = window.handle();
        pump(650);
        let is_weasel = || -> Result<bool> {
            let mut lang = 0;
            let mut active = GUID::zeroed();
            profiles.GetActiveLanguageProfile(&clsid, &mut lang, &mut active)?;
            Ok(active == guid && lang == 0x0404)
        };
        let next_layout = || -> Result<()> {
            send(
                parent,
                normal,
                &[
                    (VK_LWIN, KEYEVENTF_EXTENDEDKEY),
                    (VK_SPACE, 0),
                    (VK_SPACE, KEYEVENTF_KEYUP),
                    (VK_LWIN, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
                ],
            )?;
            pump(800);
            Ok(())
        };
        // Even if Weasel was already active, verify that it is in the switcher.
        let mut saw_other = !is_weasel()?;
        let mut selected = false;
        for _ in 0..6 {
            next_layout()?;
            if !is_weasel()? {
                saw_other = true;
            } else if saw_other {
                selected = true;
                break;
            }
        }
        ensure!(
            selected,
            "Weasel did not become the active Windows input profile via Win+Space"
        );
        for key in [VK_H, VK_I, VK_1] {
            send(parent, normal, &[(key, 0), (key, KEYEVENTF_KEYUP)])?;
            pump(180);
        }
        let mut value = [0u16; 32];
        let count = GetWindowTextW(normal, value.as_mut_ptr(), value.len() as i32) as usize;
        ensure!(
            String::from_utf16(&value[..count])? == "我",
            "Real Edit control did not receive 我 (length {count})"
        );
        // Release the desktop's active IME before subsequent tests replace the server.
        next_layout()?;
        ensure!(
            !is_weasel()?,
            "Could not switch away from the test keyboard"
        );
        println!("PASS first-run Windows keyboard selection and Edit control hi1 → 我");
    }
    Ok(())
}
