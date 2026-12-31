//! Per-user Windows text services and the Weasel 0.17.4 session protocol.
use crate::weasel::{ServerState, TIP_CLSID, TIP_PROFILE};
use anyhow::{Result, ensure};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::TextServices::{CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfiles},
    },
    core::GUID,
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::SECURITY_IDENTIFICATION,
    System::{
        Pipes::*, RemoteDesktop::ProcessIdToSessionId, Threading::*,
        WindowsProgramming::GetUserNameW,
    },
};

pub(super) fn profile(language: u16, enable: bool) -> Result<bool> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let clsid = GUID::try_from(TIP_CLSID.trim_matches(['{', '}']))?;
    let guid = GUID::try_from(TIP_PROFILE.trim_matches(['{', '}']))?;
    // The setup command and Slint backend each run on their own thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let profiles: ITfInputProcessorProfiles =
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        if enable {
            profiles.EnableLanguageProfile(&clsid, language, &guid, true)?;
        }
        Ok(profiles
            .IsEnabledLanguageProfile(&clsid, language, &guid)?
            .as_bool())
    }
}

fn server_pid(pipe: HANDLE, root: &Path) -> Result<u32> {
    let mut pid = 0;
    let mut session = 0;
    let mut own_session = 0;
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        ensure!(
            GetNamedPipeServerProcessId(pipe, &mut pid) != 0
                && GetNamedPipeServerSessionId(pipe, &mut session) != 0
                && ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session) != 0
                && session == own_session,
            "Cannot verify Weasel in the current Windows session"
        );
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        ensure!(
            !handle.is_null(),
            "Cannot inspect WeaselServer: {}",
            std::io::Error::last_os_error()
        );
        let process = OwnedHandle::from_raw_handle(handle);
        ensure!(
            QueryFullProcessImageNameW(
                process.as_raw_handle(),
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &mut len
            ) != 0,
            "Cannot identify WeaselServer"
        );
    }
    let actual = PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize]));
    ensure!(
        actual.canonicalize()? == root.join("WeaselServer.exe").canonicalize()?,
        "其他版本的小狼毫正在運行，請重新登入。 · A different Weasel server owns this connection."
    );
    Ok(pid)
}

fn read_reply(pipe: &mut std::fs::File, buffer: &mut [u8], deadline: Instant) -> Result<usize> {
    loop {
        let mut available = 0;
        if unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Ok(0);
        }
        if available > 0 {
            return Ok(pipe.read(buffer)?);
        }
        ensure!(
            Instant::now() < deadline,
            "小狼毫服務沒有回應，請重新登入後再試。 · WeaselServer timed out."
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn probe(root: &Path) -> Result<ServerState> {
    let mut name = [0u16; 257];
    let mut len = name.len() as u32;
    ensure!(
        unsafe { GetUserNameW(name.as_mut_ptr(), &mut len) } != 0 && len > 1,
        "Cannot identify the current user"
    );
    let username = String::from_utf16(&name[..len as usize - 1])?;
    let mut pipe = match OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(format!(r"\\.\pipe\{username}\WeaselNamedPipe"))
    {
        Ok(pipe) => pipe,
        Err(e) => {
            return match e.raw_os_error().map(|code| code as u32) {
                Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => Ok(ServerState::Stopped),
                Some(ERROR_PIPE_BUSY | ERROR_PIPE_NOT_CONNECTED | ERROR_BROKEN_PIPE) => {
                    Ok(ServerState::Starting)
                }
                _ => Err(e.into()),
            };
        }
    };
    let handle = pipe.as_raw_handle();
    let pid = server_pid(handle, root)?;
    // Never wait indefinitely on a stalled server. A single pipe message is at most 64 KiB.
    let mode = PIPE_READMODE_MESSAGE | PIPE_NOWAIT;
    ensure!(
        unsafe { SetNamedPipeHandleState(handle, &mode, std::ptr::null(), std::ptr::null()) } != 0,
        "Cannot set Weasel connection mode"
    );
    let mut request = vec![0u8; 65536];
    request[..4].copy_from_slice(&0x8002u32.to_le_bytes());
    for (bytes, unit) in request[12..].as_chunks_mut::<2>().0.iter_mut().zip(
        "action=session\nsession.client_app=yuekey.exe\nsession.client_type=tsf\n.\n"
            .encode_utf16(),
    ) {
        bytes.copy_from_slice(&unit.to_le_bytes());
    }
    if pipe.write(&request)? != request.len() {
        return Ok(ServerState::Starting);
    }
    let mut response = vec![0u8; 65536];
    let deadline = Instant::now() + Duration::from_secs(3);
    let count = read_reply(&mut pipe, &mut response, deadline)?;
    if count == 0 {
        return Ok(ServerState::Starting);
    }
    ensure!(
        count >= 4 && count.is_multiple_of(2),
        "Invalid Weasel response"
    );
    let session = u32::from_le_bytes(response[..4].try_into()?);
    if session == 0 {
        return Ok(ServerState::Starting);
    }
    // End only our own isolated session. Never send a focus change, a key or a commit.
    let mut end = [0u8; 12];
    end[..4].copy_from_slice(&0x8003u32.to_le_bytes());
    end[8..].copy_from_slice(&session.to_le_bytes());
    ensure!(
        pipe.write(&end)? == end.len(),
        "Could not end the Weasel check session"
    );
    // Weasel flushes each reply before accepting the next command. Consume the
    // end-session acknowledgement before closing, within the same time budget.
    if read_reply(&mut pipe, &mut request, deadline)? < 4 {
        return Ok(ServerState::Starting);
    }
    let units = response[4..count]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|u| *u != 0)
        .collect::<Vec<_>>();
    let message = String::from_utf16(&units)?;
    let schema = message
        .lines()
        .find_map(|line| line.strip_prefix("status.schema_id="));
    Ok(match schema {
        Some("quick_hk") => ServerState::Ready(pid),
        None | Some("") => ServerState::Starting,
        Some(_) => ServerState::OtherSchema,
    })
}
