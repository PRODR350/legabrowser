'use strict';
/* ---------- générateur d'accords : interface (plugin VST) ---------- */
const cxUi = { sel: 0, playing: -1, listen: 'preview', follow: false, live: false, alternatives: true };
let cxStore = null, cxSong = null, cxPlayed = null, cxAudio = null;
let cxPushTimer = 0, cxWaiting = 0;
const cxPast = [], cxFuture = [];

// formes d'onde [type, harmonique, désaccord en centièmes, niveau], attaque, tenue, vitesse de chute, relâchement, filtre
const CX_SOUNDS = {
  piano: { label: 'Piano électrique', waves: [['triangle', 1, 0, 0.8], ['sine', 2, 0, 0.22], ['sine', 1, 4, 0.4]], attack: 0.004, hold: 0.15, fall: 0.8, release: 0.3, from: 5200, to: 1500 },
  pad: { label: 'Nappe', waves: [['sawtooth', 1, -9, 0.3], ['sawtooth', 1, 9, 0.3], ['sine', 1, 0, 0.35]], attack: 0.28, hold: 0.85, fall: 0.8, release: 0.7, from: 900, to: 1900 },
  pluck: { label: 'Corde pincée', waves: [['sawtooth', 1, 0, 0.55], ['square', 1, 7, 0.16]], attack: 0.003, hold: 0.02, fall: 0.22, release: 0.2, from: 6000, to: 700 },
  organ: { label: 'Orgue', waves: [['sine', 1, 0, 0.6], ['sine', 2, 0, 0.28], ['sine', 3, 0, 0.14], ['sine', 4, 0, 0.08]], attack: 0.012, hold: 1, fall: 1, release: 0.1, from: 8000, to: 8000 },
  bass: { label: 'Basse', waves: [['sine', 1, 0, 0.9], ['triangle', 1, 0, 0.35]], attack: 0.006, hold: 0.65, fall: 0.5, release: 0.12, from: 900, to: 450 },
};
const CX_SOURCES = { mix: 'Mélange', known: 'Progressions connues du style', invent: 'Inventées selon l’ambiance' };
const CX_BASS_ORDER = ['none', 'root', 'octave', 'smooth', 'fifth', 'eighths', 'offbeat', 'walking', 'funk', '808', 'dembow', 'afro'];

const cxPost = (cmd, data = {}) => window.ipc?.postMessage(JSON.stringify({ cmd, ...data }));
const cxRound = (v) => Math.round(v * 10000) / 10000;
const cxHostBpm = () => (bpmInput.readOnly ? Number(bpmInput.value) || 0 : 0);
const cxLength = (steps) => (steps % 16 ? plural(steps / 4, 'temps', 'temps') : plural(steps / 16, 'mesure'));
const cxCopy = (v) => JSON.parse(JSON.stringify(v));

/* ---------- réglages ---------- */
function cxApplyStyle(song, id) {
  const s = CX_STYLES[id];
  Object.assign(song, { style: id, bpm: s.bpm, rhythm: s.rhythm, voicing: s.voicing, complexity: s.complexity, bass: s.bass, swing: s.swing, sound: s.sound });
  song.colors = Object.fromEntries(CX_COLORS.map(([c]) => [c, Boolean(s.colors[c])]));
}
function cxApplyMood(song, id) {
  const mood = CX_MOODS[id];
  song.mood = id;
  song.register = mood.register;
  if (!mood.scales.includes(song.scale)) song.scale = mood.scales[0];
}
// Les accords gardés (verrouillés ou non) suivent la tonalité.
function cxTranspose(song, key) {
  const shift = cxMod(key - (song.key ?? key));
  song.key = key;
  for (const c of song.chords) c.root = cxMod(c.root + shift);
}
function cxApplyTheme(song, id) {
  const [, style, mood, scale, key, bpm] = CX_THEMES[id];
  cxApplyStyle(song, style);
  cxApplyMood(song, mood);
  cxTranspose(song, key);
  Object.assign(song, { scale, bpm, theme: id });
}
function cxFresh(name, theme = 'nuit') {
  const song = { v: 1, name, bars: 4, perBar: 1, source: 'mix', bassSplit: false, humanize: 0.35, strum: 0.15, velocity: 0.8, chords: [] };
  cxApplyTheme(song, theme);
  return cxGenerate(song);
}
function cxValid(s) {
  return Boolean(s && typeof s.name === 'string' && CX_SCALES[s.scale] && CX_STYLES[s.style] && CX_MOODS[s.mood] && CX_RHYTHMS[s.rhythm]
    && CX_VOICINGS[s.voicing] && CX_BASSES[s.bass] && CX_SOUNDS[s.sound] && s.colors && s.bpm >= 40 && s.bpm <= 300 && [4, 8, 16].includes(s.bars) && [0.5, 1, 2].includes(s.perBar)
    && Number.isInteger(s.key) && Array.isArray(s.chords) && s.chords.length && s.chords.length <= 128
    && s.chords.every((c) => Number.isInteger(c.root) && Number.isInteger(c.steps) && c.steps > 0 && c.steps <= 64 && Array.isArray(c.iv) && c.iv.length && c.iv.every(Number.isInteger)));
}

