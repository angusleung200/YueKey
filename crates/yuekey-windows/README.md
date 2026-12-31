# Windows Rust companion

`YueKey.exe` uses the shared Slint settings UI and the adjacent `yuekey-speech.exe` process. Ship `windows-data/`, `prerequisites/`, and `app-icons/` next to the executable. The speech runtime DLLs, including `portaudio.dll`, are adjacent to the speech executable.

The Windows backend keeps keyboard/mouse hooks and UI Automation on separate threads. It only retains Ctrl transitions and anonymous cancellation activity. Editable-field snapshots expire after 300 ms. Dictation output requires the same foreground window, UIA process/runtime identity and activity generation, no held modifiers, and an unused finishing request. Unicode injection uses one UTF-16 batch and never retries a partial batch. The indicator is a native, layered, click-through, nonactivating window.

Portable checks:

```sh
cargo test -p yuekey-windows
```

On Windows, run the installed executable as the desktop user. The following
PowerShell command checks the current profile without installing, registering or
redeploying anything. It opens a temporary Weasel session without entering text.

```powershell
$app = "$env:LOCALAPPDATA\Programs\YueKey\YueKey.exe"
Start-Process -FilePath $app -ArgumentList '--check-typing' -Wait
Get-Content "$env:LOCALAPPDATA\YueKey\typing-health.json" -Encoding UTF8
```

Use `--repair-typing` for the same bounded recovery as automatic startup on a
managed profile. Both accept `--setup-report PATH`. The installer still calls
`--setup-typing` and writes `setup-report.json`. A successful check records the
enabled profile, server PID, loaded schema and any repairs. Exit code 1 means
typing could not be verified.

Native Windows build and tests, in an MSVC developer shell:

```powershell
cargo test -p yuekey-windows
cargo build --release -p yuekey-windows --examples
```

After packaging, an opt-in smoke test uses temporary profiles and owned Edit/password controls. It does not open a microphone or configure the user's installed Weasel. The optional models argument verifies silence and a checksum-pinned public Cantonese sample. On disposable Actions desktops it writes the badge BMP and the shared UI page PNGs beside the JSON report.

```powershell
YueKey.exe --self-test runtime.json --models C:\test-models
```

Installer, UI and keyboard-registration checks refuse to run unless `GITHUB_ACTIONS=true`. The installer test additionally requires a disposable GitHub-hosted runner and refuses any existing YueKey, Weasel, Rime folder or startup shortcuts before changing anything. Before any reinstall, it uses Win + Space to select Weasel and checks that typing `hi1` produces 我 in its own focused Edit field. It then disables the test user's profile and removes a compiled schema, verifies detection and recovery, and repeats the input test. These keystrokes run only in the test harness.

```powershell
# Rime sessions in a temporary directory; no IME install or real input injection.
smoke_weasel.exe C:\Weasel\rime.dll C:\YueKey\windows-data

# Already installed Weasel. Named-pipe sessions verify TSF continuations and IME geometry.
smoke_weasel_ui.exe C:\test-results

# Pixel-for-pixel registered resource comparison at six sizes.
smoke_keyboard_icon.exe C:\test-results C:\YueKey\app-icons\yuekey-keyboard.ico C:\YueKey

# Full setup/repair, actual Rime DLL, candidate UI, icon pixels, installed app,
# running-app guard, uninstall preservation, and reversible icon-registry checks.
test_windows_installer.exe C:\dist\YueKey-setup.exe C:\test-results C:\test-models
```

Co-locate all four example executables for the installer test. On ARM64, compile `smoke_weasel.exe` for x64 to exercise the official Weasel DLL under emulation; the other examples and YueKey run natively. The orchestrator reads PE machine IDs to choose the installed matching DLL. The installer and icon-restoration tests preserve the first backups, registry types and missing values, and later user edits. The real Weasel DLL test includes Cantonese shape codes, all punctuation, shift/caps variants, page size, candidate visibility, learning/prediction, language key, one-step continuations, cancellation and session isolation.

Metadata-only cross checks from Linux can set `ZSTD_SYS_USE_PKG_CONFIG=1 PKG_CONFIG_ALLOW_CROSS=1` with a host libzstd development package for the speech dependency. This checks Windows Rust types; it does not link or execute Windows binaries. Actual runtime/installer verification requires the native Windows CI run.
