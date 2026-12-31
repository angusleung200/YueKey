## 粵鍵 0.7.0 · Rust + Slint

粵鍵改用 Rust，Ubuntu、Kubuntu 同 Windows 共用一套中英雙語設定介面。打字同廣東話語音辨識都喺本機處理，毋須安裝 Python 或 GPU 驅動程式。

YueKey now uses Rust and a shared bilingual Slint interface. Quick input and Cantonese dictation run locally on the CPU. No Python installation or GPU driver is required.

### 下載 · Choose your installer

| 系統 · Platform | 安裝檔 · Installer | 免安裝版 · Portable |
| --- | --- | --- |
| Windows 10 / 11 · Intel / AMD 64-bit | [Setup EXE · x64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x64-setup.exe) | [ZIP · x64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x64.zip) |
| Windows 10 · 32-bit | [Setup EXE · x86](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x86-setup.exe) | [ZIP · x86](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x86.zip) |
| Windows 11 · ARM64 | [Setup EXE · ARM64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-arm64-setup.exe) | [ZIP · ARM64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-arm64.zip) |
| Ubuntu / Kubuntu 26.04 · Intel / AMD 64-bit | [DEB · amd64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/yuekey_0.7.0-1_amd64.deb) | — |
| Ubuntu / Kubuntu 26.04 · ARM64 | [DEB · arm64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/yuekey_0.7.0-1_arm64.deb) | — |

[SHA256SUMS](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/SHA256SUMS) · [原始碼及字典資料 · Source and dictionary inputs](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-source.tar.gz)

### 升級 · Upgrading from 0.6.9

- **設定及學習 · Preferences and learning**　沿用原有 13 項設定、選字學習及備份，毋須重設。Your 13 preferences, learned words and backups carry over.
- **Windows**　先關閉粵鍵，再執行相應架構嘅安裝檔。小狼毫隨安裝檔提供，首次啟用語音時會下載約 302 MB 模型。Close YueKey before running Setup. Weasel is included. First-time voice setup downloads about 302 MB of models.
- **Ubuntu / Kubuntu**　安裝對應嘅 DEB 後，以一般使用者執行 `quick-hk setup` 同 `quick-hk configure`。DEB 已包括語音模型。Install the matching DEB, then run `quick-hk setup` and `quick-hk configure` as your desktop user. The DEB includes the voice models.

Windows 安裝檔未經程式碼簽署，請先核對 SHA-256。x86 測試環境係 WOW64。自動語音測試使用公開廣東話錄音，實際收音效果視乎裝置及應用程式。

Windows installers are unsigned. Check SHA-256 before installation. Windows x86 tests run under WOW64. Automated speech tests use a public Cantonese recording. Microphone behavior varies by device and app.

[Linux 指南 · Linux guide](https://github.com/angusleung200/YueKey/blob/v0.7.0/docs/INSTALL.md) · [Windows 指南 · Windows guide](https://github.com/angusleung200/YueKey/blob/v0.7.0/docs/WINDOWS.md) · [第三方授權 · Licenses](https://github.com/angusleung200/YueKey/blob/v0.7.0/THIRD_PARTY.md) · [完整變更 · Changelog](https://github.com/angusleung200/YueKey/compare/v0.6.9...v0.7.0)
