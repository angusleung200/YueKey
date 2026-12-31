import { repo, site } from './release.mjs';

const paths = {
  download: 'M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  external: 'M6 18 18 6M7 6h11v11',
  arrow: 'M4 12h16m-6-6 6 6-6 6',
  down: 'M6 9l6 6 6-6',
  keyboard: 'M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2ZM6 9h.2M10 9h.2M14 9h.2M18 9h.2M6 12h.2M10 12h.2M14 12h.2M18 12h.2M8 15h8',
  mic: 'M9 5a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0ZM5 10v2a7 7 0 0 0 14 0v-2M12 19v3M9 22h6',
  shield: 'M12 2 3.8 5.4v6.1C3.8 16.3 8 20 12 22c4-2 8.2-5.7 8.2-10.5V5.4ZM8.5 12l2.5 2.5 4.7-5',
  menu: 'M3 6h18M3 12h18M3 18h18',
  close: 'M5 5l14 14M19 5 5 19',
  reset: 'M3 10a9 9 0 1 1 2 8M3 4v6h6',
  check: 'm4 12 5 5L20 6',
  github: 'M9 22v-3.5c-4 1.5-4-2-6-2.5m12 6v-3.8c0-1-.3-1.7-.8-2.2 3-.3 6.3-1.4 6.3-6.4a5 5 0 0 0-1.4-3.5 4.9 4.9 0 0 0-.2-3.5S17.8 2.2 15.4 4a12.3 12.3 0 0 0-6.8 0C6.2 2.2 5.1 2.6 5.1 2.6a4.9 4.9 0 0 0-.2 3.5A5 5 0 0 0 3.5 9.6c0 5 3.3 6.1 6.3 6.4-.5.5-.8 1.2-.8 2.2',
  windows: 'M3 5l18-3v20L3 19ZM11 4v16M3 12h18',
  ubuntu: 'M12 5a7 7 0 0 0-6.7 5m0 4A7 7 0 0 0 14 18.7M17.5 16.5a7 7 0 0 0 0-9M4 12a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0ZM18 4a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0ZM18 20a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z',
};

function icon(name) {
  return `<svg aria-hidden="true" class="icon ${name}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[name]}"/></svg>`;
}

function platform(os, title, info, guide, files) {
  const format = os === 'windows' ? 'EXE' : 'DEB';
  return `<section class="package" id="${os}" aria-labelledby="${os}-title">
    <div class="package-head">
      <h3 id="${os}-title">${icon(os)}${title}</h3>
      <a class="text-link" href="${guide}">安裝指南 ${icon('external')}</a>
    </div>
    <p>${info}</p>
    <ul>${files.map(({arch, label, installer, zip}) => {
      const name = arch === 'arm64' ? 'ARM64' : arch;
      return `<li data-arch="${arch}">
        <div><strong>${name}</strong><span class="suggested" hidden>建議版本</span><small>${label}</small></div>
        ${zip ? `<a class="zip" href="${zip.url}" aria-label="下載 Windows ${name} 免安裝版 ZIP，${zip.size}">ZIP ${icon('download')}</a>` : ''}
        <a class="file" href="${installer.url}" aria-label="下載 ${title} ${name} ${format}，${installer.size}">${icon('download')}${format} <small>${installer.size}</small></a>
      </li>`;
    }).join('')}</ul>
  </section>`;
}

