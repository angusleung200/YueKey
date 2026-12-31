# 建置與測試 · Build and test

在專案根目錄執行以下指令。`rust-toolchain.toml` 鎖定 Rust 1.101.0，`Cargo.lock` 鎖定依賴。Slint 與 `slint-build` 均鎖定 1.19.1。Python 原始碼保留作歷史參考，現行建置及執行環境使用 Rust。

Run these commands from the repository root. `rust-toolchain.toml` pins Rust 1.101.0, and `Cargo.lock` pins dependencies. Slint and `slint-build` are pinned to 1.19.1. Python sources remain as historical reference. Current builds and runtime use Rust.

## Ubuntu 26.04

安裝 Docker，然後建置與主機架構相同的套件。容器包含原生 Rime、Fcitx5、字型、Slint 視窗系統依賴及 Rust 工具鏈。首次建置需網絡。

Install Docker, then build for the host architecture. The container supplies native Rime, Fcitx5, fonts, Slint window-system dependencies, and Rust. The first build needs network access.

```bash
docker build --build-arg BUILD_UID="$(id -u)" --build-arg BUILD_GID="$(id -g)" -f Dockerfile.dev -t quick-hk-dev:26.04 .
docker run --rm --init --user "$(id -u):$(id -g)" \
	-v "$PWD:/work" quick-hk-dev:26.04 make test packages
```

若 Docker bridge 無法連接來源，可按本機網絡設定加入 `--network host`。Docker 只用於開發及建置，安裝後不需要。

If the Docker bridge cannot reach download sources, use `--network host` where your network permits it. Installed YueKey does not need Docker.

| 指令 · Command | 產物或檢查 · Output or check |
| --- | --- |
| `make fetch` | 核對並下載 `data/sources.lock.json` 的來源。Verify and fetch pinned data. |
| `make data` | 產生字典、TSV 及 `coverage.json`，核對固定參考。Generate and check dictionary data. |
| `make all` | 建置預測資料庫、原生插件、Rust CLI 及語音程式。Build prediction data, native plugins, CLI, and worker. |
| `make speech` | 下載及核對模型與原生執行環境，測試靜音及公開 WAV。Stage native CPU speech and check silence and a public WAV. |
| `make test` | 執行 Rust、實際 librime、原生語音、C++、D-Bus 及 Slint 圖片檢查。Run Rust, real librime, native speech, C++, D-Bus, and Slint capture checks. |
| `make packages` | 於 `dist/` 產生本機架構 DEB 及套件檢查碼。Build the native DEB and package checksums. |
| `cargo xtask source` | 於 `dist/` 產生對應原始碼封存檔。Create the corresponding source archive. |

`make test` 已包含 `make all` 及 `make speech`。`make packages` 不會安裝套件。原始碼封存使用 `git ls-files`，須在已追蹤所有交付檔案的 checkout 執行。

`make test` includes `make all` and `make speech`. `make packages` does not install anything. Source archives use `git ls-files`. Run the archive task from a checkout that tracks every delivery file.

CI 另執行以下檢查。套件測試須在可丟棄的 root 容器內執行，會安裝及移除系統套件。

CI also runs the checks below. Package tests require a disposable root container and install and remove system packages.

```bash
cargo clippy --release --locked --workspace --all-targets -- -D warnings
node desktop/gnome/test-extension.cjs
node desktop/gnome/test-dictation.cjs
docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/work:ro" \
	quick-hk-dev:26.04 lintian --tag-display-limit 0 dist/*.deb
docker run --rm --init --network host -v "$PWD:/work:ro" \
	quick-hk-dev:26.04 target/release/examples/test_packages --with-desktops
```

前兩個 Node 檢查可在主機執行；Clippy 在開發容器內執行。最小容器沒有 Node。只需檢查 Rust 單元及合約時，可在容器執行 `cargo test --release --locked --workspace`；忽略的引擎及語音整合測試仍須另跑，不能把略過當成通過。

Run the Node checks on the host and Clippy inside the development container. The minimal container does not include Node. For Rust unit and contract checks, run `cargo test --release --locked --workspace` in the container. Ignored engine and speech integration tests still need their separate runs. A skip is not a pass.

