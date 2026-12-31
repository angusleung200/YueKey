# 實作與邊界 · Implementation and boundaries

YueKey 的 Rust workspace 共用設定、Rime 資料及 Slint 介面，保留各桌面的原生輸入法整合。產品名稱為粵鍵，Linux 指令沿用 `quick-hk`，Rime 方案沿用港式速成，版本維持 0.6.9。

The Rust workspace shares settings, Rime data, and the Slint interface while retaining native desktop input integration. The product is YueKey, the Linux command remains `quick-hk`, and the Rime scheme remains 港式速成. The version stays 0.6.9.

## Workspace

| 元件 · Component | 責任 · Responsibility |
| --- | --- |
| `crates/yuekey-core` | 設定驗證、嚴格 Rime YAML 處理、共用 schema patch。Settings validation, strict Rime YAML, shared schema patches. |
| `crates/yuekey-ui` | `ui/main.slint` 四頁設定及共用 Rust UI 模型。Shared four-page Slint interface and Rust UI model. |
| `crates/yuekey-linux` | 備份部署、IBus 及 Fcitx5、D-Bus 語音服務、Linux UI backend。Deployment, frontends, speech service, Linux UI backend. |
| `crates/yuekey-cli` | `quick-hk` 指令入口。Linux CLI entry point. |
| `crates/yuekey-windows` | `YueKey.exe`、小狼毫部署、Win32 輸入及 UI Automation。Windows app, Weasel deployment, Win32 input, and UI Automation. |
| `crates/yuekey-speech` | 原生 worker、模型下載、sherpa-onnx C API、OpenCC 文字轉換。Native worker, verified downloads, speech C API, text conversion. |
| `xtask` | 字典、執行環境、套件、授權收集、來源封存及檢查碼。Data, runtime staging, packages, notices, source archive, checksums. |
| `native/`, `vendor/librime-predict` | C++ Rime 部署、預測及語音橋接。Native Rime deployment, prediction, and dictation bridges. |
| `desktop/gnome`, `desktop/fcitx5` | GNOME 擴充功能及 Fcitx5 外觀與桌面資源。Desktop extensions and frontend assets. |

`Cargo.lock` 鎖定 Rust 依賴，Slint 使用 winit backend 及 software renderer。`slint-build` 在建置時編譯 `main.slint`。各平台 backend 執行耗時工作並將狀態傳回共用介面。

`Cargo.lock` pins Rust dependencies. Slint uses the winit backend and software renderer. `slint-build` compiles `main.slint` at build time. Platform backends perform longer tasks and return state to the shared interface.

## 字典與部署 · Data and deployment

`xtask fetch` 核對 `data/sources.lock.json` 的下載檔案。`xtask data` 產生速成首尾碼、香港補充字、廣東話詞頻及續字 TSV。`xtask check-data` 與固定參考資料比較，CMake 建置原生預測資料庫工具及插件。

`xtask fetch` verifies downloads against `data/sources.lock.json`. `xtask data` produces first-and-last Quick codes, HK mappings, Cantonese frequencies, and continuation TSV data. `xtask check-data` compares pinned references. CMake builds native prediction tools and plugins.

Rime 負責候選字、Unicode、個人學習及確認文字。Linux 使用原生預測插件，Windows 以共用 TSV 產生 Lua 續字資料。續字只顯示在清單，確認後才插入文字。

Rime owns candidates, Unicode, learning, and commits. Linux uses the native prediction plugin. Windows generates Lua continuation data from the shared TSV. Continuations enter the text field only after selection.

Rust 部署先驗證設定及備份，再寫入使用者設定。移除依安裝 hash 還原未變更的檔案，保留後來修改及學習資料。IBus、Fcitx5 及 Weasel 各自管理輸入欄位及候選窗，Slint 設定窗不取代輸入法候選窗。

Rust deployment validates settings and backups before profile changes. Removal uses installed hashes to restore unchanged managed files while preserving later edits and learning. IBus, Fcitx5, and Weasel own input contexts and candidate windows. The Slint window edits settings.

## 本機語音 · Local speech

原生 `yuekey-speech` worker 透過 JSON 訊息與控制器通訊。Linux 透過 PipeWire 收音，Windows 透過原生 PortAudio。sherpa-onnx C API 執行 SenseVoice Small Yue INT8、Silero VAD 及 CT-Transformer，並以 OpenCC 轉換香港繁體字。模型只用 CPU。

The native `yuekey-speech` worker exchanges JSON messages with its controller. Linux captures through PipeWire and Windows through native PortAudio. The sherpa-onnx C API runs SenseVoice Small Yue INT8, Silero VAD, and CT-Transformer. OpenCC converts HK Traditional text. Models use the CPU provider.

Linux 控制器使用 session D-Bus。GNOME 擴充功能檢查焦點並提供提示，Rime 插件在原輸入 context 插入文字。Fcitx5 插件在自己的 event loop 驗證並插入文字。Windows 以 UI Automation 驗證欄位，使用 Unicode SendInput 插入一次。

Linux uses session D-Bus. The GNOME extension guards focus and shows recording state. The Rime plugin commits into the original input context. Fcitx5 validates and commits on its event loop. Windows validates controls through UI Automation and inserts one Unicode SendInput batch.

焦點、按鍵、取消及欄位安全資訊會限制可接受的結果。密碼及無法識別的欄位不支援語音。錄音及待插入文字只在記憶體暫存。沒有剪貼簿後備輸入方式。

Focus, input activity, cancellation, and secure-field metadata constrain result delivery. Password and unidentifiable fields are excluded. Audio and pending text stay in memory. There is no clipboard fallback.

模型、執行環境版本及 SHA-256 在 `crates/yuekey-speech/src/assets.rs` 鎖定。Linux DEB 包含模型及共享函式庫，Windows 首次準備語音時下載模型。交付套件的 audit 拒絕 Python 原始碼、位元碼及 frozen-runtime 元件。

`crates/yuekey-speech/src/assets.rs` pins runtime versions and hashes. Linux DEBs include models and shared libraries. Windows downloads models during first speech setup. Distribution audits reject Python source, bytecode, and frozen-runtime components.

## 建置與驗證 · Builds and validation

GitHub Actions 定義共用資料、兩個 Linux 架構及三個 Windows 架構的檢查。版本標籤匹配 `VERSION` 且矩陣完成後，發行工作核對完整產物及檢查碼。工作流程定義不代表已通過驗證。

GitHub Actions defines shared-data checks, two Linux targets, and three Windows targets. After the matrix succeeds, a tag matching `VERSION` permits release assembly and checksum verification. Workflow configuration does not establish a passing result.

[開發指令 · Development](DEVELOPING.md) · [驗證範圍 · Validation](compatibility.md) · [授權 · Licenses](../THIRD_PARTY.md)
