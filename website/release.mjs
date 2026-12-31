export const repo = 'https://github.com/angusleung200/YueKey';
export const site = 'https://angusleung200.github.io/YueKey/';

export function readRelease({ tag_name: tag, draft, prerelease, assets }) {
  if (draft !== false || prerelease !== false || !/^v\d+\.\d+\.\d+$/.test(tag) || !Array.isArray(assets)) {
    throw new Error('需要已公開嘅正式版本');
  }
  const version = tag.slice(1);
  function asset(name) {
    const url = `${repo}/releases/download/${tag}/${name}`;
    const found = assets.filter(file => file.name === name);
    const [file] = found;
    if (found.length !== 1 || file.state !== 'uploaded' || file.browser_download_url !== url ||
        !Number.isSafeInteger(file.size) || file.size <= 0) {
      throw new Error(`找不到完整嘅發行檔案：${name}`);
    }
    return { url, size: (file.size / 1e6).toFixed(1) + ' MB' };
  }
  const windows = [
    ['x64', 'Intel / AMD 64 位元'], ['arm64', 'Windows 11 ARM64'], ['x86', '32 位元']
  ].map(([arch, label]) => {
    const prefix = `YueKey-${version}-windows-${arch}`;
    return { arch, label, installer: asset(prefix + '-setup.exe'), zip: asset(prefix + '.zip') };
  });
  const ubuntu = [['amd64', 'Intel / AMD 64 位元'], ['arm64', 'ARM 64 位元']].map(([arch, label]) => ({
    arch, label, installer: asset(`yuekey_${version}-1_${arch}.deb`)
  }));
  return {
    tag, version, windows, ubuntu, notes: `${repo}/releases/tag/${tag}`,
    source: asset(`YueKey-${version}-source.tar.gz`).url, checksums: asset('SHA256SUMS').url
  };
}