/* ---------- grilles enregistrées, par compte et dans le projet FL ---------- */
function cxOpenStore() {
  if (cxStore?.owner === me.username) return;
  let saved = null;
  try { saved = JSON.parse(localStorage.getItem(`lb-chords:${me.username}`)); } catch { /* illisible : on repart */ }
  const songs = saved?.songs?.filter(cxValid) || [];
  if (!songs.length) songs.push(cxFresh('Ma grille'));
  cxStore = { owner: me.username, current: clamp(saved?.current || 0, 0, songs.length - 1), songs };
  cxSong = songs[cxStore.current];
  cxUi.listen = saved?.listen === 'instrument' ? 'instrument' : 'preview';
  cxPast.length = cxFuture.length = 0;
  cxPlayed = cxPerform(cxSong);
  // Le projet FL garde sa propre grille : on la demande avant d'envoyer quoi que ce soit.
  clearTimeout(cxWaiting);
  cxWaiting = setTimeout(() => { cxWaiting = 0; cxPush(); }, 1500);
  cxPost('chords_state');
}
window.LS_chords = (m) => {
  if (!cxWaiting || !cxStore) return;
  clearTimeout(cxWaiting);
  cxWaiting = 0;
  let song = null;
  try { song = JSON.parse(m.song); } catch { /* projet sans grille */ }
  if (cxValid(song)) {
    let at = cxStore.songs.findIndex((s) => JSON.stringify(s) === JSON.stringify(song));
    if (at < 0) {
      song.name = cxSongName(song.name);
      at = cxStore.songs.push(song) - 1;
    }
    cxStore.current = at;
    cxSong = cxStore.songs[at];
    cxUi.sel = 0;
  }
  cxUi.follow = Boolean(m.follow);
  cxUi.live = Boolean(m.play);
  if (cxUi.live) cxUi.listen = 'instrument';
  cxSave();
  if (view === 'chords') renderChords();
};
function cxSave() {
  if (!cxStore) return;
  cxStore.songs[cxStore.current] = cxSong;
  try {
    localStorage.setItem(`lb-chords:${cxStore.owner}`, JSON.stringify({ current: cxStore.current, songs: cxStore.songs, listen: cxUi.listen }));
  } catch {
    toast('Grille non enregistrée : le stockage de l’application est plein');
  }
  cxPlayed = cxPerform(cxSong);
  clearTimeout(cxPushTimer);
  cxPushTimer = setTimeout(cxPush, 150);
}
function cxPayload(part) {
  const perf = cxPerform(cxSong);
  const notes = perf.notes.filter((n) => !part || n.part === part)
    .map((n) => [cxRound(n.s), cxRound(n.l), n.n, cxRound(n.v), cxSong.bassSplit && n.part === 'b' ? 1 : 0]);
  return { notes, length: perf.length, bpm: cxSong.bpm, name: cxSong.name };
}
function cxPush() {
  clearTimeout(cxPushTimer);
  if (!cxSong || cxWaiting) return;
  cxPost('chords_set', { ...cxPayload(), follow: cxUi.follow, play: cxUi.live, song: JSON.stringify(cxSong) });
  $('#nav [data-view=chords]').classList.toggle('sounding', cxUi.live || Boolean(cxAudio));
}
function cxMark(state = JSON.stringify(cxSong)) {
  cxPast.push(state);
  if (cxPast.length > 80) cxPast.shift();
  cxFuture.length = 0;
}
function cxEdit(change) {
  cxMark();
  change();
  cxUi.sel = clamp(cxUi.sel, 0, cxSong.chords.length - 1);
  cxSave();
  renderChords();
}
function cxTravel(from, to) {
  if (!from.length) return;
  to.push(JSON.stringify(cxSong));
  cxSong = JSON.parse(from.pop());
  cxUi.sel = clamp(cxUi.sel, 0, cxSong.chords.length - 1);
  cxSave();
  renderChords();
}
const cxRegenerate = (change = () => {}) => cxEdit(() => { change(); cxGenerate(cxSong); });
function cxOpenSong(index) {
  cxStore.current = index;
  cxSong = cxStore.songs[index];
  cxPast.length = cxFuture.length = 0;
  cxUi.sel = 0;
  cxSave();
  renderChords();
}
function cxSongName(base) {
  let name = base.slice(0, 60);
  for (let i = 2; cxStore.songs.some((s) => s.name === name); i++) name = `${base.slice(0, 56)} ${i}`;
  return name;
}
function cxAddSong(song) {
  cxSave();
  cxStore.songs.push(song);
  cxOpenSong(cxStore.songs.length - 1);
}

