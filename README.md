# 粵鍵 YueKey

**[粵鍵官方網站](https://angusleung200.github.io/YueKey/)** · [下載輸入法](https://angusleung200.github.io/YueKey/#downloads) · [試打速成](https://angusleung200.github.io/YueKey/#try)

![打字・講嘢・隨你。Cantonese, at your fingertips.](docs/images/yuekey-hero.png)

[![Build and release](https://github.com/angusleung200/YueKey/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/angusleung200/YueKey/actions/workflows/ci.yml) [![Download v0.7.0](https://img.shields.io/badge/Download-v0.7.0-007D75)](https://github.com/angusleung200/YueKey/releases/tag/v0.7.0) [![MIT](https://img.shields.io/badge/code-MIT-102F37)](LICENSE)

用速成打香港字，或者直接講廣東話。粵鍵支援 Ubuntu、Kubuntu 同 Windows，打字、選字學習同語音辨識都喺本機處理。語音只用 CPU，毋須 GPU 或雲端帳戶。

Type Hong Kong Chinese with Quick or dictate in Cantonese. YueKey runs on Ubuntu, Kubuntu and Windows. Typing, candidate learning and speech recognition stay on your computer. Dictation uses the CPU and needs no cloud account.

## 下載 · Downloads

| 系統 · Platform | 處理器 · CPU | 安裝檔 · Installer | 免安裝版 · Portable |
| --- | --- | --- | --- |
| Windows 10 / 11 | Intel / AMD 64-bit | [Setup EXE · x64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x64-setup.exe) | [ZIP · x64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x64.zip) |
| Windows 10 | 32-bit | [Setup EXE · x86](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x86-setup.exe) | [ZIP · x86](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-x86.zip) |
| Windows 11 | ARM64 | [Setup EXE · ARM64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-arm64-setup.exe) | [ZIP · ARM64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-windows-arm64.zip) |
| Ubuntu / Kubuntu 26.04 | Intel / AMD 64-bit | [DEB · amd64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/yuekey_0.7.0-1_amd64.deb) | — |
| Ubuntu / Kubuntu 26.04 | ARM64 | [DEB · arm64](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/yuekey_0.7.0-1_arm64.deb) | — |

[版本說明 · Release notes](https://github.com/angusleung200/YueKey/releases/tag/v0.7.0) · [SHA256SUMS](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/SHA256SUMS) · [原始碼及字典資料 · Source and dictionary inputs](https://github.com/angusleung200/YueKey/releases/download/v0.7.0/YueKey-0.7.0-source.tar.gz) · [選擇架構 · Choose your build](docs/ARCHITECTURES.md)

**v0.7.0** 採用 Rust 同跨平台 Slint 設定介面，沿用原有設定、學習資料同備份。安裝包毋須 Python。

**v0.7.0** introduces a shared Slint settings window and native Rust tools. It keeps your preferences, learned words and backups. The packages run without Python.

## 開始使用 · Get started

### Windows

1. 在「設定 → 系統 → 關於」確認系統類型。升級前請先關閉粵鍵。<br>
   Check **Settings → System → About** for your system type. Close YueKey before upgrading.
2. 執行安裝檔。如需安裝小狼毫或鍵盤圖示元件，Windows 會要求管理員權限。<br>
   Run the installer. Windows may ask for administrator approval to install Weasel or the keyboard icon component.
3. 開啟粵鍵，在「總覽」確認速成已就緒。按 **Win + Space** 選擇小狼毫。<br>
   Open YueKey, check **Overview**, then press **Win + Space** to select Weasel.

[Windows 安裝、升級及移除 · Windows guide](docs/WINDOWS.md)

### Ubuntu / Kubuntu 26.04

在下載 DEB 同 `SHA256SUMS` 嘅資料夾執行。只有安裝套件需要 `sudo`。<br>
Run these commands in the folder containing the DEB and `SHA256SUMS`. Only the package installation needs `sudo`.

```bash
sha256sum --check --ignore-missing SHA256SUMS &&
  sudo apt install "./yuekey_0.7.0-1_$(dpkg --print-architecture).deb" &&
  quick-hk setup &&
  quick-hk configure
```

- **GNOME / IBus**　在鍵盤設定加入「中文（Rime）」，按 **Super + Space** 切換。Add **Chinese (Rime)** in Keyboard settings and switch with **Super + Space**.
- **KDE / Fcitx5**　在 Fcitx 5 設定加入 Rime，重新啟動 Fcitx5。Add **Rime** in Fcitx 5 Configuration and restart Fcitx5.

[GNOME 安裝 · GNOME setup](docs/INSTALL.md#gnome) · [KDE 安裝 · KDE setup](docs/INSTALL.md#kde) · [排解問題 · Troubleshooting](docs/INSTALL.md#troubleshooting)

## 試打一句 · Try it out

| 輸入 · Input | 結果 · Result |
| --- | --- |
| `hi1` | 我 |
| `zb1` · `zd1` | ， · 。 |
| `zi1` · `zj1` | ？ · ！ |
| `rf` · `ru` · `jt` | 選擇 喺、嘅、𨋢 · Select 喺, 嘅 or 𨋢 |

按數字揀字，或者按空白鍵確認。個人學習會改變候選字次序。關聯字只會喺候選清單出現，確認先輸入，按 Esc 或打新碼可以取消。

Choose a candidate by number or press Space to accept it. Rankings adapt as you type. Continuations stay in the list until you confirm them. Press Esc or type a new code to dismiss them.

[完整標點對照表 · Punctuation reference](docs/PUNCTUATION.md)

<a id="dictation"></a>
## 廣東話語音 · Cantonese dictation

在「語音」啟用語音輸入。Linux 安裝包已包括模型，Windows 首次啟用會下載約 302 MB。先完成手上嘅速成碼，再點選文字欄位。

Enable dictation on **Voice**. Linux includes the models. Windows downloads about 302 MB on first use. Finish any pending Quick input and focus a text field.

| 操作 · Action | 快捷鍵 · Shortcut |
| --- | --- |
| 開始收音 · Start listening | 連按兩次左 Ctrl · Double-tap Left Ctrl |
| 停止並輸入 · Stop and insert | 再連按兩次 · Double-tap again |
| 取消 · Cancel | Esc |

每次最長兩分鐘。若左 Ctrl 用作中英切換，語音會改用右 Ctrl。轉換欄位或打字會取消收音。密碼、私密及無法識別嘅欄位會停用語音。

Each recording lasts up to two minutes. If Left Ctrl switches languages, use Right Ctrl for dictation. Typing or switching fields cancels the request. Password, private and unidentified fields are excluded.

[語音設定 · Voice setup](docs/INSTALL.md#dictation-setup) · [私隱與驗證 · Privacy and validation](docs/dictation-validation.md)

## 設定 · Settings

Linux 執行 `quick-hk configure`，Windows 開啟 `YueKey.exe`。四頁介面共用 13 項設定，包括候選字排列、每頁字數、字體大小、關聯字同麥克風。

Run `quick-hk configure` on Linux or open `YueKey.exe` on Windows. The four pages share 13 preferences, including candidate layout, page size, font size, continuations and microphone selection.

| 總覽 · Overview | 輸入 · Typing |
| --- | --- |
| ![粵鍵總覽與試打欄 · Overview and practice field](docs/images/slint-overview.png) | ![候選字與選字設定 · Candidate settings](docs/images/slint-typing.png) |

[平台功能 · Platform features](docs/platform-parity.md) · [設定指南 · Settings guide](docs/INSTALL.md#settings)

## 開發與支援 · Development and support

[建置與測試 · Build and test](docs/DEVELOPING.md) · [架構 · Architecture](docs/architecture.md) · [發行流程 · Releasing](docs/RELEASING.md) · [回報問題 · Report an issue](https://github.com/angusleung200/YueKey/issues)

回報問題時請附上系統、桌面環境、應用程式及重現步驟，分享前先移除個人資料。<br>
Include the OS, desktop, app and steps to reproduce. Remove personal information before sharing diagnostics.

原創程式碼、文件及美術採 [MIT](LICENSE) 授權。字典、模型、小狼毫及其他元件各自保留原有授權。<br>
Original code, documentation and artwork use the [MIT license](LICENSE). See [third-party notices](THIRD_PARTY.md) for the terms covering dictionaries, models and bundled components.
