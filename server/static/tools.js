'use strict';
/* ---------- écoutés récemment ---------- */
function recentIds() {
  try { return JSON.parse(localStorage.getItem('lb-recent')) || []; } catch { return []; }
}
function noteRecent(s) {
  localStorage.setItem('lb-recent', JSON.stringify([s.id, ...recentIds().filter((id) => id !== s.id)].slice(0, PAGE)));
}
function byRecency(list) {
  const rank = new Map(recentIds().map((id, i) => [id, i]));
  return list.sort((a, b) => rank.get(a.id) - rank.get(b.id));
}

/* ---------- au hasard ---------- */
async function surprise() {
  seed = 1 + Math.floor(Math.random() * 99999);
  sortSelect.value = 'random';
  syncColumns();
  if (!SEARCHING.includes(view)) showView('explore');
  await search();
  const i = items.findIndex(playableFile);
  if (i < 0) return toast('Rien à écouter avec ces filtres');
  select(i);
  play(i);
}
$('#surprise').onclick = guard(surprise);

/* ---------- mon projet : tempo et tonalité ---------- */
function setTempo(bpm) {
  bpmInput.value = bpm;
  savePref('bpm', bpm);
  rate();
}
let taps = [];
function tapTempo() {
  const now = performance.now();
  if (taps.length && now - taps[taps.length - 1] > 2000) taps = [];
  taps = [...taps, now].slice(-8);
  if (taps.length < 2) return;
  const bpm = Math.round((60000 * (taps.length - 1)) / (now - taps[0]));
  if (bpm >= 40 && bpm <= 300) setTempo(bpm);
}
$('#tap').onclick = tapTempo;

const keyInput = $('#project-key'), modeInput = $('#project-mode'), toleranceInput = $('#project-tolerance');
NOTES.forEach((n) => keyInput.add(new Option(n, n)));
function showProject() {
  keyInput.value = PREFS.projectKey;
  modeInput.value = PREFS.projectMode;
  toleranceInput.value = PREFS.tolerance;
  $('#drop-project summary').textContent = PREFS.projectKey
    ? `Mon projet · ${PREFS.projectKey}${PREFS.projectMode === 'min' ? 'm' : ''}` : 'Mon projet';
}
keyInput.onchange = () => { savePref('projectKey', keyInput.value); showProject(); };
modeInput.onchange = () => { savePref('projectMode', modeInput.value); showProject(); };
toleranceInput.onchange = () => { savePref('tolerance', Math.min(40, Math.max(0, Number(toleranceInput.value) || 0))); showProject(); };
showProject();

function fitProject() {
  const bpm = Number(bpmInput.value);
  if (!(bpm >= 40)) return toast('Indique d’abord le tempo du projet, en bas');
  syncInput.checked = true;
  savePref('sync', true);
  rate();
  const key = PREFS.projectKey;
  applyFilters({
    ...filters(), family: 'audio', key, mode: key ? PREFS.projectMode : '', compatible: key ? '1' : '',
    bpm_min: String(Math.round(bpm - PREFS.tolerance)), bpm_max: String(Math.round(bpm + PREFS.tolerance)), bpm_double: '1',
  });
  $('#drop-project').open = false;
  showView(SEARCHING.includes(view) ? view : 'explore', true);
}
$('#fit-project').onclick = fitProject;

// Une note seule (kick, 808…) n'a pas de mode.
const keyOf = (s) => s.key && { note: s.key.split(' ')[0], mode: s.key.split(' ')[1] || '' };
function adoptAsProject(s) {
  if (s.bpm) setTempo(Math.round(s.bpm));
  const key = keyOf(s);
  if (key) { savePref('projectKey', key.note); if (key.mode) savePref('projectMode', key.mode); }
  showProject();
  toast(`Projet réglé sur ${[s.bpm && `${Math.round(s.bpm)} BPM`, s.key].filter(Boolean).join(' · ')}`);
}
function similar(s) {
  const params = { family: 'audio' };
  if (s.kind) params.kind = s.kind;
  if (s.category && s.category !== 'autre') params.category = s.category;
  const key = keyOf(s);
  if (key) Object.assign(params, { key: key.note }, key.mode && { mode: key.mode, compatible: '1' });
  if (s.bpm) Object.assign(params, { bpm_min: String(Math.floor(s.bpm * 0.94)), bpm_max: String(Math.ceil(s.bpm * 1.06)), bpm_double: '1' });
  applyFilters(params);
  showView('explore', true);
  toast(`Sons compatibles avec « ${s.name} »`);
}

