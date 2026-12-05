'use strict';
/* ---------- préférences de cet appareil ---------- */
const PREFS = {
  accent: '#8b6cff', compact: false, start: 'home', clickPlay: false, autoNext: false, summonSearch: true,
  volume: 0.8, loop: false, sync: false, bpm: 130, projectKey: '', projectMode: 'min', tolerance: 5,
};
try { Object.assign(PREFS, JSON.parse(localStorage.getItem('lb-prefs'))); } catch { /* illisibles : valeurs d'origine */ }
function savePref(key, value) {
  PREFS[key] = value;
  localStorage.setItem('lb-prefs', JSON.stringify(PREFS));
}

const ACCENTS = [
  ['#8b6cff', '#9d84ff', 'Violet'], ['#3b82f6', '#60a5fa', 'Bleu'], ['#0d9488', '#14b8a6', 'Turquoise'],
  ['#ea6a12', '#fb8a3c', 'Orange'], ['#db2777', '#ec4899', 'Rose'], ['#e5484d', '#f2646a', 'Rouge'],
];
let houseAccent = '';      // couleur proposée par l'administrateur
function applyLook() {
  const own = PREFS.accentChosen || PREFS.accent !== ACCENTS[0][0];
  const wanted = !own && houseAccent ? houseAccent : PREFS.accent;
  const [base, high] = ACCENTS.find((a) => a[0] === wanted) || (/^#[0-9a-f]{6}$/i.test(wanted) ? [wanted, wanted] : ACCENTS[0]);
  const style = document.documentElement.style;
  style.setProperty('--accent', base);
  style.setProperty('--accent-hi', high);
  style.setProperty('--accent-soft', `${base}24`);
  style.setProperty('--accent-line', `${base}70`);
  waveColors[2] = base;
  document.body.classList.toggle('compact', PREFS.compact);
  $$('#accents button').forEach((b) => b.classList.toggle('active', b.dataset.accent === base));
  drawPlayer();
}
$('#accents').append(...ACCENTS.map(([base, , name]) => h('button', {
  type: 'button', title: name, 'aria-label': name, 'data-accent': base, style: `--swatch:${base}`,
  onclick: () => { savePref('accentChosen', true); savePref('accent', base); applyLook(); },
})));
$$('[data-pref]').forEach((c) => {
  const box = c.type === 'checkbox';
  c[box ? 'checked' : 'value'] = PREFS[c.dataset.pref];
  c.onchange = () => {
    if (c.dataset.pref === 'start') savePref('startChosen', true);
    savePref(c.dataset.pref, box ? c.checked : c.value);
    applyLook();
  };
});
applyLook();

/* ---------- enchaînement automatique ---------- */
function syncAutoNext() {
  const button = $('#auto');
  button.classList.toggle('on', PREFS.autoNext);
  button.setAttribute('aria-pressed', PREFS.autoNext);
  $('[data-pref=autoNext]').checked = PREFS.autoNext;
}
function setAutoNext(on) {
  savePref('autoNext', on);
  if (on && audio.loop) toggleLoop();
  syncAutoNext();
}
$('#auto').onclick = () => setAutoNext(!PREFS.autoNext);
$('[data-pref=autoNext]').addEventListener('change', (e) => setAutoNext(e.target.checked));
syncAutoNext();

/* ---------- le lecteur retrouve son état ---------- */
const volumeInput = $('#volume'), bpmInput = $('#project-bpm'), syncInput = $('#sync');
volumeInput.value = PREFS.volume;
volumeInput.dispatchEvent(new Event('input'));
bpmInput.value = PREFS.bpm;
syncInput.checked = PREFS.sync;
if (PREFS.loop) toggleLoop();
volumeInput.addEventListener('input', () => savePref('volume', Number(volumeInput.value)));
bpmInput.addEventListener('input', () => savePref('bpm', Number(bpmInput.value)));
syncInput.addEventListener('change', () => savePref('sync', syncInput.checked));

const playableFile = (s) => s.family === 'audio' || isScore(s);
$('#results').addEventListener('click', (e) => {
  if (!PREFS.clickPlay || e.ctrlKey || e.metaKey || e.shiftKey || e.detail > 1 || e.target.closest('button,a,input')) return;
  const i = items.findIndex((s) => s.el === e.target.closest('.sample'));
  if (i >= 0 && playableFile(items[i])) play(i);
});
// La suite vient de la liste d'où le son est parti, même si l'on consulte autre chose entre-temps.
audio.addEventListener('ended', () => {
  if (PREFS.autoNext && deck === audio) guard(advance)(playlist, (s) => s.family === 'audio');
});
$('#q').addEventListener('keydown', (e) => {
  if (e.key !== 'ArrowDown' || !SEARCHING.includes(view) || !items.length) return;
  e.preventDefault();
  e.target.blur();
  step(cursor < 0 ? 1 : 0);
});

/* ---------- fenêtre de l'application Windows ---------- */
const shellSet = (key, value) => window.ipc.postMessage(JSON.stringify({ cmd: 'shell_set', key, value }));
let hotkey = '';
function showShell(m) {
  hotkey = m.hotkey;
  $('#hotkey').textContent = m.hotkey ? m.hotkey.replace('Super', 'Windows') : 'aucun';
  $('#hotkey-error').textContent = m.hotkey_error;
  $('#no-tray').hidden = m.tray;
  $$('[data-shell]').forEach((c) => (c.checked = m[c.dataset.shell]));
}
$$('[data-shell]').forEach((c) => (c.onchange = () => shellSet(c.dataset.shell, c.checked)));

let capturing = false;
function capture(on) {
  capturing = on;
  $('#hotkey-set').textContent = on ? 'Appuie sur les touches… (Échap annule)' : 'Changer';
  $('#hotkey-set').classList.toggle('on', on);
}
// keyCode suit la disposition du clavier (AZERTY compris), comme l'enregistrement fait par Windows.
function comboOf(e) {
  const code = e.keyCode;
  const key = (code >= 48 && code <= 57) || (code >= 65 && code <= 90) ? String.fromCharCode(code)
    : code >= 112 && code <= 123 ? `F${code - 111}`
    : e.code === 'Space' ? 'Space' : null;
  return key && [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', key].filter(Boolean).join('+');
}
$('#hotkey-set').onclick = () => capture(!capturing);
$('#hotkey-set').onblur = () => capture(false);
$('#hotkey-off').onclick = () => shellSet('hotkey', '');
window.addEventListener('keydown', (e) => {
  if (!capturing) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.key === 'Escape') return capture(false);
  const combo = comboOf(e);
  if (!combo) return;
  capture(false);
  shellSet('hotkey', combo);
}, true);

function loadShellPanel() {
  capture(false);
  $('#shell-panel').hidden = !window.LS_SHELL;
  $('#shell-hint').hidden = Boolean(window.LS_SHELL);
  if (window.LS_SHELL) window.ipc.postMessage(JSON.stringify({ cmd: 'shell' }));
}

window.LS_summoned = () => {
  if (!PREFS.summonSearch || !me || uploadOnly || $('#dialog').open || view === 'import' || view === 'settings' || view === 'admin') return;
  closePalette();
  $('#q').focus();
  $('#q').select();
};
window.LS_hidden = () => { audio.pause(); scoreDeck.pause(); };