/* ---------- écoute dans le plugin ---------- */
function cxGraph() {
  const c = audioContext();
  c.resume();
  const out = c.createGain(), send = c.createGain();
  out.gain.value = audio.volume * 0.9;
  send.gain.value = 0.22;
  out.connect(master);
  out.connect(send);
  send.connect(reverb);
  return { c, out, voices: new Set() };
}
function cxVoice(g, sound, key, force, when, seconds) {
  const s = CX_SOUNDS[sound], c = g.c, amp = c.createGain(), low = c.createBiquadFilter();
  const peak = 0.11 * force * (sound === 'bass' ? 1.7 : 1), end = when + Math.max(seconds, s.attack + 0.02), stop = end + s.release * 1.6;
  low.type = 'lowpass';
  low.frequency.setValueAtTime(s.from, when);
  low.frequency.setTargetAtTime(s.to, when, 0.25);
  amp.gain.setValueAtTime(0, when);
  amp.gain.linearRampToValueAtTime(peak, when + s.attack);
  amp.gain.setTargetAtTime(peak * s.hold, when + s.attack, s.fall);
  amp.gain.setTargetAtTime(0, end, s.release / 4);
  low.connect(amp);
  amp.connect(g.out);
  for (const [type, ratio, cents, level] of s.waves) {
    const o = c.createOscillator(), mix = c.createGain();
    o.type = type;
    o.frequency.value = frequency(key) * ratio;
    o.detune.value = cents;
    mix.gain.value = level;
    o.connect(mix);
    mix.connect(low);
    o.start(when);
    o.stop(stop);
    g.voices.add(o);
    o.onended = () => { g.voices.delete(o); mix.disconnect(); };
  }
}
function cxSilence(g) {
  g.out.gain.setTargetAtTime(0, g.c.currentTime, 0.015);
  setTimeout(() => { for (const o of g.voices) o.stop(); g.out.disconnect(); }, 150);
}
const cxBeats = (time) => cxAudio.anchorBeat + ((time - cxAudio.anchorTime) * cxAudio.bpm) / 60;
function cxSchedule() {
  const a = cxAudio;
  if (!a) return;
  if (a.bpm !== cxSong.bpm) {
    const now = a.c.currentTime;
    Object.assign(a, { anchorBeat: cxBeats(now), anchorTime: now, bpm: cxSong.bpm });
  }
  const horizon = cxBeats(a.c.currentTime + 0.25), { length, notes } = cxPlayed, beat = 60 / a.bpm;
  for (let k = Math.floor(a.done / length); k * length < horizon; k++) {
    for (const note of notes) {
      const at = k * length + note.s;
      if (at >= a.done && at < horizon) cxVoice(a, note.part === 'b' ? 'bass' : cxSong.sound, note.n, note.v, a.anchorTime + (at - a.anchorBeat) * beat, note.l * beat);
    }
  }
  a.done = Math.max(a.done, horizon);
}
function cxHead() {
  const a = cxAudio;
  if (!a) return;
  const length = cxPlayed.length, beat = ((cxBeats(a.c.currentTime) % length) + length) % length;
  let end = 0, index = 0;
  while (index < cxSong.chords.length - 1 && beat >= (end += cxSong.chords[index].steps / 4)) index++;
  if (index !== cxUi.playing) {
    cxUi.playing = index;
    cxPaintPlaying();
  }
  a.frame = requestAnimationFrame(cxHead);
}
function cxPaintPlaying() {
  for (const el of $$('#cx-grid .cx-chord')) el.classList.toggle('now', Number(el.dataset.i) === cxUi.playing);
  if (view === 'chords' && cxSong) cxKeyboard();
}
function cxStop() {
  const a = cxAudio;
  if (!a) return;
  cxAudio = null;
  clearInterval(a.timer);
  cancelAnimationFrame(a.frame);
  cxSilence(a);
  cxUi.playing = -1;
  cxPaintPlaying();
  cxTransport();
  $('#nav [data-view=chords]').classList.toggle('sounding', cxUi.live);
}
function cxPause() {
  cxStop();
  if (!cxUi.live) return;
  cxUi.live = false;
  cxPush();
  cxTransport();
}
function cxPlay() {
  if (cxUi.listen === 'instrument') {
    cxUi.live = !cxUi.live;
    cxPush();
    return cxTransport();
  }
  if (cxAudio) return cxStop();
  stopBeat();
  stopPreview();
  deck.pause();
  const g = cxGraph();
  cxPlayed = cxPerform(cxSong);
  cxAudio = { ...g, anchorTime: g.c.currentTime + 0.06, anchorBeat: 0, done: 0, bpm: cxSong.bpm, timer: setInterval(cxSchedule, 25) };
  cxSchedule();
  cxHead();
  cxTransport();
  $('#nav [data-view=chords]').classList.add('sounding');
}
let cxHeard = null;
function cxAudition(index) {
  const voicing = cxVoicings(cxSong)[index];
  const notes = voicing.notes.map((n) => [n, 'c']).concat(voicing.bass === undefined ? [] : [[voicing.bass, 'b']]);
  if (cxUi.listen === 'instrument') {
    return cxPost('chords_audition', { notes: notes.map(([n, part]) => [0, 2, n, cxRound(cxSong.velocity), cxSong.bassSplit && part === 'b' ? 1 : 0]) });
  }
  if (cxAudio) return;
  stopPreview();
  deck.pause();
  if (cxHeard) cxSilence(cxHeard);
  const g = (cxHeard = cxGraph()), now = g.c.currentTime + 0.01;
  notes.forEach(([n, part], i) => cxVoice(g, part === 'b' ? 'bass' : cxSong.sound, n, cxSong.velocity, now + (part === 'c' ? i * cxSong.strum * 0.04 : 0), 1.3));
}