/* ---------- menu du clic droit ---------- */
const contextMenu = h('div', { id: 'context', role: 'menu', hidden: true });
document.body.append(contextMenu);
const closeContext = () => (contextMenu.hidden = true);
// L'adresse d'un serveur du réseau local est en http : le presse-papiers moderne y est absent.
function copyText(text) {
  const area = h('textarea', { value: text, style: 'position:fixed;opacity:0' });
  document.body.append(area);
  area.select();
  const done = document.execCommand('copy');
  area.remove();
  toast(done ? 'Copié' : 'Copie impossible');
}
function download(s) {
  h('a', { href: `/api/samples/${s.id}/download`, download: s.filename }).click();
}
function sampleEntries(s, index) {
  const sound = s.family === 'audio', playable = playableFile(s), many = targets(s).length;
  return [
    [playable ? 'Écouter' : 'Voir la fiche', () => activate(index)],
    [s.favorite ? 'Retirer des favoris' : 'Ajouter aux favoris', () => toggleFavorite(s), 'F'],
    [many > 1 ? `Ajouter ${many} fichiers à une collection…` : 'Ajouter à une collection…', () => collectDialog(s), 'C'],
    sound && ['Trouver des sons compatibles', () => similar(s), 'S'],
    sound && ['Mettre dans la boîte à rythmes', () => sendToBeat(s), 'B'],
    (s.bpm || s.key) && ['Régler mon projet sur ce son', () => adoptAsProject(s)],
    ['Voir le pack', () => openPack(s.pack_id)],
    playable && ['Fiche détaillée', () => details(s)],
    ['Copier le nom', () => copyText(s.name)],
    native ? [many > 1 ? `Sauvegarder ${many} fichiers pour FL` : 'Sauvegarder dans le dossier FL', () => sendNative('save', targets(s))]
      : ['Télécharger', () => download(s)],
    s.editable && ['Modifier les métadonnées', () => editSample(s)],
  ].filter(Boolean);
}
$('#results').addEventListener('contextmenu', (e) => {
  const index = items.findIndex((s) => s.el === e.target.closest('.sample'));
  if (index < 0) return;
  e.preventDefault();
  if (!selected.has(items[index].id)) select(index);
  contextMenu.replaceChildren(...sampleEntries(items[index], index).map(([label, run, key]) => h('button', {
    type: 'button', role: 'menuitem', onclick: () => { closeContext(); guard(run)(); },
  }, h('span', {}, label), key && h('kbd', {}, key))));
  contextMenu.hidden = false;
  // offset* ignore l'échelle de l'animation d'ouverture, contrairement à getBoundingClientRect.
  contextMenu.style.left = `${Math.max(6, Math.min(e.clientX, innerWidth - contextMenu.offsetWidth - 6))}px`;
  contextMenu.style.top = `${Math.max(6, Math.min(e.clientY, innerHeight - contextMenu.offsetHeight - 6))}px`;
});
document.addEventListener('pointerdown', (e) => { if (!contextMenu.contains(e.target)) closeContext(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeContext(); });
$('main').addEventListener('scroll', closeContext);
window.addEventListener('blur', closeContext);

/* ---------- raccourcis ---------- */
function showShortcuts() {
  const rows = [
    window.LS_SHELL && hotkey && [hotkey.replace('Super', 'Windows'), 'Afficher ou masquer LegaBrowser, depuis n’importe quel programme'],
    ['Ctrl K', 'Palette de commandes'], ['/', 'Rechercher'], ['↓ dans la recherche', 'Passer aux résultats'],
    ['Espace', 'Lecture / pause'], ['↑ ↓', 'Fichier précédent / suivant'], ['F', 'Favori'], ['L', 'Boucle'], ['A', 'Enchaînement automatique'],
    ['C', 'Ajouter à une collection'], ['S', 'Sons compatibles'], ['B', 'Mettre dans la boîte à rythmes'], ['R', 'Un son au hasard'], ['T', 'Tap tempo'],
    ['Glisser sur la forme d’onde', 'Répéter un passage ; un clic l’annule'],
    window.LS_SHELL && ['M', 'Mini lecteur'], ['Alt ← →', 'Précédent / suivant'], ['Clic droit', 'Toutes les actions d’un fichier'], ['?', 'Cette aide'],
  ].filter(Boolean);
  dialog('Raccourcis clavier', [h('dl', { className: 'facts' }, rows.flatMap(([k, what]) => [h('dt', {}, h('kbd', {}, k)), h('dd', {}, what)]))],
    async () => {}, 'Fermer');
}
$('#show-shortcuts').onclick = showShortcuts;
const toggleMini = () => window.ipc.postMessage(JSON.stringify({ cmd: 'win:mini' }));
document.addEventListener('keydown', (e) => {
  if (!me || $('#dialog').open || !$('#palette').hidden || e.ctrlKey || e.metaKey || e.altKey || e.target.closest('input,textarea,select')) return;
  const k = e.key.toLowerCase(), s = SEARCHING.includes(view) ? items[cursor] : null;
  if (k === 'r') guard(surprise)();
  else if (k === 't') tapTempo();
  else if (k === 'c' && s) guard(() => collectDialog(s))();
  else if (k === 's' && s && s.family === 'audio') similar(s);
  else if (k === 'b' && s && s.family === 'audio') sendToBeat(s);
  else if (k === 'm' && window.LS_SHELL) toggleMini();
  else if (k === '?') showShortcuts();
  else return;
  e.preventDefault();
});

function paletteActions() {
  const action = (label, text, run) => ({ group: 'Actions', label, text, run });
  return [
    action('Un son au hasard', '⚄', surprise),
    action('Montrer ce qui colle à mon projet', '♪', fitProject),
    action('Raccourcis clavier', '?', showShortcuts),
    window.LS_SHELL && action('Mini lecteur', '▣', toggleMini),
  ].filter(Boolean);
}
// Dans le mini lecteur, la navigation se réduit à ses icônes.
$$('#nav button').forEach((b) => (b.title = b.textContent.trim()));
