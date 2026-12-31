# 架構與支援範圍 · Architectures and support

原生執行檔、Rime 插件及語音函式庫須按 CPU 架構分別建置。下表列出目前工作流程定義的目標及檢查，不代表本次 Rust 遷移已在 CI 通過。

Native executables, Rime plugins, and speech libraries need separate builds for each CPU architecture. This table describes the current workflow targets and checks. It does not claim that CI has passed for the Rust migration.

| 目標 · Target | 安裝檔 · Installer | 預定 CI 環境 · Configured CI environment |
| --- | --- | --- |
| Ubuntu / Kubuntu 26.04 amd64 | `yuekey_*_amd64.deb` | `ubuntu-24.04` runner, Ubuntu 26.04 container |
| Ubuntu / Kubuntu 26.04 arm64 | `yuekey_*_arm64.deb` | `ubuntu-24.04-arm` runner, Ubuntu 26.04 container |
| Windows x64 | `YueKey-*-windows-x64-setup.exe`, ZIP | `windows-2025`, `x86_64-pc-windows-msvc` |
| Windows x86 | `YueKey-*-windows-x86-setup.exe`, ZIP | `windows-2025`, `i686-pc-windows-msvc`, WOW64 |
| Windows 11 ARM64 | `YueKey-*-windows-arm64-setup.exe`, ZIP | `windows-11-arm`, `aarch64-pc-windows-msvc` |

Linux 以 `dpkg --print-architecture` 選檔。Windows 在「設定 → 系統 → 關於 → 系統類型」查看架構。ARM 指 ARM64，不是 ARM32。

On Linux, select the package with `dpkg --print-architecture`. On Windows, check **Settings → System → About → System type**. ARM means ARM64 here, not ARM32.

## Linux 套件 · Linux packages

單一 DEB 包含速成字典、預測、Rust CLI、Slint 設定、GNOME 及 KDE 資源、Rime 語音橋接、原生 CPU 語音 worker、共享函式庫及已核對模型。已安裝套件不需要 Python、pip、uv 或 Linux 模型下載。語音預設關閉。

The single DEB includes Quick data, predictions, the Rust CLI, Slint settings, GNOME and KDE assets, native speech bridges, the CPU worker, shared libraries, and verified models. Installed packages need no Python, pip, uv, or Linux model download. Dictation is off by default.

APT 仍需處理 Ubuntu 系統函式庫、字型、IBus 及 Fcitx5。套件不包含整個桌面或 Ubuntu 軟件庫。Rime ABI 及系統依賴針對 Ubuntu 26.04；舊 Ubuntu 或 Debian 需要自己的建置與驗證。

APT still resolves Ubuntu libraries, fonts, IBus, and Fcitx5. The package does not include a desktop shell or Ubuntu's dependency repositories. Native ABI and package dependencies target Ubuntu 26.04. Older Ubuntu and Debian releases need separate builds and validation.

Linux 工作流程定義實際 librime、IBus、Fcitx5、D-Bus、原生 CPU 語音、Slint 截圖及套件遷移測試。容器與 Xvfb 不能代替完整 GNOME 或 KDE Wayland 實機測試。

The Linux workflow defines real librime, IBus, Fcitx5, D-Bus, native CPU speech, Slint captures, and package migration checks. Containers and Xvfb do not replace full GNOME or KDE Wayland validation.

## Windows 套件 · Windows packages

EXE 及 ZIP 包含原生 Rust 程式、Slint 介面、語音函式庫及獨立的小狼毫 0.17.4 安裝檔。首次啟用語音時下載模型。ARM64 程式使用原生語音函式庫；官方小狼毫伺服器的 x64 路徑使用 Windows 模擬。

The EXE and ZIP include Rust executables, Slint UI, native speech libraries, and the separate official Weasel 0.17.4 installer. Models download on first speech setup. The ARM64 app uses native speech libraries. The official Weasel server's x64 path uses Windows emulation.

Windows 工作流程定義安裝、修復、移除、Weasel 輸入、UI Automation、圖示還原及公開廣東話 WAV 測試，不會開啟麥克風。x86 在 WOW64 執行，不能推論完整 32 位元 Windows 桌面已驗證。

The Windows workflow defines installation, repair, removal, Weasel input, UI Automation, icon restoration, and public Cantonese WAV checks. It does not open a microphone. x86 runs under WOW64. This does not validate a complete 32-bit Windows desktop.

## 未提供的目標 · Unavailable targets

目前不建置 Linux i386、Linux ARM32 或跨 Ubuntu 版本通用 DEB。語音執行環境清單只包含上表五種目標。不能以改名或 `Architecture: all` 轉換原生套件。

Linux i386, Linux ARM32, and universal DEBs across Ubuntu releases are not built. The speech runtime manifest contains only the five targets above. Renaming a package or using `Architecture: all` cannot convert native binaries.

[工作流程定義 · Workflow](../.github/workflows/ci.yml) · [建置指令 · Build commands](DEVELOPING.md) · [歷史驗證 · Historic validation](compatibility.md) · [小狼毫來源 · Weasel source](WEASEL.md)