/* ---------- affichage ---------- */
function cxTransport() {
  if (!cxSong) return;
  const instrument = cxUi.listen === 'instrument', on = instrument ? cxUi.live : Boolean(cxAudio), host = cxHostBpm();
  $('#cx-play').textContent = on ? '■ Arrêter' : instrument ? '▶ Jouer sur l’instrument' : '▶ Écouter';
  $('#cx-tempo').value = cxSong.bpm;
  $('#cx-host').hidden = !host || Math.abs(host - cxSong.bpm) < 0.01;
  $('#cx-host').textContent = `Reprendre le tempo de FL (${fmtBpm(host)})`;
  $('#cx-listen').replaceChildren(...[['preview', 'Aperçu intégré'], ['instrument', 'Mon instrument']].map(([id, label]) => bxButton(label, label, () => {
    cxPause();
    cxUi.listen = id;
    cxSave();
    cxTransport();
  }, cxUi.listen === id)));
  $('#cx-sound').value = cxSong.sound;
  $('#cx-sound').disabled = instrument;
  $('#cx-follow').checked = cxUi.follow;
}
function cxMoodCard() {
  $('#cx-themes').replaceChildren(h('span', {}, 'Thème'), ...Object.entries(CX_THEMES).map(([id, [label, style, mood]]) =>
    bxButton(label, `${CX_STYLES[style].label} · ${CX_MOODS[mood].label}`, () => cxRegenerate(() => cxApplyTheme(cxSong, id)), cxSong.theme === id)));
  $('#cx-moods').replaceChildren(h('span', {}, 'Ambiance'), ...Object.entries(CX_MOODS).map(([id, mood]) =>
    bxButton(mood.label, mood.label, () => cxRegenerate(() => { cxApplyMood(cxSong, id); cxSong.theme = ''; }), cxSong.mood === id)));
  const groups = new Map();
  for (const [id, style] of Object.entries(CX_STYLES)) groups.set(style.group, [...(groups.get(style.group) || []), id]);
  $('#cx-styles').replaceChildren(...[...groups].map(([group, ids]) => h('div', { className: 'bx-group' }, h('span', {}, group),
    ids.map((id) => bxButton(CX_STYLES[id].label, `${CX_STYLES[id].label} · ${CX_STYLES[id].bpm} BPM`, () => cxRegenerate(() => { cxApplyStyle(cxSong, id); cxSong.theme = ''; }), cxSong.style === id)))));
}
function cxKeyCard() {
  $('#cx-keys').replaceChildren(h('span', {}, 'Tonalité'), ...CX_KEYS.map((label, key) =>
    bxButton(label, `Tonalité de ${label}`, () => cxEdit(() => { cxTranspose(cxSong, key); cxSong.theme = ''; }), cxSong.key === key)));
  $('#cx-scale').value = cxSong.scale;
  $('#cx-scale-notes').textContent = cxScalePcs(cxSong).map((pc) => cxNoteName(cxSong, pc)).join('  ');
}
function cxOptions() {
  const set = (name, list, current) => list.map(([value, label, title]) => bxButton(label, title || label, () => cxRegenerate(() => (cxSong[name] = value)), current === value));
  $('#cx-options').replaceChildren(
    h('span', {}, 'Mesures'), ...set('bars', [[4, '4'], [8, '8'], [16, '16']], cxSong.bars),
    h('span', {}, 'Accords par mesure'), ...set('perBar', [[0.5, '½'], [1, '1'], [2, '2']], cxSong.perBar),
    h('span', {}, 'Complexité'), ...set('complexity', CX_LEVELS.map((label, i) => [i + 1, String(i + 1), label]), cxSong.complexity),
    h('em', {}, CX_LEVELS[cxSong.complexity - 1]));
  $('#cx-source').value = cxSong.source;
  $('#cx-colors').replaceChildren(h('span', {}, 'Couleurs'), ...CX_COLORS.map(([id, label]) => h('label', { className: 'cx-check' },
    h('input', { type: 'checkbox', checked: Boolean(cxSong.colors[id]), onchange: guard((e) => cxRegenerate(() => (cxSong.colors[id] = e.target.checked))) }), label)));
}
function cxGrid() {
  const voicings = cxVoicings(cxSong);
  $('#cx-grid').replaceChildren(...cxSong.chords.map((c, i) => h('button', {
    type: 'button', className: `cx-chord${i === cxUi.playing ? ' now' : ''}`, 'data-i': i, 'aria-pressed': String(cxUi.sel === i),
    style: `flex:${c.steps} 1 ${Math.min(220, 70 + c.steps * 3)}px`,
    onclick: guard(() => { cxUi.sel = i; cxGrid(); cxEditor(); cxAudition(i); }),
  }, h('strong', {}, cxName(cxSong, c, voicings[i].bass)), h('span', {}, cxRoman(cxSong, c)), h('small', {}, `${cxLength(c.steps)}${c.lock ? ' · 🔒' : ''}`))));
  const total = cxSong.chords.reduce((a, c) => a + c.steps, 0);
  $('#cx-total').textContent = `Boucle de ${total % 16 ? `${Math.floor(total / 16)} mesure(s) et ${plural((total % 16) / 4, 'temps', 'temps')}` : plural(total / 16, 'mesure')}`;
}
function cxEditor() {
  const i = cxUi.sel, chord = cxSong.chords[i], voicing = cxVoicings(cxSong)[i];
  // Octaves notées comme dans FL Studio : le do central est C5.
  const spell = (n) => `${cxNoteName(cxSong, n)}${Math.floor(n / 12)}`;
  const act = (label, title, change, off) => {
    const button = bxButton(label, title, () => { cxEdit(change); cxAudition(cxUi.sel); });
    button.disabled = Boolean(off);
    return button;
  };
  const move = (to) => () => {
    const [c] = cxSong.chords.splice(i, 1);
    cxSong.chords.splice(to, 0, c);
    cxUi.sel = to;
  };
  const alternatives = h('details', { className: 'cx-alternatives', open: cxUi.alternatives, ontoggle: (e) => (cxUi.alternatives = e.target.open) },
    h('summary', {}, 'Autres accords possibles à cet endroit'),
    cxAlternatives(cxSong, i).map(([title, list]) => h('div', { className: 'bx-group' }, h('span', {}, title), list.map((c) =>
      bxButton(cxName(cxSong, c), `${cxName(cxSong, c)} (${cxRoman(cxSong, c)})`, () => { cxEdit(() => (cxSong.chords[i] = c)); cxAudition(i); },
        c.root === chord.root && c.iv.join() === chord.iv.join())))));
  $('#cx-editor').replaceChildren(
    h('div', { className: 'bx-line' }, h('strong', { className: 'cx-big' }, cxName(cxSong, chord, voicing.bass)),
      h('span', { className: 'cx-notes-text' }, `${voicing.notes.map(spell).join(' ')}${voicing.bass === undefined ? '' : ` · basse ${spell(voicing.bass)}`}`),
      h('span', { className: 'grow' }),
      bxButton('♪ Écouter', 'Écouter cet accord', () => cxAudition(i))),
    h('div', { className: 'bx-line' },
      act('Renversement −', 'Descendre la note aiguë d’une octave', () => cxSong.chords[i].inv--, chord.inv <= -3),
      act('Renversement +', 'Monter la note grave d’une octave', () => cxSong.chords[i].inv++, chord.inv >= 3),
      act('Plus court', 'Un temps de moins', () => (cxSong.chords[i].steps -= 4), chord.steps <= 4),
      act('Plus long', 'Un temps de plus', () => (cxSong.chords[i].steps += 4), chord.steps > 60),
      act(chord.lock ? '🔒 Verrouillé' : '🔓 Verrouiller', 'Un accord verrouillé reste en place quand tu régénères', () => (cxSong.chords[i].lock = !cxSong.chords[i].lock)),
      act('◀', 'Déplacer avant', move(i - 1), !i),
      act('▶', 'Déplacer après', move(i + 1), i >= cxSong.chords.length - 1),
      act('Dupliquer', 'Répéter cet accord', () => { cxSong.chords.splice(i + 1, 0, cxCopy(chord)); cxUi.sel = i + 1; }, cxSong.chords.length >= 128),
      act('Supprimer', 'Retirer cet accord', () => cxSong.chords.splice(i, 1), cxSong.chords.length < 2)),
    alternatives);
}
function cxKeyboard() {
  const canvas = $('#cx-keyboard'), index = cxUi.playing >= 0 ? cxUi.playing : cxUi.sel, voicing = cxVoicings(cxSong)[index];
  if (!voicing || !canvas.clientWidth) return;
  const all = voicing.notes.concat(voicing.bass ?? []);
  let low = Math.min(36, Math.floor(Math.min(...all) / 12) * 12);
  const high = Math.max(84, Math.ceil((Math.max(...all) + 1) / 12) * 12);
  const ratio = devicePixelRatio || 1, width = canvas.clientWidth, height = canvas.clientHeight;
  canvas.width = width * ratio;
  canvas.height = height * ratio;
  const g = canvas.getContext('2d'), css = getComputedStyle(document.documentElement);
  const main = css.getPropertyValue('--accent').trim(), bass = css.getPropertyValue('--accent-2').trim();
  g.scale(ratio, ratio);
  const whites = [];
  for (let n = low; n < high; n++) if (!BLACK_KEYS.includes(n % 12)) whites.push(n);
  const w = width / whites.length;
  const fill = (n, plain) => (voicing.notes.includes(n) ? main : voicing.bass === n ? bass : plain);
  whites.forEach((n, i) => {
    g.fillStyle = fill(n, '#d9d9e0');
    g.fillRect(i * w, 0, w - 1, height);
    if (n % 12 === 0) {
      g.fillStyle = '#55555f';
      g.font = '9px sans-serif';
      g.fillText(`C${n / 12}`, i * w + 2, height - 3);
    }
  });
  whites.forEach((n, i) => {
    if (!BLACK_KEYS.includes((n + 1) % 12) || n + 1 >= high) return;
    g.fillStyle = fill(n + 1, '#141418');
    g.fillRect((i + 1) * w - w * 0.32, 0, w * 0.64, height * 0.62);
  });
}
function cxSlider(label, name, min, max, step, format, reset) {
  let marked = false;
  const text = h('output', {}, format(cxSong[name]));
  const fill = (el, v) => el.style.setProperty('--fill', `${((v - min) / (max - min)) * 100}%`);
  const el = h('input', {
    type: 'range', min, max, step, value: cxSong[name], 'aria-label': label,
    oninput: () => {
      if (!marked) { cxMark(); marked = true; }
      cxSong[name] = Number(el.value);
      fill(el, cxSong[name]);
      text.textContent = format(cxSong[name]);
      cxSave();
    },
    onchange: () => { marked = false; cxGrid(); cxEditor(); cxKeyboard(); },
  });
  el.value = cxSong[name];
  fill(el, cxSong[name]);
  tweak(el, min, max, step, (max - min) / 50, reset);
  return h('label', { className: 'bx-slider' }, h('span', {}, label), el, text);
}
function cxPlaying() {
  const pick = (label, name, options) => {
    const el = choice(name, options, cxSong[name]);
    el.onchange = guard(() => { cxEdit(() => (cxSong[name] = el.value)); });
    return field(label, el);
  };
  $('#cx-playing').replaceChildren(
    pick('Rythme', 'rhythm', Object.entries(CX_RHYTHMS).map(([id, [label]]) => [id, label])),
    pick('Disposition des voix', 'voicing', Object.entries(CX_VOICINGS)),
    pick('Basse', 'bass', CX_BASS_ORDER.map((id) => [id, CX_BASSES[id]])),
    h('label', { className: 'cx-check', title: 'Pour envoyer la basse vers un second instrument' },
      h('input', { type: 'checkbox', checked: cxSong.bassSplit, onchange: guard((e) => cxEdit(() => (cxSong.bassSplit = e.target.checked))) }), 'Basse sur le canal MIDI 2'),
    cxSlider('Hauteur', 'register', -2, 2, 1, (v) => (v ? `${v > 0 ? '+' : ''}${v} octave${Math.abs(v) > 1 ? 's' : ''}` : 'médium'), 0),
    cxSlider('Humain', 'humanize', 0, 1, 0.01, percent, 0.35),
    cxSlider('Égrené', 'strum', 0, 1, 0.01, percent, 0.15),
    cxSlider('Swing', 'swing', 0, 0.6, 0.01, percent, 0),
    cxSlider('Force', 'velocity', 0.3, 1, 0.01, percent, 0.8));
}
function renderChords() {
  if (!me) return;
  cxOpenStore();
  $('#cx-song').replaceChildren(...cxStore.songs.map((s, i) => new Option(s.name, i)));
  $('#cx-song').value = cxStore.current;
  cxUi.sel = clamp(cxUi.sel, 0, cxSong.chords.length - 1);
  cxTransport();
  cxMoodCard();
  cxKeyCard();
  cxOptions();
  cxGrid();
  cxEditor();
  cxKeyboard();
  cxPlaying();
}

