'use strict';
/* ---------- boîte à rythmes ---------- */
const STEPS = 16, MAX_LANES = 12;
const LANES = [['kick', 'Kick'], ['snare', 'Snare'], ['clap', 'Clap'], ['hat', 'Hat'], ['perc', 'Perc'], ['808', '808']];
// « x » : un coup, « . » : un silence.
const STYLES = {
  house: ['House', 124, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: '..x...x...x...x.', perc: '...x......x..x..' }],
  trap: ['Trap', 140, { kick: 'x......x..x.....', clap: '........x.......', hat: 'x.x.x.x.x.x.xxxx', 808: 'x......x..x.....' }],
  boombap: ['Boom bap', 90, { kick: 'x......x.xx.....', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
  dembow: ['Reggaeton', 95, { kick: 'x...x...x...x...', snare: '...x..x....x..x.', hat: 'x.x.x.x.x.x.x.x.' }],
  dnb: ['Drum and bass', 174, { kick: 'x.........x.....', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
};
const pattern = (text = '') => Array.from({ length: STEPS }, (_, i) => text[i] === 'x');
const newLane = (role, label) => ({ role, label, id: null, name: '', vol: 0.8, mute: false, on: pattern() });
const isDrum = (lane) => LANES.some(([role]) => role === lane.role);
function applyStyle(target, key) {
  for (const lane of target.lanes) lane.on = pattern(STYLES[key][2][lane.role]);
}
function freshBeat() {
  const fresh = { swing: 0, style: 'house', lanes: LANES.map(([role, label]) => newLane(role, label)) };
  applyStyle(fresh, 'house');
  return fresh;
}

let beat = null;
try { beat = JSON.parse(localStorage.getItem('lb-beat')); } catch { /* illisible : rythme neuf */ }
if (!beat?.lanes?.length) beat = freshBeat();
const saveBeat = () => localStorage.setItem('lb-beat', JSON.stringify(beat));

/* ---------- son ---------- */
let beatCtx = null, beatMaster = null, beatTimer = 0, beatOn = false, beatStep = 0, beatNext = 0;
const loading = new Map(), hits = new Map(), voices = new Map(), upcoming = [];

function beatAudio() {
  if (!beatCtx) {
    beatCtx = new AudioContext();
    beatMaster = beatCtx.createGain();
    beatMaster.connect(beatCtx.destination);
  }
  beatCtx.resume();
  beatMaster.gain.value = audio.volume * 0.8;
  return beatCtx;
}
function loadHit(id) {
  if (!loading.has(id)) {
    loading.set(id, fetch(`/api/samples/${id}/audio?preview=1`)
      .then((r) => { if (!r.ok) throw new Error('Son introuvable'); return r.arrayBuffer(); })
      .then((data) => beatAudio().decodeAudioData(data))
      .then((buffer) => { hits.set(id, buffer); return buffer; })
      .catch((e) => { loading.delete(id); throw e; }));
  }
  return loading.get(id);
}
async function readyHits() {
  const failed = [];
  await Promise.all(beat.lanes.filter((l) => l.id).map((l) => loadHit(l.id).catch(() => failed.push(l.name))));
  if (failed.length) toast(`Impossible de lire : ${failed.join(', ')}`);
}
function fade(voice, time) {
  voice.gain.gain.setTargetAtTime(0, time, 0.004);
  voice.source.stop(time + 0.03);
}
// Un seul son par piste à la fois : la queue d'un 808 s'arrête quand le suivant part.
function strike(ctx, out, lane, time, playing) {
  const buffer = hits.get(lane.id);
  if (!buffer) return;
  const source = ctx.createBufferSource(), gain = ctx.createGain();
  source.buffer = buffer;
  gain.gain.setValueAtTime(lane.vol, time);
  source.connect(gain).connect(out);
  if (playing.has(lane)) fade(playing.get(lane), time);
  playing.set(lane, { source, gain });
  source.start(time);
}
const beatBpm = () => Math.min(300, Math.max(40, Number(bpmInput.value) || 130));
const stepLength = () => 60 / beatBpm() / 4;
const swing = (step, length) => (step % 2 ? beat.swing * length * 0.5 : 0);

function schedule() {
  if (!me) return stopBeat();
  // Après une mise en veille, repartir de maintenant plutôt que de rattraper les pas manqués.
  if (beatNext < beatCtx.currentTime - 0.2) beatNext = beatCtx.currentTime;
  beatMaster.gain.value = audio.volume * 0.8;
  while (beatNext < beatCtx.currentTime + 0.2) {
    const length = stepLength(), time = beatNext + swing(beatStep, length);
    for (const lane of beat.lanes) if (lane.on[beatStep] && !lane.mute) strike(beatCtx, beatMaster, lane, time, voices);
    upcoming.push([time, beatStep]);
    beatNext += length;
    beatStep = (beatStep + 1) % STEPS;
  }
}
function markStep(step) {
  $$('#beat-grid .cell').forEach((c) => c.classList.toggle('now', Number(c.dataset.step) === step));
}
function followBeat() {
  if (!beatOn) return;
  while (upcoming.length && upcoming[0][0] <= beatCtx.currentTime) markStep(upcoming.shift()[1]);
  requestAnimationFrame(followBeat);
}
function showTransport() {
  $('#beat-play').textContent = beatOn ? 'Stop' : 'Lecture';
  $('#nav [data-view=beat]').classList.toggle('sounding', beatOn);
}
async function startBeat() {
  if (!beat.lanes.some((l) => l.id)) await randomKit();
  if (beatOn || !beat.lanes.some((l) => l.id)) return;
  deck.pause();
  beatAudio();
  beatOn = true;
  showTransport();
  await readyHits();
  if (!beatOn) return;
  clearInterval(beatTimer);
  beatStep = 0;
  beatNext = beatCtx.currentTime + 0.05;
  beatTimer = setInterval(schedule, 25);
  schedule();
  followBeat();
}
function stopBeat() {
  if (!beatOn) return;
  beatOn = false;
  clearInterval(beatTimer);
  for (const voice of voices.values()) voice.source.stop();
  voices.clear();
  upcoming.length = 0;
  markStep(-1);
  showTransport();
}
const toggleBeat = () => (beatOn ? stopBeat() : startBeat());
// Écouter un fichier de la bibliothèque coupe le rythme.
audio.addEventListener('play', stopBeat);
const onHidden = window.LS_hidden;
window.LS_hidden = () => { stopBeat(); onHidden?.(); };
const scorePlayed = scoreDeck.onplay;
scoreDeck.onplay = () => { stopBeat(); scorePlayed?.(); };

/* ---------- sons des pistes ---------- */
function assign(lane, s) {
  lane.id = s.id;
  lane.name = s.name;
  saveBeat();
  renderBeat();
  return loadHit(s.id).catch(() => toast(`Impossible de lire « ${s.name} »`));
}
async function pickHit(role) {
  const query = new URLSearchParams({
    family: 'audio', category: role, sort: 'random', seed: 1 + Math.floor(Math.random() * 99999),
    limit: 1, dur_max: role === '808' ? 8 : 3,
  });
  return (await api(`/api/samples?${query}`)).items[0];
}
async function randomKit() {
  const found = await Promise.all(beat.lanes.map((l) => (isDrum(l) ? pickHit(l.role) : null)));
  found.forEach((s, i) => s && assign(beat.lanes[i], s));
  const count = found.filter(Boolean).length;
  toast(count ? `Kit prêt : ${plural(count, 'son')}` : 'Aucun kick, snare ou hat trouvé dans la bibliothèque');
}
async function reroll(lane) {
  const s = await pickHit(lane.role);
  if (!s) return toast(`Aucun son « ${lane.label} » dans la bibliothèque`);
  await assign(lane, s);
  if (!beatOn) audition(lane);
}
async function audition(lane) {
  const ctx = beatAudio();
  await loadHit(lane.id);
  strike(ctx, beatMaster, lane, ctx.currentTime, voices);
}
function sendToBeat(s) {
  let lane = beat.lanes.find((l) => l.role === s.category);
  if (!lane) {
    if (beat.lanes.length >= MAX_LANES) return toast('La boîte à rythmes est pleine : retire une piste');
    beat.lanes.push(lane = newLane(`libre-${Date.now()}`, 'Son'));
  }
  assign(lane, s);
  toast(`« ${s.name} » est dans la boîte à rythmes, piste ${lane.label}`);
}

/* ---------- grille ---------- */
let painting = null;
document.addEventListener('pointerup', () => (painting = null));
function stepCell(lane, i) {
  const cell = h('button', { type: 'button', className: 'cell', 'data-step': i, 'aria-label': `${lane.label}, pas ${i + 1}`, 'aria-pressed': String(lane.on[i]) });
  const set = (on) => { lane.on[i] = on; cell.setAttribute('aria-pressed', on); saveBeat(); };
  cell.onpointerdown = (e) => {
    if (e.button) return;
    if (cell.hasPointerCapture(e.pointerId)) cell.releasePointerCapture(e.pointerId);
    painting = !lane.on[i];
    set(painting);
  };
  cell.onpointerenter = (e) => { if (painting !== null && e.buttons) set(painting); };
  // Activation au clavier uniquement : la souris passe par pointerdown.
  cell.onclick = (e) => { if (!e.detail) set(!lane.on[i]); };
  return cell;
}
function laneRow(lane) {
  const tool = (label, title, run, className = '') => h('button', { type: 'button', title, 'aria-label': `${title} (${lane.label})`, className, onclick: guard(run) }, label);
  return h('div', { className: lane.mute ? 'lane muted' : 'lane' },
    h('b', {}, lane.label),
    tool(lane.name || 'Aucun son', lane.id ? 'Écouter' : 'Choisir un son', () => (lane.id ? audition(lane) : isDrum(lane) && reroll(lane)), 'hit'),
    isDrum(lane) ? tool('⚄', 'Autre son au hasard', () => reroll(lane))
      : tool('×', 'Retirer la piste', () => { beat.lanes.splice(beat.lanes.indexOf(lane), 1); saveBeat(); renderBeat(); }),
    tool('M', 'Couper la piste', () => { lane.mute = !lane.mute; saveBeat(); renderBeat(); }, lane.mute ? 'on' : ''),
    h('input', { type: 'range', min: 0, max: 1, step: 0.01, value: lane.vol, 'aria-label': `Volume (${lane.label})`, oninput: (e) => { lane.vol = Number(e.target.value); e.target.style.setProperty('--fill', `${lane.vol * 100}%`); saveBeat(); }, style: `--fill:${lane.vol * 100}%` }),
    h('div', { className: 'cells' }, lane.on.map((_, i) => stepCell(lane, i))));
}
function renderBeat() {
  $('#beat-grid').replaceChildren(...beat.lanes.map(laneRow));
  $('#beat-style').value = beat.style;
  $('#beat-swing').value = beat.swing;
  $('#beat-swing').style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  showTransport();
}

/* ---------- export ---------- */
function wavBlob(channels, rate) {
  const frames = channels[0].length, block = channels.length * 2, bytes = frames * block;
  const view = new DataView(new ArrayBuffer(44 + bytes));
  const text = (at, value) => [...value].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, 'RIFF'); view.setUint32(4, 36 + bytes, true); text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, channels.length, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * block, true); view.setUint16(32, block, true);
  view.setUint16(34, 16, true); text(36, 'data'); view.setUint32(40, bytes, true);
  let peak = 0;
  for (const channel of channels) for (const v of channel) peak = Math.max(peak, Math.abs(v));
  const gain = peak > 0.99 ? 0.99 / peak : 1;
  let at = 44;
  for (let i = 0; i < frames; i++) for (const channel of channels) { view.setInt16(at, Math.round(channel[i] * gain * 32767), true); at += 2; }
  return new Blob([view], { type: 'audio/wav' });
}
async function renderLoop(bars) {
  await readyHits();
  if (!beat.lanes.some((l) => !l.mute && hits.has(l.id) && l.on.includes(true))) throw new Error('Rien à exporter : ajoute des sons et des pas');
  const rate = 44100, length = stepLength(), count = bars * STEPS, frames = Math.round(count * length * rate);
  const ctx = new OfflineAudioContext(2, frames + rate * 4, rate), playing = new Map();
  const master = ctx.createGain();
  master.gain.value = 0.8;
  master.connect(ctx.destination);
  for (let n = 0; n < count; n++) {
    const step = n % STEPS;
    for (const lane of beat.lanes) if (lane.on[step] && !lane.mute) strike(ctx, master, lane, n * length + swing(step, length), playing);
  }
  // Comme à l'écoute, le premier coup du tour suivant coupe la queue du dernier.
  for (const [lane, voice] of playing) {
    const first = lane.on.indexOf(true);
    fade(voice, count * length + first * length + swing(first, length));
  }
  const out = await ctx.startRendering();
  // La résonance qui dépasse revient au début : la boucle s'enchaîne sans coupure.
  return wavBlob([0, 1].map((c) => {
    const data = out.getChannelData(c), loop = data.slice(0, frames);
    for (let i = frames; i < data.length; i++) loop[(i - frames) % frames] += data[i];
    return loop;
  }), rate);
}
function loopFile() {
  const time = new Date().toTimeString().slice(0, 8).replaceAll(':', '');
  return `Rythme ${STYLES[beat.style][0]} ${Math.round(beatBpm())}bpm ${time}.wav`;
}
async function downloadLoop() {
  const url = URL.createObjectURL(await renderLoop(Number($('#beat-bars').value)));
  h('a', { href: url, download: loopFile() }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
async function saveLoop() {
  const blob = await renderLoop(Number($('#beat-bars').value)), file = loopFile(), name = `Rythmes de ${me.username}`;
  const pack = (await api('/api/packs')).find((p) => p.name === name && p.editable && p.source === 'up');
  const data = new FormData();
  // L'ordre compte : le serveur lit ces champs avant les fichiers.
  data.append('name', name);
  data.append('visibility', 'private');
  if (pack) data.append('target', pack.id);
  data.append('files', blob, file);
  const r = await fetch('/api/packs', { method: 'POST', body: data });
  const result = await r.json().catch(() => null);
  if (!r.ok) throw new Error(result?.error || `Erreur ${r.status}`);
  await Promise.all([loadFacets(), loadTree()]);
  // L'analyse du nouveau fichier (forme d'onde, tempo) se termine en arrière-plan.
  watchScan();
  const see = $('#beat-saved');
  see.hidden = false;
  see.onclick = () => openPack(result.id);
  toast(`« ${file} » ajouté à « ${name} »`);
}
// Un envoi ou un rendu à la fois : un double-clic créerait deux fois le fichier.
const exclusive = (button, run) => (button.onclick = guard(async () => {
  button.disabled = true;
  try { await run(); } finally { button.disabled = false; }
}));

/* ---------- commandes ---------- */
$('#beat-style').append(...Object.entries(STYLES).map(([key, [label]]) => new Option(label, key)));
$('#beat-style').onchange = (e) => {
  beat.style = e.target.value;
  applyStyle(beat, beat.style);
  setTempo(STYLES[beat.style][1]);
  saveBeat();
  renderBeat();
};
$('#beat-swing').oninput = (e) => {
  beat.swing = Number(e.target.value);
  e.target.style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  saveBeat();
};
$('#beat-play').onclick = guard(toggleBeat);
exclusive($('#beat-kit'), randomKit);
$('#beat-clear').onclick = () => {
  for (const lane of beat.lanes) lane.on = pattern();
  saveBeat();
  renderBeat();
};
exclusive($('#beat-save'), saveLoop);
exclusive($('#beat-wav'), downloadLoop);
// La fenêtre Windows et le plugin refusent les adresses « blob: » : on y passe par la bibliothèque.
$('#beat-wav').hidden = Boolean(window.LS_SHELL || window.LS_DESKTOP);
// En phase de capture : sur cette page, Espace pilote le rythme et non le lecteur.
window.addEventListener('keydown', (e) => {
  if (view !== 'beat' || e.key !== ' ' || !me || e.ctrlKey || e.metaKey || $('#dialog').open || !$('#palette').hidden || e.target.closest?.('input,textarea,select')) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  guard(toggleBeat)();
}, true);
