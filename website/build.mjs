import { copyFileSync, cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';
import { readRelease, site } from './release.mjs';
import { render } from './page.mjs';

const release = readRelease(JSON.parse(readFileSync(process.argv[2] ?? 0, 'utf8')));
const root = fileURLToPath(new URL('../', import.meta.url));
const out = join(root, 'target/pages');
mkdirSync(out, { recursive: true });
cpSync(join(root, 'website/public'), out, { recursive: true });
copyFileSync(join(root, 'desktop/icons/yuekey.png'), join(out, 'icon.png'));
copyFileSync(join(root, 'docs/images/slint-typing.png'), join(out, 'settings.png'));
writeFileSync(join(out, 'index.html'), render(release));
writeFileSync(join(out, 'latest.json'), JSON.stringify({ version: release.version }) + '\n');
writeFileSync(join(out, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${site}</loc></url></urlset>\n`);
console.log(`粵鍵 ${release.tag} · ${out}`);