/* ---------- vers FL Studio ---------- */
function cxDraggable(id, part) {
  const button = $(id);
  button.draggable = true;
  button.ondragstart = (e) => {
    e.preventDefault();
    const data = cxPayload(part);
    if (!data.notes.length) return toast(part === 'b' ? 'Aucune basse : choisis un jeu de basse' : 'Aucune note à glisser');
    cxPost('chords_drag', { ...data, name: part === 'b' ? `${data.name} - basse` : part === 'c' ? `${data.name} - accords` : data.name });
  };
  button.onclick = () => toast('Maintiens le bouton et glisse-le jusqu’au piano roll de l’instrument');
}

$('#nav [data-view=chords]').hidden = !window.LS_PLUGIN;
$('#cx-scale').append(...Object.entries(CX_SCALES).map(([id, [label]]) => new Option(label, id)));
$('#cx-source').append(...Object.entries(CX_SOURCES).map(([id, label]) => new Option(label, id)));
$('#cx-sound').append(...Object.entries(CX_SOUNDS).filter(([id]) => id !== 'bass').map(([id, s]) => new Option(s.label, id)));
$('#cx-song').onchange = guard((e) => cxOpenSong(Number(e.target.value)));
$('#cx-new').onclick = guard(() => cxAddSong(cxFresh(cxSongName('Ma grille'), cxPick(Object.keys(CX_THEMES)))));
$('#cx-copy').onclick = guard(() => cxAddSong({ ...cxCopy(cxSong), name: cxSongName(`${cxSong.name} (copie)`) }));
$('#cx-rename').onclick = () => dialog('Renommer la grille', [field('Nom', input('name', cxSong.name, { maxlength: 60, required: true }))],
  (data) => cxEdit(() => (cxSong.name = data.get('name').trim() || cxSong.name)), 'Renommer');
