// Low-entropy Win32 and frozen x64 UA tokens cannot distinguish ARM from Intel.
export function identify({ userAgent = '', platform = '', maxTouchPoints = 0 }, hints = {}) {
  const name = hints.platform || platform;
  if (hints.mobile || /Android|iOS|iPhone|iPad|Mobile|CrOS|Chrome OS/i.test(name + ' ' + userAgent) ||
      (/Mac/i.test(name) && maxTouchPoints > 1)) return {};
  const windows = /^win/i.test(name) || (!name && /Windows NT/i.test(userAgent));
  const linux = /^linux/i.test(name) || (!name && /\bLinux\b/i.test(userAgent));
  if (!windows && !linux) return {};
  const os = windows ? 'windows' : 'ubuntu';
  const cpu = (hints.architecture || '').toLowerCase();
  const bits = hints.bitness;
  if (bits === '32' && !hints.wow64) {
    return windows && cpu === 'x86' ? { os, arch: 'x86' } : { os };
  }
  const legacy = hints.platform || cpu ? '' : platform + ' ' + userAgent;
  if (cpu === 'arm64' || (cpu === 'arm' && bits === '64') || /\b(arm64|aarch64)\b/i.test(legacy)) {
    return { os, arch: 'arm64' };
  }
  if (cpu === 'x86_64' || (cpu === 'x86' && (bits === '64' || hints.wow64)) ||
      /\b(x64|amd64|x86_64|WOW64)\b/i.test(legacy)) {
    return { os, arch: windows ? 'x64' : 'amd64' };
  }
  return { os };
}

export async function detectDevice(browser) {
  const hints = browser.userAgentData;
  if (!hints) return identify(browser);
  const basic = { platform: hints.platform, mobile: hints.mobile };
  try {
    const cpu = await hints.getHighEntropyValues(['architecture', 'bitness', 'wow64']);
    return identify(browser, { ...basic, ...cpu });
  } catch {
    return identify(browser, basic);
  }
}
