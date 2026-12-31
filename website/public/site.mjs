import { detectDevice } from './platform.mjs';

const menu = document.querySelector('#menu');
const nav = document.querySelector('#nav');
menu.hidden = false;
function setMenu(open) {
  menu.setAttribute('aria-expanded', String(open));
  nav.classList.toggle('open', open);
}
menu.addEventListener('click', () => setMenu(!nav.classList.contains('open')));
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) setMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && nav.classList.contains('open')) {
    setMenu(false);
    menu.focus();
  }
});

function showHelp() {
  if (location.hash === '#choose') document.querySelector('#choose').open = true;
}
window.addEventListener('hashchange', showHelp);
document.querySelector('a[href="#choose"]').addEventListener('click', () => {
  document.querySelector('#choose').open = true;
});
showHelp();

detectDevice(navigator).then(({os, arch}) => {
  if (!os) return;
  const primary = document.querySelector('#primary');
  const name = os === 'windows' ? 'Windows' : 'Ubuntu';
  const row = document.querySelector(`#${os} [data-arch="${arch}"]`);
  primary.querySelector('span').textContent = `下載 ${name} 版`;
  primary.href = '#' + os;
  if (!row) return;
  const file = row.querySelector('.file');
  row.classList.add('recommended');
  row.querySelector('.suggested').hidden = false;
  primary.href = file.href;
  primary.setAttribute('aria-label', file.getAttribute('aria-label'));
  const system = os === 'windows' ? 'Windows' : 'Ubuntu / Kubuntu 26.04';
  document.querySelector('#availability').textContent =
    `${system} · ${row.querySelector('strong').textContent} · ${file.querySelector('small').textContent}`;
});

const samples = [
  ['我', 'HI1'], ['你', 'OF2'], ['好', 'VD1'], ['喺', 'RF1'], ['嘅', 'RU1'], ['冇', 'KB2'], ['！', 'ZJ1']
];
const roots = { H:'竹', I:'戈', O:'人', F:'火', V:'女', D:'木', R:'口', U:'山', K:'大', B:'月', Z:'符', J:'十' };
const targets = document.querySelector('#targets');
const trainer = document.querySelector('.trainer');
const keys = document.querySelector('#keys');
const prompt = document.querySelector('#prompt');
const again = document.querySelector('.again');
let sample = 0;
let step = 0;

function draw() {
  const [character, code] = samples[sample];
  const complete = step === code.length;
  [...targets.children].forEach((button, i) => button.setAttribute('aria-pressed', String(i === sample)));
  [...keys.querySelectorAll('button')].forEach((button, i) => {
    const key = code[i];
    button.querySelector('b').textContent = key;
    button.querySelector('small').textContent = roots[key] ?? '選字';
    button.classList.toggle('done', i < step);
    button.classList.toggle('current', i === step);
    button.setAttribute('aria-label', `第 ${i + 1} 鍵，${key}`);
  });
  keys.querySelector('output').textContent = character;
  trainer.classList.toggle('complete', complete);
  prompt.textContent = complete ? `打到「${character}」喇！再揀個字試吓。` :
    step === 2 ? `按 ${code[2]} 選「${character}」` : `撳 ${code[step]}（${roots[code[step]]}）${step === 0 ? '開始' : '繼續'}`;
}

function press(key) {
  const code = samples[sample][1];
  if (step === code.length) step = 0;
  if (code[step] !== key) {
    draw();
    prompt.textContent = `試吓撳亮起嘅 ${code[step]} 鍵`;
    return;
  }
  step++;
  draw();
}

samples.forEach(([character], index) => {
  const button = document.createElement('button');
  button.textContent = character;
  button.addEventListener('click', () => {
    sample = index;
    step = 0;
    draw();
    trainer.focus({preventScroll:true});
  });
  targets.append(button);
});
for (let i = 0; i < 3; i++) {
  const button = document.createElement('button');
  button.append(document.createElement('b'), document.createElement('small'));
  button.addEventListener('click', () => press(samples[sample][1][i]));
  keys.append(button);
}
const arrow = document.createElement('span');
arrow.textContent = '→';
keys.append(arrow, document.createElement('output'));
again.hidden = false;
again.addEventListener('click', () => { step = 0; draw(); });
document.querySelector('#try').addEventListener('keydown', event => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
  if (/^[a-z0-9]$/i.test(event.key)) press(event.key.toUpperCase());
  else if (event.key === 'Backspace' || event.key === 'Escape') {
    event.preventDefault();
    step = event.key === 'Escape' ? 0 : Math.max(0, step - 1);
    draw();
  }
});
draw();