Slint 檢查使用隔離設定，圖片輸出至 `build/ui/` 及 `build/ui-2x/`。開發時以 `target/release/quick-hk configure` 開啟介面；真正部署及語音整合依賴已安裝的資料及原生元件。

Slint checks use isolated settings and write images to `build/ui/` and `build/ui-2x/`. Open the development UI with `target/release/quick-hk configure`. Real deployment and speech integration require installed data and native components.

<a id="windows"></a>
## Windows

先在上述 Linux 環境執行 `make data` 及 `cargo xtask windows-data`。將 `build/windows-data/` 複製到 Windows checkout 的相同位置。此步需要 `binutils-mingw-w64-i686`，開發容器已包含。

In the Linux environment above, run `make data` and `cargo xtask windows-data`. Copy `build/windows-data/` to the same location in the Windows checkout. This step needs `binutils-mingw-w64-i686`, which the container includes.

Windows 需要 rustup、Visual Studio C++ 建置工具及 Windows SDK、CMake 和 Inno Setup 6。使用與目標相容的 MSVC 建置環境。以下 PowerShell 以 x64 為例：

Windows needs rustup, Visual Studio C++ build tools with the Windows SDK, CMake, and Inno Setup 6. Use an MSVC build environment compatible with the target. This PowerShell example builds x64:

```powershell
$target = 'x86_64-pc-windows-msvc'
rustup target add $target
cargo build --locked --release --target $target -p yuekey-windows -p yuekey-speech -p xtask
cargo test --locked --release --target $target -p yuekey-windows -p yuekey-core -p yuekey-speech -p yuekey-ui
cargo build --locked --release --target $target -p yuekey-windows --examples
& "target/$target/release/xtask.exe" windows
```

| 架構 · Architecture | Rust target |
| --- | --- |
| x64 | `x86_64-pc-windows-msvc` |
| x86 | `i686-pc-windows-msvc` |
| ARM64 | `aarch64-pc-windows-msvc` |

`xtask windows` 依 `xtask.exe` 的編譯目標選擇架構。它核對小狼毫及語音執行環境、建置 PortAudio、收集授權、檢查套件內容，並於 `dist/` 產生 EXE 及 ZIP。不要只改產物檔名。

`xtask windows` selects architecture from the compiled target of `xtask.exe`. It verifies Weasel and speech libraries, builds PortAudio, collects notices, audits package contents, and writes an EXE and ZIP to `dist/`. Renaming an output does not change its architecture.

安裝測試會安裝及移除程式，只在可丟棄 Windows VM 執行。命令及 ARM64 小狼毫 x64 測試程式的建置方式見 [CI 工作流程](../.github/workflows/ci.yml)。測試不會開啟麥克風。

Installer tests install and remove applications. Run them only in a disposable Windows VM. See the [CI workflow](../.github/workflows/ci.yml) for commands and the ARM64 job's x64 Weasel test build. These tests do not open a microphone.

## GitHub Actions

`typing-data` 核對字典並準備 Windows 資料。Ubuntu 矩陣在 amd64 及 arm64 runner 的 Ubuntu 26.04 容器建置。Windows 矩陣使用 x64、x86 及 ARM64 MSVC 目標。Windows 工作等候共用資料完成。

`typing-data` verifies dictionary inputs and prepares Windows data. The Ubuntu matrix builds in Ubuntu 26.04 containers on amd64 and arm64 runners. The Windows matrix uses x64, x86, and ARM64 MSVC targets and waits for shared data.

Push、PR 及手動執行會產生測試產物；相符版本標籤才進入發行步驟。CI 定義及測試結果是兩回事。請在回報中附上實際 revision、指令及結果。

Pushes, PRs, and manual runs produce test artifacts. Matching version tags enter the release job. Workflow definitions are separate from test results. Report the revision, command, and actual outcome.

[架構](architecture.md) · [驗證範圍](compatibility.md) · [發行程序](RELEASING.md) · [第三方授權](../THIRD_PARTY.md)