export function render(release) {
  const { tag, version, windows, ubuntu, notes, checksums, source } = release;
  const docs = `${repo}/blob/${tag}/docs`;
  const title = '粵鍵 YueKey｜港式速成・離線廣東話語音輸入';
  const description = '免費下載粵鍵，用港式速成打香港字，或者直接講廣東話。支援 Windows、Ubuntu 同 Kubuntu，打字同語音辨識都喺本機處理。';
  const brand = `<a class="brand" href="#top"><img src="./icon.png" width="42" height="42" alt="">粵鍵 <span>YueKey</span></a>`;
  const faq = [
    ['點揀啱自己部電腦嘅版本？', 'Windows 可以喺「設定 → 系統 → 關於」睇系統類型。一般 Intel 或 AMD 64 位元電腦揀 x64，ARM 處理器揀 ARM64，32 位元 Windows 揀 x86。Ubuntu 或 Kubuntu 可以喺終端機執行 <code>dpkg --print-architecture</code>，按結果揀 amd64 或 arm64。'],
    ['點樣改候選字大小同排列？', 'Windows 開啟粵鍵，Linux 執行 <code>quick-hk configure</code>。喺「輸入」頁調整字體大小、每頁字數同橫排或直排，再撳「儲存並套用」。<a href="./settings.png"><img class="settings" src="./settings.png" width="960" height="700" loading="lazy" alt="放大查看粵鍵嘅候選字設定"></a>'],
    ['安裝之後，點切換到港式速成？', `Windows 開啟粵鍵，喺「總覽」確認已設定速成，再按 <kbd>Win</kbd> + <kbd>Space</kbd> 揀小狼毫。Ubuntu 安裝後執行 <code>quick-hk setup</code>，再喺鍵盤設定加入「中文（Rime）」。Kubuntu 用戶請喺 Fcitx 5 設定加入 Rime。詳情睇 <a href="${docs}/WINDOWS.md">Windows 指南</a> 或 <a href="${docs}/INSTALL.md">Linux 指南</a>。`],
    ['點樣用廣東話語音輸入？', '喺「語音」頁啟用功能，揀好咪高峰，再點選文字欄。連按兩次左 <kbd>Ctrl</kbd> 開始講，再連按兩次就會輸入文字。每次最長兩分鐘，按 <kbd>Esc</kbd> 可以取消。如果左 Ctrl 用嚟切換中英文，就改用右 Ctrl。'],
    ['語音輸入要上網嗎？', 'Windows 首次啟用會下載約 302 MB 語音模型。Ubuntu 同 Kubuntu 安裝包已經包括模型。準備好之後，唔使上網都可以用。粵鍵唔會上載錄音或儲存逐字稿，亦唔會喺密碼欄啟動語音。'],
    ['由舊版升級，會唔會冇咗選字記錄？', '粵鍵會沿用原有設定、學習資料同備份。Windows 請先關閉粵鍵再執行安裝檔。Ubuntu 同 Kubuntu 裝好新版 DEB 後，用一般使用者身份執行 <code>quick-hk setup</code>。'],
    ['點解 Windows 會顯示安全提示？', `Windows 安裝檔未經程式碼簽署。請由 <a href="${notes}">GitHub 正式發行頁</a>下載，並按<a href="${docs}/WINDOWS.md">安裝指南</a>核對 <a href="${checksums}">SHA-256 檢查碼</a>。安裝小狼毫或鍵盤圖示時，系統可能要求管理員權限。`],
  ];
  return `<!doctype html>
<html lang="zh-HK">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${title}</title>
  <meta name="description" content="${description}">
  <meta name="theme-color" content="#faf7ef">
  <link rel="canonical" href="${site}">
  <link rel="sitemap" type="application/xml" href="${site}sitemap.xml">
  <link rel="icon" href="./icon.png" type="image/png">
  <meta property="og:title" content="${title}">
  <meta property="og:description" content="${description}">
  <meta property="og:url" content="${site}">
  <meta property="og:type" content="website">
  <meta property="og:locale" content="zh_HK">
  <meta property="og:image" content="${site}settings.png">
  <meta property="og:image:alt" content="粵鍵嘅輸入設定">
  <meta name="twitter:card" content="summary_large_image">
  <link rel="stylesheet" href="./style.css">
  <script type="module" src="./site.mjs"></script>
  <script type="application/ld+json">${JSON.stringify({
    '@context': 'https://schema.org', '@type': 'SoftwareApplication', name: '粵鍵 YueKey',
    description, url: site, inLanguage: 'zh-HK', applicationCategory: 'UtilitiesApplication',
    operatingSystem: 'Windows, Ubuntu 26.04, Kubuntu 26.04', softwareVersion: version,
    downloadUrl: site + '#downloads', screenshot: site + 'settings.png', image: site + 'icon.png',
    isAccessibleForFree: true, offers: { '@type': 'Offer', price: 0, priceCurrency: 'HKD' },
  })}</script>
</head>
<body id="top">
  <a class="skip" href="#downloads">跳至下載區</a>
  <header>
    <div class="wrap bar">
      ${brand}
      <nav id="nav" aria-label="主選單">
        <a href="#features">功能特色</a><a href="#try">試打速成</a><a href="#downloads">下載</a><a href="#faq">常見問題</a>
      </nav>
      <a class="source-link" href="${repo}" aria-label="GitHub 原始碼">${icon('github')}<span>GitHub</span>${icon('external')}</a>
      <button id="menu" aria-controls="nav" aria-expanded="false" aria-label="選單" hidden>${icon('menu')}${icon('close')}</button>
    </div>
  </header>
  <main>
    <section class="hero" aria-labelledby="headline">
      <img class="art" src="./harbour.webp" alt="" fetchpriority="high" width="1984" height="793">
      <div class="wrap intro">
        <a class="release" href="${notes}"><span>${tag}</span> 最新版本 ${icon('external')}</a>
        <h1 id="headline">想打就打，<br>想講就講<span>。</span></h1>
        <p>用港式速成打香港字，或者直接講廣東話。<br>免費開源，離線都用得。</p>
        <div class="actions">
          <a class="button primary" id="primary" href="#downloads">${icon('download')}<span>下載粵鍵</span></a>
          <a class="button secondary" href="#try">${icon('keyboard')}試打速成</a>
        </div>
        <div class="availability"><span id="availability">Windows · Ubuntu · Kubuntu</span>
          <a class="text-link" href="#downloads">所有版本 ${icon('down')}</a>
        </div>
      </div>
    </section>
    <section class="wrap benefits" id="features" aria-label="功能特色">
      <article>${icon('keyboard')}<div><h2>地道港式速成</h2><p>嘅、喺、冇、𨋢都打到。粵鍵會記住你嘅選字習慣，常用字排得更前。</p></div></article>
      <article>${icon('mic')}<div><h2>講廣東話，出繁體字</h2><p>連按兩次 Ctrl 開始講，再按兩次就輸入。仲可以自動加標點。</p></div></article>
      <article>${icon('shield')}<div><h2>離線處理，保障私隱</h2><p>語音辨識只用電腦嘅 CPU，唔使開帳戶，亦唔會上載錄音。</p></div></article>
    </section>

    <section id="try" tabindex="-1" class="wrap practice" aria-labelledby="try-title">
      <div>
        <h2 id="try-title">試打速成<span>。</span></h2>
        <p>揀一個字，再跟住提示逐個撳。<br>可以用鍵盤，亦可以直接點按。</p>
        <div id="targets" aria-label="揀字練習" role="group"></div>
        <a class="text-link" href="${docs}/PUNCTUATION.md">睇完整標點碼表 ${icon('external')}</a>
      </div>
      <div class="trainer" tabindex="0" role="group" aria-label="速成練習區" aria-describedby="prompt">
        <div class="keys" id="keys"></div>
        <p role="status" id="prompt">輸入 H、I，再按 1 選「我」。</p>
        <button class="again" aria-label="重新試打" title="重新試打" hidden>${icon('reset')}</button>
        <noscript><p>輸入 O、F、2 選「你」，V、D、1 選「好」。</p></noscript>
      </div>
    </section>

    <section id="downloads" class="download-section" aria-labelledby="download-title">
      <div class="wrap">
        <div class="section-title"><h2 id="download-title">下載粵鍵<span>。</span></h2>
          <a class="text-link" href="${notes}">${tag} 更新內容 ${icon('external')}</a>
        </div>
        <p>按電腦系統同處理器選擇。<a href="#choose">點揀版本？</a></p>
        <div class="packages">
          ${platform('windows', 'Windows', 'Windows 10 版本 2004 或以上。首次使用建議揀 EXE，亦可下載免安裝 ZIP。', docs + '/WINDOWS.md', windows)}
          ${platform('ubuntu', 'Ubuntu / Kubuntu', '適用於 26.04。支援 GNOME（IBus）同 KDE（Fcitx5），已包離線語音模型。', docs + '/INSTALL.md', ubuntu)}
        </div>
        <div class="extras"><span>Windows 安裝檔未經簽署，請先核對檢查碼。</span>
          <a href="${checksums}">SHA-256 檢查碼 ${icon('download')}</a><a href="${source}">原始碼 ${icon('download')}</a>
        </div>
      </div>
    </section>
    <section class="wrap faq" id="faq" aria-labelledby="faq-title">
      <div><h2 id="faq-title">常見問題<span>。</span></h2><a href="${repo}/issues" class="text-link">回報問題 ${icon('external')}</a></div>
      <div>${faq.map(([question,answer],i)=>`<details${i===0?' id="choose"':''}>
        <summary>${question}${icon('down')}</summary><p>${answer}</p>
      </details>`).join('')}</div>
    </section>
  </main>
  <footer><div class="wrap">
    ${brand}
    <div><a href="${docs}/INSTALL.md">Linux 安裝指南</a><a href="${docs}/WINDOWS.md">Windows 安裝指南</a>
    <a href="${repo}/blob/${tag}/LICENSE">MIT 授權</a><a href="${repo}/blob/${tag}/THIRD_PARTY.md">鳴謝</a></div>
  </div></footer>
</body>
</html>
`;
}
