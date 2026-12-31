# 發行 · Releasing YueKey

Push 至 `main`、pull request 及手動執行會建置 Rust、Slint 及原生語音套件。Windows 工作等候共用字典核對。只有版本標籤可觸發發佈。

Pushes to `main`, pull requests, and manual runs build Rust, Slint, and native speech packages. Windows waits for shared dictionary verification. Only version tags can publish.

## 準備版本 · Prepare the version

1. 同步 `VERSION`、各 crate 及 `xtask` 的 `Cargo.toml`、`Cargo.lock`、`CMakeLists.txt`、schema 資料版本及文件範例。此遷移維持 0.6.9，不要僅為換語言增加版本。<br>
   Keep `VERSION`, crate and `xtask` manifests, `Cargo.lock`, `CMakeLists.txt`, schema data versions, and documentation examples consistent. This migration retains 0.6.9. Changing implementation language alone does not change the version.
2. 更新 `docs/RELEASE.md`，只記錄實際功能及已執行的驗證。保留歷史結果的版本及日期。<br>
   Update `docs/RELEASE.md` with the actual scope and executed validation. Keep revision and date context for historic results.
3. 依[開發指南](DEVELOPING.md)建置及測試。檢查 Linux amd64、arm64 及 Windows x64、x86、ARM64 的實際工作流程結果。<br>
   Build and test with the [development guide](DEVELOPING.md). Inspect actual results for both Linux and all three Windows targets.
4. 核對授權及對應字典來源封存。Slint 進階頁的 `AboutSlint` 鳴謝須保留。<br>
   Check licenses and the corresponding dictionary source archive. Retain `AboutSlint` attribution on Advanced.

不再以 Python、pip、PyInstaller 或舊 `tools/*.py` 建置發行產物。舊 Python 檔案是歷史原始碼，原生套件 audit 會拒絕 Python 執行環境及程式檔案。

Release builds use Rust `xtask` rather than Python packaging tools. Old Python files remain historical source. Native package audits reject Python runtimes and program files.

## 版本標籤 · Version tags

先提交完整交付檔案，再建立與 `VERSION` 完全相符的 `v` 前綴標籤。`cargo xtask source` 只封存 Git 追蹤檔案及核對過的 `build/sources/` 資料。

Commit all delivery files before creating the `v`-prefixed tag that matches `VERSION`. `cargo xtask source` archives Git-tracked files and verified inputs under `build/sources/`.

標籤會啟動公開發佈。只在決定發行時推送標籤，不要移動已發佈版本的標籤以覆蓋套件。

Pushing the tag starts publication. Push it only when releasing. Do not move an existing published version tag to replace packages.

## 工作流程產物 · Workflow outputs

`typing-data` 準備共用資料。兩個 Ubuntu 工作在 26.04 容器執行 `make test packages`、Clippy、套件測試及 Lintian；amd64 另建置來源封存。Windows 三個目標建置原生執行檔、EXE 及 ZIP，並在可丟棄 VM 執行安裝及移除測試。

`typing-data` prepares shared data. Both Ubuntu jobs run `make test packages`, Clippy, package checks, and Lintian in 26.04 containers. amd64 also builds the source archive. Three Windows targets build native executables, EXEs, and ZIPs and run installer checks in disposable VMs.

發行工作等候矩陣成功，核對標籤、合併產物，並以 `cargo xtask checksums` 要求完整的檔案集合：

The release job waits for the matrix, checks the tag, merges artifacts, and uses `cargo xtask checksums` to require the complete file set:

- 兩個 DEB：amd64、arm64。Two DEBs for amd64 and arm64.
- 三組 EXE 及 ZIP：x64、x86、ARM64。Three EXE and ZIP pairs.
- `YueKey-<VERSION>-source.tar.gz`。
- `SHA256SUMS`。

只有發行工作有 `contents: write`。它拒絕覆蓋已公開的 Release，建立或更新草稿、上載產物，再公開。PR 不會發佈。免費匿名下載須使用公開的 GitHub repository。

Only the release job has `contents: write`. It refuses to overwrite an already published release, creates or updates a draft, uploads artifacts, and publishes. PRs cannot publish. Anonymous downloads require a public GitHub repository.

Windows 的穩定 `AppId` 須保留以支援升級。移除程式須保留模型、學習及共用小狼毫元件。測試不會開啟麥克風，不能宣稱完整桌面或實機音訊已驗證。

Keep the Windows `AppId` stable for upgrades. Uninstall must preserve models, learning, and shared Weasel components. Automated tests do not open a microphone and cannot establish full desktop or hardware audio validation.

[CI 定義 · CI definition](../.github/workflows/ci.yml) · [第三方通知 · Third-party notices](../THIRD_PARTY.md) · [驗證紀錄 · Validation record](compatibility.md)
