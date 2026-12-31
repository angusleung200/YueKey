<p align="center"><img src="docs/images/yuekey-icon.png" width="112" height="112" alt="粵鍵 YueKey app icon"></p>

# 粵鍵 YueKey

![打字・講嘢・隨你。Cantonese, at your fingertips.](docs/images/yuekey-hero.png)

[![Build and release](https://github.com/angusleung-armitage/YueKey/actions/workflows/ci.yml/badge.svg)](https://github.com/angusleung-armitage/YueKey/actions/workflows/ci.yml) [![License: MIT code](https://img.shields.io/badge/code-MIT-16705b)](LICENSE)

在 Ubuntu、Kubuntu 和 Windows 打速成，講廣東話。粵鍵以 Rust 實作設定、部署及語音服務，三個平台共用 Slint 設定介面。速成及語音辨識均在本機處理。

Type Cantonese Quick and dictate in Cantonese on Ubuntu, Kubuntu, and Windows. YueKey uses Rust for settings, deployment, and speech, with one Slint settings interface across platforms. Typing and recognition run locally.

此原始碼已改用 Rust 與 Slint，版本維持 0.6.9。既有 Release 及歷史測試紀錄不能證明本次遷移已通過驗證；請查閱所下載版本的工作流程結果。

This source tree migrates to Rust and Slint and retains version 0.6.9. Existing releases and historic validation do not establish that this migration passed. Check the workflow results for the revision you download.

[下載 · Downloads](https://github.com/angusleung-armitage/YueKey/releases) · [Ubuntu 安裝 · Linux installation](docs/INSTALL.md) · [Windows installation](docs/WINDOWS.md) · [開發 · Development](docs/DEVELOPING.md) · [平台功能 · Platform features](docs/platform-parity.md)

## 輸入與語音 · Typing and speech

| 功能 · Feature | 行為 · Behavior |
| --- | --- |
| 速成 · Quick | 一碼及兩碼、數字選字、Space 確認。One- and two-letter codes, numbered selection, and Space to confirm. |
| 香港用字 · HK characters | 包含嘅、喺、唔、冇、咗、啲、嚟、㗎、𨋢。Includes everyday Cantonese and HK characters. |
| 關聯字 · Continuations | 使用廣東話詞頻，在本機學習選字。Cantonese frequencies and local candidate learning. |
| 語音 · Dictation | 連按兩次 Ctrl 開始及停止，Esc 取消。Double Ctrl starts and stops. Esc cancels. |
| 本機 CPU · Local CPU | SenseVoice Small Yue INT8，無需 GPU 或雲端語音帳戶。No GPU or cloud speech account required. |
| 設定 · Settings | 橫排、直排、字體、每頁字數及淺色或深色主題。Candidate orientation, font, page size, and light or dark appearance. |

```text
速成 Quick        hi → 選擇／select 我
香港用字 HK       rf → 選擇／select 喺
標點 Punctuation  zb → ，    zd → 。    zi → ？    zj → ！
語音 Dictation    Ctrl × 2 → 講廣東話／speak → Ctrl × 2
```

選字次序會受詞頻及個人學習影響。關聯字只在候選清單顯示，確認後才加入文字欄。完整符號見[標點對照表](docs/PUNCTUATION.md)。

Frequency and learning affect candidate order. Continuations stay in the candidate list until you select them. See the [punctuation reference](docs/PUNCTUATION.md) for all symbols.

## 共用設定介面 · Shared settings interface

總覽、輸入、語音及進階四頁共用 Slint 定義。Linux 執行 `quick-hk configure`；Windows 開啟 `YueKey.exe`。儲存設定會套用至各平台的 Rime 設定。

Overview, Typing, Voice, and Advanced share one Slint definition. Run `quick-hk configure` on Linux or open `YueKey.exe` on Windows. Saving applies settings to the platform's Rime profile.

![Slint 總覽 · Slint Overview](docs/images/slint-overview.png)

![Slint 輸入設定 · Slint Typing settings](docs/images/slint-typing.png)

舊 GTK 及 Windows 介面截圖保留於[圖片紀錄](docs/images/README.md)，僅代表舊版本。

Earlier GTK and Windows captures remain in the [image record](docs/images/README.md) as historic references.

## 安裝 · Install

| 系統與 CPU · OS and CPU | 0.6.9 安裝檔 · Installer |
| --- | --- |
| Ubuntu / Kubuntu 26.04 amd64 | `yuekey_0.6.9-1_amd64.deb` |
| Ubuntu / Kubuntu 26.04 arm64 | `yuekey_0.6.9-1_arm64.deb` |
| Windows x64 | `YueKey-0.6.9-windows-x64-setup.exe` |
| Windows x86 | `YueKey-0.6.9-windows-x86-setup.exe` |
| Windows 11 ARM64 | `YueKey-0.6.9-windows-arm64-setup.exe` |

Linux DEB 包含 CPU 語音模型及原生執行環境，APT 處理系統依賴。Windows 包含小狼毫及原生語音執行環境，首次啟用語音時下載模型。Windows 亦提供 ZIP。

Linux DEBs include speech models and the native CPU runtime. APT resolves system dependencies. Windows includes Weasel and the native speech runtime, and downloads models on first speech setup. Portable Windows ZIPs are also built.

<a id="get-started"></a>
### Ubuntu 及 Kubuntu · Ubuntu and Kubuntu

由 [Releases](https://github.com/angusleung-armitage/YueKey/releases) 下載適合架構的檔案並核對 `SHA256SUMS`，然後執行：

Download the matching architecture and verify `SHA256SUMS`, then run:

```bash
sudo apt install ./yuekey_0.6.9-1_$(dpkg --print-architecture).deb
quick-hk setup
quick-hk configure
```

GNOME 可指定 `--frontend ibus`，KDE 可指定 `--frontend fcitx5`。在桌面輸入法設定加入 Rime，選擇港式速成。首次載入原生插件及桌面擴充功能的步驟見[安裝指南](docs/INSTALL.md)。

Use `--frontend ibus` for GNOME or `--frontend fcitx5` for KDE. Add Rime in desktop input settings and select 港式速成. Follow the [installation guide](docs/INSTALL.md) to load native plugins and desktop extensions.

### Windows

執行 setup EXE，允許小狼毫引擎及鍵盤圖示元件所需的管理員提示。開啟 YueKey，在總覽確認部署狀態，再以 Win+Space 選小狼毫。詳見 [Windows 指南](docs/WINDOWS.md)。

Run the setup EXE and approve administrator prompts for Weasel and the keyboard icon component. Open YueKey, check deployment on Overview, and select Weasel with Win+Space. See the [Windows guide](docs/WINDOWS.md).

<a id="dictation"></a>
## 廣東話語音 · Cantonese dictation

先在語音頁啟用功能。完成未確認的速成碼，點選一般文字欄，連按兩次左 Ctrl 開始，再連按兩次停止並插入文字。Esc、切換欄位或其他打字鍵會取消。每次最多兩分鐘。

Enable speech on the Voice page. Finish pending composition and focus a normal text field. Double-tap Left Ctrl to start, then double-tap again to stop and insert. Esc, a field change, or other typing cancels. Each recording lasts up to two minutes.

如左 Ctrl 已作中英切換，語音使用右 Ctrl。密碼、私密及無法識別的欄位不支援語音。辨識可能出錯，實機麥克風及各應用程式仍需驗證。

If Left Ctrl switches language, speech uses Right Ctrl. Password, private, and unidentifiable fields are excluded. Recognition can make mistakes. Hardware microphones and individual applications still need validation.

## 開發及測試 · Build and test

在專案根目錄使用 Ubuntu 26.04 開發容器：

Use the Ubuntu 26.04 development container from the repository root:

```bash
docker build -f Dockerfile.dev -t quick-hk-dev:26.04 .
docker run --rm --init --user "$(id -u):$(id -g)" \
	-v "$PWD:/work" quick-hk-dev:26.04 make test packages
```

首次建置需要網絡下載鎖定的原始資料、Rust 依賴、語音執行環境及模型。產物存於 `dist/`。完整開發、Windows 建置及 CI 指令見[開發指南](docs/DEVELOPING.md)。

The first build downloads pinned data, Rust dependencies, runtime libraries, and models. Packages go into `dist/`. See the [development guide](docs/DEVELOPING.md) for Windows builds and CI checks.

## 私隱與診斷 · Privacy and diagnostics

打字、學習及語音辨識在本機進行。錄音及待插入逐字稿只在記憶體暫存，不會寫入記錄檔。安裝、系統依賴及明確的模型準備步驟需要網絡。

Typing, learning, and recognition run locally. Audio and pending transcripts stay in memory and are not logged. Installation, system dependencies, and explicit model setup need network access.

```bash
quick-hk doctor --frontend ibus --json
quick-hk dictation status --json
```

KDE 把 `ibus` 改為 `fcitx5`。回報問題時附上系統、桌面、程式名稱及重現步驟，分享前檢查個人路徑。

On KDE, replace `ibus` with `fcitx5`. Include the OS, desktop, application, and reproduction steps in reports. Review personal paths before sharing diagnostics.

## 授權與鳴謝 · License and credits

原創程式碼、文件及美術採 MIT。Slint 使用其 Royalty-free 2.0 授權，進階頁含 `AboutSlint` 鳴謝。字典、小狼毫、語音模型及執行環境各自保留原有授權，並非全部 MIT。

Original code, documentation, and artwork use MIT. Slint uses its Royalty-free 2.0 license, with `AboutSlint` attribution on Advanced. Dictionaries, Weasel, models, and runtime libraries retain their own terms.

[MIT](LICENSE) · [第三方來源 · Attribution](THIRD_PARTY.md) · [架構 · Architecture](docs/architecture.md) · [驗證範圍 · Validation](docs/compatibility.md) · [發行流程 · Releasing](docs/RELEASING.md)
