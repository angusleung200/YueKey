# 粵鍵下載網站

網站用繁體中文介紹港式速成同離線廣東話語音輸入。下載連結直接指向 [GitHub 最新正式版](https://github.com/angusleung200/YueKey/releases/latest)。訪客可以自行揀版本，唔使登入。瀏覽器只會喺本機判斷平台同處理器，唔會自動開始下載。

## 本機預覽

用 Node.js 22 或更新版本、GitHub CLI，喺專案根目錄執行以下指令。唔需要安裝網站依賴。

```bash
node --test website/test.mjs
gh api repos/angusleung200/YueKey/releases/latest | node website/build.mjs
npx --yes serve target/pages
```

用瀏覽器開啟終端機顯示嘅本機網址。輸出喺 `target/pages/`，包括網頁、插畫、程式圖示、設定截圖、網站地圖同 `latest.json`。

## 部署

1. 管理員到 [Settings → Pages](https://github.com/angusleung200/YueKey/settings/pages)，將 **Source** 設為 **GitHub Actions**。
2. 到[粵鍵下載網站工作流程](https://github.com/angusleung200/YueKey/actions/workflows/pages.yml)，揀 **Run workflow** 同 `main`。
3. 確認 `deploy` 成功，然後開啟 [https://angusleung200.github.io/YueKey/](https://angusleung200.github.io/YueKey/)。

之後更新 `main` 嘅網站檔案或發佈正式版，工作流程會自動重建網站。建置時會核對兩個 DEB、三個 EXE、三個 ZIP、原始碼同檢查碼。若缺少檔案、上載未完成或下載網址唔符合版本，流程會停止，保留上次成功部署嘅網頁。

網站試打區按全新設定嘅預設次序示範七個字同標點，唔會讀取個人字典。實際選字次序可能會隨學習記錄改變。