$('#cx-delete').onclick = guard(() => {
  if (!confirm(`Supprimer la grille « ${cxSong.name} » ?`)) return;
  cxStore.songs.splice(cxStore.current, 1);
  if (!cxStore.songs.length) cxStore.songs.push(cxFresh('Ma grille'));
  cxSong = cxStore.songs[Math.min(cxStore.current, cxStore.songs.length - 1)];
  cxOpenSong(cxStore.songs.indexOf(cxSong));
});
$('#cx-undo').onclick = guard(() => cxTravel(cxPast, cxFuture));
$('#cx-redo').onclick = guard(() => cxTravel(cxFuture, cxPast));
$('#cx-play').onclick = guard(cxPlay);
$('#cx-generate').onclick = guard(() => cxRegenerate());
function cxTempo(value) {
  cxSong.bpm = clamp(Math.round(value * 100) / 100 || cxSong.bpm, 40, 300);
  cxSave();
  cxTransport();
}
$('#cx-tempo').onchange = guard((e) => cxTempo(Number(e.target.value)));
$('#cx-tempo').addEventListener('wheel', (e) => { e.preventDefault(); cxTempo(Math.round(cxSong.bpm) + (e.deltaY < 0 ? 1 : -1)); }, { passive: false });
$('#cx-slower').onclick = guard(() => cxTempo(Math.round(cxSong.bpm) - 1));
$('#cx-faster').onclick = guard(() => cxTempo(Math.round(cxSong.bpm) + 1));
$('#cx-host').onclick = guard(() => cxTempo(cxHostBpm()));
bpmInput.addEventListener('input', () => { if (view === 'chords') cxTransport(); });
$('#cx-sound').onchange = guard((e) => cxEdit(() => (cxSong.sound = e.target.value)));
$('#cx-scale').onchange = guard((e) => cxRegenerate(() => { cxSong.scale = e.target.value; cxSong.theme = ''; }));
$('#cx-source').onchange = guard((e) => cxRegenerate(() => (cxSong.source = e.target.value)));
$('#cx-follow').onchange = guard((e) => { cxUi.follow = e.target.checked; cxPush(); });
cxDraggable('#cx-drag', '');
cxDraggable('#cx-drag-chords', 'c');
cxDraggable('#cx-drag-bass', 'b');
$('#cx-script').onclick = guard(() => cxPost('chords_script', cxPayload()));
$('#cx-keep').onclick = guard(() => cxPost('chords_save', cxPayload()));
new ResizeObserver(() => { if (view === 'chords' && cxSong) requestAnimationFrame(cxKeyboard); }).observe($('#cx-keyboard'));
audio.addEventListener('play', cxPause);
const cxHidden = window.LS_hidden;
window.LS_hidden = () => { cxStop(); cxHidden?.(); };
// En phase de capture : sur cette page, ces touches pilotent les accords et non le lecteur.
window.addEventListener('keydown', (e) => {
  if (view !== 'chords' || !me || !cxSong || $('#dialog').open || !$('#palette').hidden || e.altKey) return;
  const key = e.key.toLowerCase(), ctrl = e.ctrlKey || e.metaKey;
  if (e.target.closest?.('input:not([type=range]):not([type=checkbox]),textarea,select')) return;
  let run = null;
  if (ctrl) {
    if (key === 'z') run = () => (e.shiftKey ? cxTravel(cxFuture, cxPast) : cxTravel(cxPast, cxFuture));
    else if (key === 'y') run = () => cxTravel(cxFuture, cxPast);
  } else if (key === ' ') run = cxPlay;
  else if (key === 'g') run = () => cxRegenerate();
  else if (key === 'arrowleft' || key === 'arrowright') {
    run = () => {
      cxUi.sel = (cxUi.sel + (key === 'arrowleft' ? cxSong.chords.length - 1 : 1)) % cxSong.chords.length;
      cxGrid();
      cxEditor();
      cxKeyboard();
      cxAudition(cxUi.sel);
    };
  } else if (key.startsWith('arrow')) return e.stopImmediatePropagation();
  if (!run) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  guard(run)();
}, true);
