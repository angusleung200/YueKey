import test from 'node:test';
import assert from 'node:assert/strict';
import { identify, detectDevice } from './public/platform.mjs';
import { readRelease, repo, site } from './release.mjs';
import { render } from './page.mjs';

function fixture() {
  const tag = 'v12.34.56';
  const names = ['SHA256SUMS', 'YueKey-12.34.56-source.tar.gz',
    'YueKey-12.34.56-windows-x64-setup.exe', 'YueKey-12.34.56-windows-x64.zip',
    'YueKey-12.34.56-windows-arm64-setup.exe', 'YueKey-12.34.56-windows-arm64.zip',
    'YueKey-12.34.56-windows-x86-setup.exe', 'YueKey-12.34.56-windows-x86.zip',
    'yuekey_12.34.56-1_amd64.deb', 'yuekey_12.34.56-1_arm64.deb'];
  return {
    tag_name: tag, draft: false, prerelease: false,
    assets: names.map(name => ({
      name, state: 'uploaded', size: 49170000,
      browser_download_url: `${repo}/releases/download/${tag}/${name}`,
    })),
  };
}

test('頁面直接列出同一個正式版本嘅十個檔案，毋須 JavaScript', () => {
  const data = fixture();
  const page = render(readRelease(data));
  assert.match(page, /<html lang="zh-HK">/);
  assert.ok(page.includes(`rel="canonical" href="${site}"`));
  assert.match(page, /49\.2 MB/);
  const links = [...page.matchAll(/href="([^"]+\/releases\/download\/[^"]+)"/g)].map(m => m[1]);
  assert.deepEqual(new Set(links), new Set(data.assets.map(item => item.browser_download_url)));
  const ids = [...page.matchAll(/\bid="([^"]+)"/g)].map(m => m[1]);
  assert.equal(new Set(ids).size, ids.length);
  for (const [, id] of page.matchAll(/href="#([^"]+)"/g)) assert.ok(ids.includes(id), id);
  const metadata = JSON.parse(page.match(/application\/ld\+json">(.+)<\/script>/)[1]);
  assert.equal(metadata.softwareVersion, '12.34.56');
});

test('拒絕草稿、預覽版同格式錯誤嘅標籤', () => {
  for (const extra of [{ draft:true }, { prerelease:true }, { tag_name:'v1.0.1-beta.1' },
    { tag_name:'"><script>' }, { assets:null }]) {
    assert.throws(() => readRelease({ ...fixture(), ...extra }));
  }
});

test('缺少任何檔案、重複檔名、未完成上載、下載網址錯誤都停止建置', () => {
  const {assets} = fixture();
  for (const file of assets) {
    assert.throws(() => readRelease({ ...fixture(), assets: assets.filter(x => x !== file) }));
  }
  assert.throws(() => readRelease({ ...fixture(), assets:[...assets, assets[0]] }));
  for (const change of [{ size:0 }, { state:'new' }, { browser_download_url:'https://example.org/bad' }]) {
    const data = fixture();
    Object.assign(data.assets[3], change);
    assert.throws(() => readRelease(data));
  }
});

test('分辨 Windows x64、x86、ARM64 同 WOW64', () => {
  const browser = {platform:'Win32', userAgent:'Windows NT 10.0; Win64; x64'};
  for (const [architecture,bitness,wow64,arch] of [
    ['x86','64',false,'x64'], ['x86','32',true,'x64'],
    ['x86','32',false,'x86'], ['arm','64',false,'arm64'],
  ]) {
    assert.deepEqual(identify(browser,{platform:'Windows',architecture,bitness,wow64}), {os:'windows',arch});
  }
  assert.deepEqual(identify({platform:'Win32'}), {os:'windows'});
  assert.deepEqual(identify({platform:"Linux x86_64",userAgent:"Linux"}, {platform:"macOS"}), {});
});

test('Linux 只推薦有提供嘅 64 位元版本', () => {
  assert.deepEqual(identify({platform:'Linux x86_64'}), {os:'ubuntu',arch:'amd64'});
  assert.deepEqual(identify({platform:'Linux aarch64'}), {os:'ubuntu',arch:'arm64'});
  assert.deepEqual(identify({platform:'Linux i686'}), {os:'ubuntu'});
});

test('手機、平板、Mac、ChromeOS 同未知系統顯示手動選擇', () => {
  for (const browser of [{}, {platform:'MacIntel'}, {platform:'MacIntel',maxTouchPoints:5},
      {userAgent:'Android Linux x86_64'}, {userAgent:'iPhone'}, {userAgent:'CrOS',platform:'Linux x86_64'}]) {
    assert.deepEqual(identify(browser), {});
  }
});

test('瀏覽器拒絕提供架構時唔預選檔案', async () => {
  const browser = {userAgent:'Win64; x64',userAgentData:{platform:'Windows',
    getHighEntropyValues:async () => {throw Error('permission denied');}}};
  assert.deepEqual(await detectDevice(browser), {os:'windows'});
});
