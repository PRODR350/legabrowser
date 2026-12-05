'use strict';
/* ---------- boîte à rythmes : pistes, musique, son et export ---------- */
const BAR = 16, MAX_TRACKS = 32, MAX_BARS = 32;
// rôle, libellé, mode, instrument intégré, catégorie de la bibliothèque, réglages de départ.
const ROLE_ROWS = [
  ['kick', 'Kick', 'drum', 'kick', 'kick'],
  ['snare', 'Snare', 'drum', 'snare', 'snare'],
  ['clap', 'Clap', 'drum', 'clap', 'clap'],
  ['hat', 'Hat', 'drum', 'hat', 'hat'],
  ['openhat', 'Hat ouvert', 'drum', 'openhat', 'hat'],
  ['perc', 'Perc', 'drum', 'perc', 'perc'],
  ['tom', 'Tom', 'drum', 'tom', 'tom'],
  ['cymbal', 'Cymbale', 'drum', 'cymbal', 'cymbal'],
  ['808', '808', 'notes', 'sub808', '808', { oct: 24, mono: true }],
  ['bass', 'Basse', 'notes', 'bass', 'bass', { oct: 36, mono: true }],
  ['lead', 'Lead', 'notes', 'lead', 'lead', { verb: 0.12, delay: 0.2 }],
  ['melody', 'Mélodie', 'notes', 'bell', 'melody', { delay: 0.15 }],
  ['pluck', 'Pluck', 'notes', 'pluck', 'pluck', { delay: 0.2 }],
  ['keys', 'Accords', 'notes', 'piano', 'keys', { oct: 48, verb: 0.1 }],
  ['pad', 'Pad', 'notes', 'pad', 'pad', { oct: 48, verb: 0.25 }],
  ['strings', 'Cordes', 'notes', 'strings', 'strings', { oct: 48, verb: 0.2 }],
  ['brass', 'Cuivres', 'notes', 'brass', 'brass', { oct: 48 }],
  ['guitar', 'Guitare', 'notes', 'guitar', 'guitar', { oct: 48 }],
  ['vocal', 'Voix', 'drum', '', 'vocal'],
  ['fx', 'FX', 'drum', '', 'fx'],
  ['loop', 'Boucle', 'drum', '', '', { sync: true }],
  ['other', 'Son', 'drum', '', ''],
];
const ROLE_LIST = ROLE_ROWS.map(([role]) => role);
const ROLES = Object.fromEntries(ROLE_ROWS.map(([role, label, mode, synth, cat, extra = {}]) => [role, { label, mode, synth, cat, extra }]));
// Catégories de la bibliothèque qui n'ont pas de piste à leur nom.
const ROLE_OF = { chord: 'keys', arp: 'pluck', synth: 'lead', ambience: 'pad', drums: 'loop' };
const KIT_ROLES = ['kick', 'snare', 'clap', 'hat', 'openhat', 'perc', 'tom', 'cymbal', '808'];

// « x » : un coup, « o » : un coup léger, « . » : un silence. Une ligne de 32 pas couvre deux mesures.
const STYLES = {
  house: ['House', 124, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: '..x...x...x...x.', perc: '...x......x..x..' }],
  deephouse: ['Deep house', 120, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: '.o.o.o.o.o.o.o.o', openhat: '..x...x...x...x.', perc: '..........x.....' }],
  techhouse: ['Tech house', 126, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: 'o.o.o.o.o.o.o.oo', openhat: '..x...x...x...x.', perc: '...x..x....x..x.' }],
  jersey: ['Jersey club', 138, { kick: 'x...x...x..x..x.', clap: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.', perc: '..x.......x....x' }],
  garage: ['UK garage', 132, { kick: 'x.........x.....', clap: '....x.......x...', hat: '..xo.x.x..xo.x.o', perc: '.......o.......o' }],
  techno: ['Techno', 132, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: 'oo.ooo.ooo.ooo.o', openhat: '..x...x...x...x.', perc: '......x......x..' }],
  trance: ['Trance', 138, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: 'oooooooooooooooo', openhat: '..x...x...x...x.' }],
  hardstyle: ['Hardstyle', 150, { kick: 'x...x...x...x...', clap: '....x.......x...', openhat: '..x...x...x...x.' }],
  trap: ['Trap', 140, { kick: 'x......x..x.....', clap: '........x.......', hat: 'x.x.x.x.x.x.xxxx', 808: 'x......x..x.....' }],
  drill: ['Drill', 142, { kick: 'x.........x.....x..x......x.....', snare: '........x..................x....', hat: 'x..x..x.x..x..x.x..x..x.x..x.xxx', 808: 'x.........x.....x..x......x.....' }],
  phonk: ['Phonk', 130, { kick: 'x.....x.x.....x.', clap: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.', perc: 'x..x..x.x.x..x..', 808: 'x.....x.x.....x.' }],
  boombap: ['Boom bap', 90, { kick: 'x......x.xx.....', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
  hiphop: ['Hip-hop', 95, { kick: 'x..x......x..x..', snare: '....x.......x...', hat: 'x.o.x.o.x.o.x.o.' }],
  lofi: ['Lo-fi', 80, { kick: 'x......o..x.....', snare: '....x.......x...', hat: 'x.o.x.o.x.o.x.oo', perc: '...........o....' }],
  rnb: ['R&B', 70, { kick: 'x......x.x......', clap: '....x.......x...', hat: 'xoxoxoxoxoxoxoxo', 808: 'x......x.x......' }],
  dembow: ['Reggaeton', 95, { kick: 'x...x...x...x...', snare: '...x..x....x..x.', hat: 'x.x.x.x.x.x.x.x.' }],
  dancehall: ['Dancehall', 102, { kick: 'x...x...x...x...', snare: '...x..x....x..x.', hat: '..x...x...x...x.', perc: '....o.......o...' }],
  moombahton: ['Moombahton', 108, { kick: 'x...x...x...x...', snare: '...x..x....x..x.', clap: '............x...', hat: 'x.o.x.o.x.o.x.o.' }],
  afrobeat: ['Afrobeat', 105, { kick: 'x......x..x.....', clap: '...x..x.....x...', hat: 'x.xox.x.x.xox.x.', perc: 'x..x..x...x.x...' }],
  amapiano: ['Amapiano', 112, { kick: 'x...x...x...x...', clap: '....x.......x...', hat: '..o.oo.o..o.oo.o', perc: 'o.o.o.o.o.o.o.o.', 808: '...x..x...x..x..' }],
  bailefunk: ['Baile funk', 130, { kick: 'x..x..x...x.x...', clap: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.', perc: '.x....x..x....x.' }],
  dnb: ['Drum and bass', 174, { kick: 'x.........x.....', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
  jungle: ['Jungle', 168, { kick: 'x.x.......xx....x.x.......x.....', snare: '....x..o.o..x..o....x..o.o....x.', hat: 'x.x.x.x.x.x.x.x.' }],
  dubstep: ['Dubstep', 140, { kick: 'x.........x.....', snare: '........x.......', hat: 'x.x.x.x.x.x.x.x.', 808: 'x.........x.....' }],
  futurebass: ['Future bass', 150, { kick: 'x.......x.x.....', clap: '........x.......', hat: 'x.x.x.x.x.x.xxx.', 808: 'x.......x.x.....' }],
  disco: ['Disco', 118, { kick: 'x...x...x...x...', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.', openhat: '..x...x...x...x.' }],
  funk: ['Funk', 105, { kick: 'x.x.......xx....', snare: '....x..o.o..x..o', hat: 'xoxoxoxoxoxoxoxo' }],
  synthwave: ['Synthwave', 100, { kick: 'x.......x.......', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
  pop: ['Pop', 116, { kick: 'x.......x.x.....', clap: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
  rock: ['Rock', 112, { kick: 'x.......x.x.....', snare: '....x.......x...', hat: 'x.x.x.x.x.x.x.x.' }],
};
const STYLE_GROUPS = [
  ['House et club', ['house', 'deephouse', 'techhouse', 'jersey', 'garage']],
  ['Techno et trance', ['techno', 'trance', 'hardstyle']],
  ['Hip-hop', ['trap', 'drill', 'phonk', 'boombap', 'hiphop', 'lofi', 'rnb']],
  ['Latino et afro', ['dembow', 'dancehall', 'moombahton', 'afrobeat', 'amapiano', 'bailefunk']],
  ['Bass music', ['dnb', 'jungle', 'dubstep', 'futurebass']],
  ['Autres', ['disco', 'funk', 'synthwave', 'pop', 'rock']],
];
const STYLE_ROLES = ['kick', 'snare', 'clap', 'hat', 'openhat', 'perc', '808'];

const SCALES = Object.fromEntries([
  ['min', 'Mineur', [0, 2, 3, 5, 7, 8, 10]],
  ['maj', 'Majeur', [0, 2, 4, 5, 7, 9, 11]],
  ['harm', 'Mineur harmonique', [0, 2, 3, 5, 7, 8, 11]],
  ['dor', 'Dorien', [0, 2, 3, 5, 7, 9, 10]],
  ['phr', 'Phrygien', [0, 1, 3, 5, 7, 8, 10]],
  ['pmin', 'Pentatonique mineure', [0, 3, 5, 7, 10]],
  ['pmaj', 'Pentatonique majeure', [0, 2, 4, 7, 9]],
  ['blues', 'Blues', [0, 3, 5, 6, 7, 10]],
  ['chrom', 'Toutes les notes', [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]],
].map(([id, label, iv]) => [id, { label, iv }]));
// Degrés de la gamme, à partir de 0.
const PROGRESSIONS = {
  min: [['i – VI – III – VII', [0, 5, 2, 6]], ['i – iv – VII – III', [0, 3, 6, 2]], ['i – VI – VII – i', [0, 5, 6, 0]], ['i – iv – v – i', [0, 3, 4, 0]], ['i – VII – VI – VII', [0, 6, 5, 6]]],
  maj: [['I – V – vi – IV', [0, 4, 5, 3]], ['I – vi – IV – V', [0, 5, 3, 4]], ['vi – IV – I – V', [5, 3, 0, 4]], ['ii – V – I – I', [1, 4, 0, 0]], ['I – IV – V – IV', [0, 3, 4, 3]]],
};
const GROOVES = {
  kick: ['x...x...x...x...', 'x......x..x.....', 'x.....x.x.....x.', 'x..x..x...x.....'],
  snare: ['....x.......x...', '....x.......x..x', '....x..x....x...'],
  clap: ['....x.......x...', '........x.......'],
  hat: ['x.x.x.x.x.x.x.x.', 'x.x.x.x.x.x.xxxx', '..x...x...x...x.', 'xxxxxxxxxxxxxxxx'],
  openhat: ['..x...x...x...x.', '..............x.', '......x.......x.'],
  perc: ['...x......x..x..', '.x....x..x......', '......x....x....'],
  tom: ['............xx.x', '..........x...x.'],
  cymbal: ['x...............'],
  loop: ['x...............'],
  vocal: ['x...............', '........x.......'],
  fx: ['............x...'],
  other: ['x.......x.......'],
};
// Motifs d'une mesure : [pas, durée].
const MOTIFS = [
  [[0, 3], [3, 3], [6, 2], [8, 4], [12, 2], [14, 2]],
  [[0, 2], [2, 2], [4, 4], [10, 2], [12, 4]],
  [[0, 6], [6, 2], [8, 2], [11, 3], [14, 2]],
  [[0, 2], [3, 1], [4, 2], [8, 2], [11, 1], [12, 4]],
  [[2, 2], [4, 2], [6, 4], [10, 2], [12, 4]],
];

let store = null, beat = null;
const beatPast = [], beatFuture = [];
const uid = () => Math.random().toString(36).slice(2, 10);
const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
const clampNote = (n) => clamp(Math.round(n), 0, 127);
const totalSteps = () => beat.bars * BAR;
const isLoop = (t) => t.mode === 'loop' && Boolean(t.id);
const cycleSteps = () => Math.max(totalSteps(), ...beat.tracks.filter(isLoop).map((t) => BAR * Math.ceil(t.loopSteps / BAR)));
// Une boucle repart avec le motif ; plus longue que lui, elle va d'abord au bout.
const loopAt = (t, n) => (t.loopSteps <= totalSteps() ? (n % totalSteps()) % t.loopSteps : n % t.loopSteps);
const beatBpm = () => clamp(Number(bpmInput.value) || 130, 40, 300);
const stepLength = () => 60 / beatBpm() / 4;
const swingOf = (step, length) => (step % 2 ? beat.swing * length * 0.5 : 0);

/* ---------- gamme et accords ---------- */
const keyIndex = (song = beat) => Math.max(0, NOTES.indexOf(song.key));
const intervals = (song = beat) => SCALES[song.scale].iv;
const inScale = (n, song = beat) => intervals(song).includes((((n - keyIndex(song)) % 12) + 12) % 12);
const noteName = (n) => `${NOTES[n % 12]}${Math.floor(n / 12) - 1}`;
const rootAt = (oct, song = beat) => oct + keyIndex(song);
// Gamme à sept notes sur laquelle se construisent accords et mélodies.
const chordScale = (song = beat) => (intervals(song).length === 7 ? intervals(song) : SCALES[['maj', 'pmaj'].includes(song.scale) ? 'maj' : 'min'].iv);
const degreeNote = (degree, base, iv) => base + 12 * Math.floor(degree / iv.length) + iv[((degree % iv.length) + iv.length) % iv.length];
function nearestDegree(note, base, iv) {
  let best = 0, gap = Infinity;
  for (let d = -35; d <= 56; d++) {
    const g = Math.abs(degreeNote(d, base, iv) - note);
    if (g < gap) [best, gap] = [d, g];
  }
  return best;
}
const progressions = (song = beat) => PROGRESSIONS[chordScale(song)[2] === 3 ? 'min' : 'maj'];
const chordSpan = () => Math.min(BAR, totalSteps() / 4);
const chordDegree = (step) => progressions()[beat.prog % progressions().length][1][Math.floor(step / chordSpan()) % 4];
// La tonique la plus proche de la hauteur naturelle du son de la piste.
function tonicNear(t) {
  if (!t.id) return rootAt(t.oct);
  const pc = keyIndex();
  return clampNote(pc + 12 * Math.round((t.root - pc) / 12));
}
// Changer de tonalité transpose ; changer de gamme garde le degré de chaque note.
function retarget(key, scale) {
  const from = beat.scale, base = rootAt(60);
  let shift = NOTES.indexOf(key) - keyIndex();
  if (shift > 6) shift -= 12;
  if (shift < -5) shift += 12;
  const a = SCALES[from].iv, b = SCALES[scale].iv;
  for (const t of beat.tracks) {
    for (const n of t.notes) {
      let note = n.n;
      if (from !== scale && from !== 'chrom' && scale !== 'chrom') {
        if (a.length === b.length) {
          const d = nearestDegree(note, base, a);
          note += degreeNote(d, base, b) - degreeNote(d, base, a);
        } else note = degreeNote(nearestDegree(note, base, b), base, b);
      }
      n.n = clampNote(note + shift);
    }
  }
  beat.key = key;
  beat.scale = scale;
}

/* ---------- pistes et rythmes ---------- */
function newTrack(role, label, bars = beat?.bars || 1) {
  const r = ROLES[role];
  return {
    uid: uid(), role, label: label || r.label, mode: r.mode, synth: r.synth, id: null, name: '', loopBpm: 0, root: 60, oct: 60,
    vol: 0.8, pan: 0, tune: 0, attack: 0, release: 0.08, verb: 0, delay: 0, mono: r.mode === 'drum', sync: false, mute: false, solo: false,
    ...r.extra, steps: Array(bars * BAR).fill(0), notes: [],
  };
}
function uniqueLabel(base) {
  let label = base;
  for (let i = 2; beat.tracks.some((t) => t.label === label); i++) label = `${base} ${i}`;
  return label;
}
// Une suite de coups devient des notes tenues jusqu'au coup suivant.
const held = (steps, note) => steps.flatMap((v, s) => {
  if (!v) return [];
  let end = s + 1;
  while (end < steps.length && !steps[end]) end++;
  return [{ s, l: end - s, n: note, v }];
});
function applyStyle(song, key) {
  const lines = STYLES[key][2], length = song.bars * BAR;
  for (const role of Object.keys(lines)) {
    if (!song.tracks.some((t) => t.role === role) && song.tracks.length < MAX_TRACKS) song.tracks.push(newTrack(role, undefined, song.bars));
  }
  for (const t of song.tracks) {
    if (!STYLE_ROLES.includes(t.role) || t.mode === 'loop') continue;
    const line = lines[t.role];
    const steps = Array.from({ length }, (_, i) => {
      const hit = line?.[i % line.length];
      if (hit === 'o') return 0.45;
      if (hit !== 'x') return 0;
      return t.role !== 'hat' ? 1 : i % 4 === 0 ? 0.9 : i % 2 ? 0.6 : 0.75;
    });
    if (t.mode === 'drum') t.steps = steps;
    else {
      const pc = keyIndex(song);
      t.notes = held(steps, t.id ? clampNote(pc + 12 * Math.round((t.root - pc) / 12)) : rootAt(t.oct, song));
    }
  }
}
function freshSong(name = 'Mon rythme') {
  const key = NOTES.includes(PREFS.projectKey) ? PREFS.projectKey : 'A';
  const song = {
    name, v: 2, bars: 1, style: 'house', swing: 0, bpm: beatBpm(), key, scale: PREFS.projectMode === 'maj' ? 'maj' : 'min', prog: 0,
    tracks: ['kick', 'snare', 'clap', 'hat', 'perc', '808', 'lead'].map((role) => newTrack(role, undefined, 1)),
  };
  applyStyle(song, 'house');
  return song;
}
// Allonger répète ce qui est écrit ; raccourcir coupe.
function resizeSong(bars) {
  bars = clamp(Math.round(bars) || 1, 1, MAX_BARS);
  const old = totalSteps(), total = bars * BAR;
  for (const t of beat.tracks) {
    t.steps = Array.from({ length: total }, (_, i) => t.steps[i % old] || 0);
    const notes = [];
    for (let at = 0; at < total; at += old) {
      for (const n of t.notes) if (n.s + at < total) notes.push({ ...n, s: n.s + at, l: Math.min(n.l, total - n.s - at) });
    }
    // La première passe garde les mêmes objets : la sélection du piano roll tient.
    t.notes = [...t.notes.filter((n) => n.s < total).map((n) => Object.assign(n, { l: Math.min(n.l, total - n.s) })), ...notes.filter((n) => n.s >= old)];
  }
  beat.bars = bars;
}
// Rythme de l'ancienne version : une mesure, des pistes à coups seuls.
function fromOld(old) {
  if (!old?.lanes?.length) return null;
  const song = freshSong();
  song.swing = old.swing || 0;
  song.style = STYLES[old.style] ? old.style : 'house';
  song.tracks = old.lanes.map((lane) => {
    const t = newTrack(ROLES[lane.role] ? lane.role : 'other', lane.label);
    Object.assign(t, { id: lane.id, name: lane.name, vol: lane.vol, mute: lane.mute });
    const steps = lane.on.map((on) => (on ? 1 : 0));
    if (t.mode === 'drum') t.steps = steps;
    else {
      t.root = t.oct;
      t.notes = held(steps, lane.id ? t.root : rootAt(t.oct, song));
      // La hauteur réelle du son sera mesurée à son premier chargement.
      t.findRoot = Boolean(lane.id);
    }
    return t;
  });
  return song;
}
function saveBeat() {
  if (!store) return;
  beat.bpm = beatBpm();
  store.songs[store.current] = beat;
  try {
    localStorage.setItem(`lb-beats:${store.owner}`, JSON.stringify({ current: store.current, songs: store.songs }));
  } catch {
    toast('Rythme non enregistré : le stockage de l’application est plein');
  }
}
// La 0.11.0 jouait les boucles wav comme des notes ou un seul coup : elles redeviennent des boucles.
function upgrade(song) {
  if (!song.v) {
    if (song.bars) for (const t of song.tracks) if (t.id && t.loopBpm && (t.mode === 'notes' || t.sync)) t.toLoop = true;
    song.v = 2;
  }
  song.bars = clamp(Math.round(song.bars) || 1, 1, MAX_BARS);
  const total = song.bars * BAR;
  for (const t of song.tracks) {
    t.steps = Array.from({ length: total }, (_, i) => t.steps[i] || 0);
    t.notes = t.notes.filter((n) => n.s < total).map((n) => ({ ...n, l: Math.min(n.l, total - n.s) }));
  }
}
// Les rythmes sont rangés par compte.
function openStore() {
  if (store?.owner === me.username) return;
  stopBeat();
  const owner = me.username;
  const read = (key) => { try { return JSON.parse(localStorage.getItem(key)); } catch { return null; } };
  const saved = read(`lb-beats:${owner}`);
  const old = saved ? null : fromOld(read('lb-beat'));
  const songs = saved?.songs?.length ? saved.songs : [old || freshSong()];
  songs.forEach(upgrade);
  store = { owner, current: clamp(saved?.current || 0, 0, songs.length - 1), songs };
  beat = songs[store.current];
  beatPast.length = beatFuture.length = 0;
  saveBeat();
  if (old) localStorage.removeItem('lb-beat');
}
function openSong(index) {
  store.current = index;
  beat = store.songs[index];
  beatPast.length = beatFuture.length = 0;
  beatCursor = 0;
  beatRegion = null;
  beatUi.rollX = $('#beat-grid').scrollLeft = 0;
  setTempo(beat.bpm);
  saveBeat();
  if (beatOn) readyHits();
  renderBeat();
}
function beatMark(state = JSON.stringify(beat)) {
  beatPast.push(state);
  if (beatPast.length > 100) beatPast.shift();
  beatFuture.length = 0;
}
function beatUndo(from = beatPast, to = beatFuture) {
  if (!from.length) return;
  to.push(JSON.stringify(beat));
  beat = store.songs[store.current] = JSON.parse(from.pop());
  saveBeat();
  if (beatOn) readyHits();
  renderBeat();
}
const beatRedo = () => beatUndo(beatFuture, beatPast);
// Deux notes ne se chevauchent pas sur la même hauteur ; en « un son à la fois », sur aucune.
function settle(t, kept) {
  t.notes = t.notes.filter((o) => {
    if (kept.includes(o)) return true;
    for (const k of kept) {
      if (!(t.mono || o.n === k.n) || o.s >= k.s + k.l || o.s + o.l <= k.s) continue;
      if (o.s >= k.s) return false;
      o.l = k.s - o.s;
    }
    return true;
  });
}
function setMono(t, mono) {
  t.mono = mono;
  if (!mono) return;
  const kept = [];
  for (const n of [...t.notes].sort((a, b) => a.s - b.s || a.n - b.n)) {
    const last = kept[kept.length - 1];
    if (last?.s === n.s) continue;
    if (last) last.l = Math.min(last.l, n.s - last.s);
    kept.push(n);
  }
  t.notes = kept;
}
function setMode(t, mode) {
  if (t.mode === 'loop') t.mode = t.back || ROLES[t.role].mode;
  if (t.mode === mode) return;
  t.mode = mode;
  if (mode === 'notes') {
    t.synth = INSTRUMENTS.some(([id]) => id === t.synth && id !== 'kit' && id !== 'drums') ? t.synth : t.synth && 'synth';
    t.notes = held(t.steps, tonicNear(t));
    t.steps = t.steps.map(() => 0);
  } else {
    t.synth = ROLES[t.role].mode === 'drum' ? ROLES[t.role].synth : 'perc';
    for (const n of t.notes) t.steps[n.s] = Math.max(t.steps[n.s], n.v);
    t.notes = [];
    t.mono = true;
  }
}
function shiftTrack(t, by) {
  const total = totalSteps();
  t.steps = t.steps.map((_, i) => t.steps[(i - by + total) % total]);
  for (const n of t.notes) {
    n.s = (n.s + by + total) % total;
    n.l = Math.min(n.l, total - n.s);
  }
  settle(t, t.notes.filter((n) => n.s === 0));
}

/* ---------- idées : des parties calées sur la grille, la gamme et la progression ---------- */
const pickOne = (list) => list[Math.floor(Math.random() * list.length)];
function compose(t) {
  const total = totalSteps();
  if (t.mode === 'drum') {
    const line = pickOne(GROOVES[t.role] || GROOVES.other);
    t.steps = Array.from({ length: total }, (_, i) => {
      if (line[i % line.length] !== 'x') return 0;
      return i % 4 === 0 ? 0.9 : i % 2 === 0 ? 0.75 : 0.55;
    });
    return;
  }
  const span = chordSpan(), cs = chordScale(), base = rootAt(t.oct), notes = [];
  const add = (s, l, n, v) => notes.push({ s, l: clamp(l, 1, total - s), n: clampNote(n), v });
  const fold = (n) => base + ((((n - base) % 12) + 12) % 12);
  const chord = (step) => [0, 2, 4].map((o) => degreeNote(chordDegree(step) + o, base, cs));
  const snap = (n) => (inScale(n) ? n : degreeNote(nearestDegree(n, base, intervals()), base, intervals()));
  if (['pad', 'strings', 'brass', 'keys', 'guitar'].includes(t.role) && !t.mono) {
    const rhythm = t.role === 'keys' ? pickOne([[0], [0, 6], [0, 3, 6, 10]]) : t.role === 'brass' ? pickOne([[0, 6], [0, 3, 10]])
      : t.role === 'guitar' ? [0, 4, 6, 10] : [0];
    for (let at = 0; at < total; at += span) {
      const hits = rhythm.filter((s) => s < span);
      hits.forEach((s, i) => {
        const room = (hits[i + 1] ?? span) - s;
        for (const n of chord(at)) add(at + s, t.role === 'brass' ? Math.min(2, room) : room, fold(n), s ? 0.65 : 0.8);
      });
    }
  } else if (t.role === '808' || t.role === 'bass') {
    // La basse tombe avec le kick et joue la fondamentale de l'accord en cours.
    const kick = beat.tracks.find((k) => k.role === 'kick' && k.mode === 'drum' && k.steps.some(Boolean));
    const onsets = Array.from({ length: total }, (_, i) => i).filter((i) => i % span === 0 || (kick ? kick.steps[i] : [6, 10].includes(i % BAR)));
    onsets.forEach((s, i) => {
      const room = Math.min((onsets[i + 1] ?? total) - s, span - (s % span));
      const jump = t.role === 'bass' && s % BAR >= 12 ? 12 : 0;
      add(s, t.role === 'bass' ? Math.min(room, 3) : room, fold(degreeNote(chordDegree(s), base, cs)) + jump, 0.9);
    });
  } else if (t.role === 'pluck') {
    const shape = pickOne([[0, 2, 4, 7, 4, 2], [0, 4, 2, 7], [7, 4, 2, 0], [0, 2, 4, 2]]);
    for (let s = 0, i = 0; s < total; s += 2, i++) add(s, 2, snap(degreeNote(chordDegree(s) + shape[i % shape.length], base, cs)), s % 4 ? 0.6 : 0.85);
  } else {
    // Notes de l'accord sur les temps, notes voisines entre deux ; le motif suit la progression.
    let last = pickOne([0, 2, 4]);
    const line = pickOne(MOTIFS).map(([s, l]) => {
      last = s % 4 ? last + pickOne([-1, 1]) : pickOne([0, 2, 4, 7].filter((o) => Math.abs(o - last) <= 4)) ?? 0;
      return [s, l, last];
    });
    for (let at = 0; at < total; at += BAR) {
      line.forEach(([s, l, offset]) => add(at + s, l, snap(degreeNote(chordDegree(at + s) + offset, base, cs)), s % 4 ? 0.7 : 0.9));
    }
  }
  t.notes = notes;
  if (t.mono) setMono(t, true);
}

/* ---------- son ---------- */
let beatOn = false, beatTimer = 0, beatRun = 0, beatStep = 0, beatNext = 0, beatGraph = null, beatMonitor = null;
const hits = new Map(), upcoming = [];
// Linéaire jusqu'à 0,7 puis arrondi : un mélange chargé ne claque pas.
const SOFT = Float32Array.from({ length: 2049 }, (_, i) => {
  const x = (i - 1024) / 512, a = Math.abs(x);
  return Math.sign(x) * (a < 0.7 ? a : 0.7 + 0.3 * Math.tanh((a - 0.7) / 0.3));
});

const BOOST = { bass: 1, pluck: 1.3, piano: 1.4, sub808: 1.5 };
const loadHit = (id) => loadSample(id).then((buffer) => (hits.set(id, buffer), buffer));
/* ---------- boucles : le fichier est joué tel quel, calé sur le tempo ---------- */
const round2 = (v) => (Math.abs(v - Math.round(v)) < 0.2 ? Math.round(v) : Math.round(v * 100) / 100);
// Longueur de la boucle en pas, et tempo auquel elle tombe juste.
function loopFit(duration, bpm) {
  if (!bpm) {
    const gap = (b) => Math.abs(Math.log(b / beatBpm()));
    bpm = [1, 2, 4, 8, 16].map((bars) => (bars * 240) / duration).sort((a, b) => gap(a) - gap(b))[0];
  }
  const bars = (duration * bpm) / 240, whole = Math.round(bars);
  if (whole && Math.abs(bars - whole) <= whole * 0.02) return { steps: whole * BAR, bpm: round2((whole * 240) / duration) };
  // Une queue après la dernière mesure : seules les mesures entières tournent.
  return { steps: bars > 1 ? Math.floor(bars) * BAR : Math.max(1, Math.round(bars * 4)) * 4, bpm: round2(bpm) };
}
function makeLoop(t, buffer, bpm) {
  if (t.mode !== 'loop') t.back = t.mode;
  const fit = loopFit(buffer.duration, bpm);
  // Le motif s'allonge pour montrer la boucle entière.
  if (fit.steps > totalSteps()) resizeSong(Math.ceil(fit.steps / BAR));
  // La première boucle donne le tempo : elle sonne exactement comme son fichier.
  const first = !beat.tracks.some((o) => o !== t && isLoop(o));
  Object.assign(t, { mode: 'loop', loopSteps: fit.steps, loopBpm: fit.bpm, tune: 0, sync: false });
  if (first && Math.abs(beatBpm() - fit.bpm) > 0.01) {
    setTempo(fit.bpm);
    toast(`Tempo réglé à ${fmtBpm(fit.bpm)} BPM, celui de la boucle`);
  }
}
function playLoop(g, t, n, time, length) {
  const buffer = hits.get(t.id);
  if (!buffer) return;
  const total = totalSteps(), at = loopAt(t, n), rate = beatBpm() / t.loopBpm, on = g.loops.get(t.uid);
  // Relance au début de la boucle, ou après un changement de son ou de tempo.
  if (on && at && on.next === n && n < on.until && on.id === t.id && on.rate === rate) {
    on.next++;
    return;
  }
  if (on) fade(on, time);
  const left = Math.min(t.loopSteps - at, t.loopSteps <= total ? total - (n % total) : Infinity);
  const source = g.c.createBufferSource(), gate = g.c.createGain(), end = time + left * length;
  source.buffer = buffer;
  source.playbackRate.value = rate;
  if (at) {
    gate.gain.setValueAtTime(0, time);
    gate.gain.linearRampToValueAtTime(1, time + 0.008);
  }
  gate.gain.setTargetAtTime(0, end, 0.004);
  source.connect(gate).connect(strip(g, t).input);
  g.sources.add(source);
  source.onended = () => g.sources.delete(source);
  source.start(time, at * length * rate);
  source.stop(end + 0.03);
  g.loops.set(t.uid, { source, gate, id: t.id, rate, next: n + 1, until: n + left });
}
// Nouveau son : les notes gardent leur nom, ramenées à l'octave où ce son est naturel.
function retune(t, root) {
  t.root = root;
  if (t.notes.length) {
    const shift = 12 * Math.round((root - t.notes.reduce((sum, n) => sum + n.n, 0) / t.notes.length) / 12);
    for (const n of t.notes) n.n = clampNote(n.n + shift);
  }
  t.oct = 12 * Math.floor((root - keyIndex()) / 12);
}
async function readyHits() {
  const failed = [];
  await Promise.all(beat.tracks.filter((t) => t.id).map((t) => loadHit(t.id).then((buffer) => {
    if (!beat.tracks.includes(t)) return;
    if (t.toLoop) {
      delete t.toLoop;
      delete t.findRoot;
      makeLoop(t, buffer, t.loopBpm);
      saveBeat();
      return renderBeat();
    }
    if (!t.findRoot) return;
    delete t.findRoot;
    const root = rootOf({}, buffer);
    for (const n of t.notes) n.n = clampNote(n.n + root - t.root);
    t.root = root;
    t.oct = 12 * Math.floor((root - keyIndex()) / 12);
    saveBeat();
  }).catch(() => failed.push(t.name))));
  if (failed.length) toast(`Impossible de lire : ${failed.join(', ')}`);
}
function buildGraph(c) {
  const gain = (value = 1) => { const g = c.createGain(); g.gain.value = value; return g; };
  const out = gain(), half = gain(0.5), clip = c.createWaveShaper();
  clip.curve = SOFT;
  out.connect(half).connect(clip).connect(c.destination);
  const room = c.createBuffer(2, Math.round(c.sampleRate * 1.6), c.sampleRate);
  for (let side = 0; side < 2; side++) {
    const d = room.getChannelData(side);
    for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * (1 - i / d.length) ** 3;
  }
  const verb = c.createConvolver();
  verb.buffer = room;
  verb.connect(out);
  const echoIn = gain(), echo = c.createDelay(2), tone = c.createBiquadFilter(), back = gain(0.38);
  tone.type = 'lowpass';
  tone.frequency.value = 3800;
  echoIn.connect(echo).connect(tone).connect(out);
  tone.connect(back).connect(echo);
  return { c, out, clip, verb, echoIn, echo, strips: new Map(), voices: new Map(), loops: new Map(), sources: new Set() };
}
const audible = (t) => !t.mute && (t.solo || !beat.tracks.some((o) => o.solo));
// Tranche de console d'une piste : volume, panoramique, départs vers la réverbération et l'écho.
function strip(g, t, force) {
  let s = g.strips.get(t.uid);
  if (!s) {
    s = { input: g.c.createGain(), pan: g.c.createStereoPanner(), verb: g.c.createGain(), echo: g.c.createGain(), room: g.c.createGain() };
    // En stéréo dès l'entrée : au centre, un son mono garde son niveau.
    s.input.channelCount = 2;
    s.input.channelCountMode = 'explicit';
    s.input.connect(s.pan).connect(g.out);
    s.pan.connect(s.verb).connect(g.verb);
    s.pan.connect(s.echo).connect(g.echoIn);
    s.room.connect(g.verb);
    g.strips.set(t.uid, s);
  }
  // Les synthés sont plus discrets que des sons de bibliothèque : remontés selon leur niveau.
  const boost = t.mode === 'notes' && !t.id ? BOOST[t.synth] || 1.8 : 1;
  s.input.gain.value = s.room.gain.value = force || audible(t) ? t.vol * boost : 0;
  s.pan.pan.value = t.pan;
  s.verb.gain.value = t.verb;
  s.echo.gain.value = t.delay;
  return s;
}
function mix(g, volume) {
  g.out.gain.value = volume;
  g.echo.delayTime.value = Math.min(2, stepLength() * 3);
  for (const t of beat.tracks) if (g.strips.has(t.uid)) strip(g, t);
}
function fade(voice, time) {
  voice.gate.gain.setTargetAtTime(0, time, 0.004);
  voice.source.stop(time + 0.03);
}
function playHit(g, t, input, buffer, note, velocity, time, length) {
  const source = g.c.createBufferSource(), env = g.c.createGain(), gate = g.c.createGain();
  source.buffer = buffer;
  const semitones = t.tune + (t.mode === 'notes' ? note - t.root : 0);
  source.playbackRate.value = 2 ** (semitones / 12) * (t.sync && t.loopBpm ? beatBpm() / t.loopBpm : 1);
  env.gain.setValueAtTime(t.attack ? 0 : velocity, time);
  if (t.attack) env.gain.linearRampToValueAtTime(velocity, time + t.attack);
  source.connect(env).connect(gate).connect(input);
  if (t.mono) {
    const old = g.voices.get(t.uid);
    if (old) fade(old, time);
    g.voices.set(t.uid, { source, gate });
  }
  g.sources.add(source);
  source.onended = () => g.sources.delete(source);
  source.start(time);
  if (length != null) {
    const end = time + Math.max(length, t.attack);
    gate.gain.setTargetAtTime(0, end, Math.max(0.004, t.release / 4));
    source.stop(end + t.release * 1.5 + 0.03);
  }
}
function sound(g, t, note, velocity, time, length, force) {
  if (t.id) {
    const buffer = hits.get(t.id);
    if (buffer) playHit(g, t, strip(g, t, force).input, buffer, note, velocity, time, length);
    return;
  }
  if (!t.synth) return;
  const s = strip(g, t, force), bus = { dry: s.input, wet: s.room }, key = clampNote(note + t.tune), keep = ctx;
  ctx = g.c; // les instruments de midi.js jouent dans leur contexte global « ctx »
  try {
    if (t.mode === 'drum') playDrum(t.synth, key, velocity, time, bus);
    else if (t.synth === 'sub808') play808(key, velocity, time, length, bus);
    else if (RENDER[t.synth]) {
      const { buffer, tune } = renderNote(t.synth, key);
      playBuffer(buffer, tune, LEVEL[t.synth] * velocity, time, length, bus, 0.28);
    } else playSynth(t.synth, key, velocity, time, length, bus);
  } finally {
    ctx = keep;
  }
}
// n : pas depuis le départ ; time : instant du pas, swing compris.
function playStep(g, n, time, length) {
  const step = n % totalSteps();
  for (const [uid, on] of g.loops) {
    if (beat.tracks.some((t) => t.uid === uid && isLoop(t) && t.id === on.id)) continue;
    fade(on, time);
    g.loops.delete(uid);
  }
  for (const t of beat.tracks) {
    // Une boucle coupée continue en silence : elle revient en place.
    if (t.mode === 'loop') playLoop(g, t, n, time, length);
    else if (!audible(t)) continue;
    else if (t.mode === 'drum') {
      if (t.steps[step]) sound(g, t, 45, t.steps[step], time, null);
    } else {
      for (const x of t.notes) if (x.s === step) sound(g, t, x.n, x.v, time, x.l * length + swingOf(step + x.l, length) - swingOf(step, length));
    }
  }
}
// Début de lecture posé sur la règle, et passage joué en boucle s'il y en a un (en pas).
let beatCursor = 0, beatRegion = null;
const playRange = () => beatRegion || [0, cycleSteps()];
function nextStep(n) {
  const [from, to] = playRange();
  return n + 1 >= to || n + 1 < from ? from : n + 1;
}
const startStep = () => {
  const [from, to] = playRange();
  return beatCursor >= from && beatCursor < to ? beatCursor : from;
};
function schedule() {
  if (!me || me.username !== store.owner) return stopBeat();
  const now = beatGraph.c.currentTime;
  // Après une mise en veille, repartir de maintenant plutôt que de rattraper les pas manqués.
  if (beatNext < now - 0.2) beatNext = now;
  mix(beatGraph, audio.volume * 0.8);
  while (beatNext < now + 0.2) {
    const length = stepLength(), time = beatNext + swingOf(beatStep, length);
    playStep(beatGraph, beatStep, time, length);
    upcoming.push([time, beatStep]);
    beatNext += length;
    beatStep = nextStep(beatStep);
  }
}
function followBeat() {
  if (!beatOn || !beatGraph) return;
  let step = null;
  while (upcoming.length && upcoming[0][0] <= beatGraph.c.currentTime) step = upcoming.shift()[1];
  if (step != null) markStep(step);
  requestAnimationFrame(followBeat);
}
function showTransport() {
  $('#beat-play').textContent = beatOn ? 'Stop' : 'Lecture';
  $('#nav [data-view=beat]').classList.toggle('sounding', beatOn);
}
async function startBeat() {
  openStore();
  if (beatOn) return;
  const run = ++beatRun;
  deck.pause();
  audioContext().resume();
  beatOn = true;
  showTransport();
  if (!beat.tracks.some((t) => t.id)) await randomKit(true).catch(() => {});
  await readyHits();
  if (!beatOn || run !== beatRun) return;
  beatGraph = buildGraph(audioContext());
  beatStep = startStep();
  beatNext = beatGraph.c.currentTime + 0.06;
  clearInterval(beatTimer);
  beatTimer = setInterval(schedule, 25);
  schedule();
  followBeat();
}
function stopBeat() {
  if (!beatOn) return;
  beatOn = false;
  clearInterval(beatTimer);
  const g = beatGraph;
  beatGraph = null;
  if (g) {
    g.out.gain.setTargetAtTime(0, g.c.currentTime, 0.008);
    setTimeout(() => {
      for (const source of g.sources) source.stop();
      g.clip.disconnect();
    }, 60);
  }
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

function monitorGraph() {
  const c = audioContext();
  c.resume();
  beatMonitor ||= buildGraph(c);
  mix(beatMonitor, audio.volume * 0.8);
  return beatMonitor;
}
async function audition(t, note, velocity = 0.85) {
  if (t.mode === 'loop') return previewSample({ id: t.id });
  const g = monitorGraph();
  if (t.id) await loadHit(t.id);
  sound(g, t, note ?? (t.mode === 'drum' ? 45 : tonicNear(t)), velocity, g.c.currentTime + 0.01, t.mode === 'notes' ? 0.35 : null, true);
}
let previewed = null;
async function previewSample(s) {
  const g = monitorGraph(), buffer = await loadHit(s.id);
  previewed?.stop();
  previewed = g.c.createBufferSource();
  previewed.buffer = buffer;
  previewed.connect(g.out);
  previewed.start();
}

/* ---------- sons des pistes ---------- */
async function assign(t, s, record = true) {
  if (record) beatMark();
  const loop = s.kind === 'loop';
  if (!loop && t.mode === 'loop') t.mode = t.back || ROLES[t.role].mode;
  Object.assign(t, { id: s.id, name: s.name, pack: s.pack_id, loopBpm: s.bpm || 0, sync: false });
  delete t.findRoot;
  delete t.toLoop;
  saveBeat();
  renderBeat();
  try {
    const buffer = await loadHit(s.id);
    if (t.id !== s.id || !beat.tracks.includes(t)) return;
    if (loop) makeLoop(t, buffer, s.bpm);
    else if (t.mode === 'notes') retune(t, rootOf(s, buffer));
    else return;
    saveBeat();
    renderBeat();
  } catch {
    toast(`Impossible de lire « ${s.name} »`);
  }
}
// Les pistes mélodiques prennent d'abord une boucle ; la batterie et la 808, un coup isolé.
const wantsLoop = (role) => role === 'loop' || role === 'vocal' || (ROLES[role].mode === 'notes' && role !== '808');
// Un son du rôle, pris dans le pack demandé quand il en a un.
async function pickHit(t, pack) {
  const { cat } = ROLES[t.role];
  if (!cat && t.role !== 'loop') return null;
  const choose = async (within) => {
    const find = async (extra) => (await api(`/api/samples?${new URLSearchParams({ family: 'audio', sort: 'random', seed: 1 + Math.floor(Math.random() * 99999), limit: 12, ...(cat && { category: cat }), ...within, ...extra })}`)).items;
    if (wantsLoop(t.role)) {
      const [loop] = await find({ kind: 'loop' });
      if (loop || t.role === 'loop') return loop;
    }
    const shots = (await find({ dur_max: ROLES[t.role].mode === 'notes' || t.role === 'vocal' || t.role === 'fx' ? 8 : 3 })).filter((s) => s.kind !== 'loop');
    const open = (s) => /open/i.test(s.name);
    return (t.role === 'openhat' ? shots.find(open) : t.role === 'hat' ? shots.find((s) => !open(s)) : null) || shots[0];
  };
  return (pack && (await choose({ pack }))) || choose({});
}
// Le kit vient autant que possible d'un même pack, celui du kick.
async function randomKit(onlyEmpty = false) {
  const wanted = beat.tracks.filter((t) => KIT_ROLES.includes(t.role) && !(onlyEmpty && t.id));
  const lead = wanted.find((t) => t.role === 'kick');
  const first = lead && (await pickHit(lead));
  const pack = first?.pack_id || (onlyEmpty ? beat.tracks.find((t) => t.role === 'kick' && t.id)?.pack : undefined);
  const found = await Promise.all(wanted.map((t) => (t === lead ? first : pickHit(t, pack))));
  const count = found.filter(Boolean).length;
  if (count) {
    beatMark();
    await Promise.all(found.map((s, i) => s && assign(wanted[i], s, false)));
  }
  toast(count ? `Kit prêt : ${plural(count, 'son')}` : 'Aucun son de batterie dans la bibliothèque : les instruments intégrés jouent');
}
async function reroll(t) {
  const s = await pickHit(t, beat.tracks.find((k) => k !== t && k.role === 'kick' && k.id)?.pack);
  if (!s) return toast(`Aucun son « ${ROLES[t.role].label} » dans la bibliothèque`);
  await assign(t, s);
  if (!beatOn) await audition(t);
}
function sendToBeat(s) {
  openStore();
  const loop = s.kind === 'loop';
  const role = ROLES[s.category] ? s.category : ROLE_OF[s.category] || (loop ? 'loop' : 'other');
  // Une boucle ne prend pas la place d'un motif déjà écrit.
  let t = role === 'loop' || role === 'other' ? null : beat.tracks.find((x) => x.role === role && (!loop || x.mode === 'loop' || !hasEvents(x)));
  if (!t && beat.tracks.length >= MAX_TRACKS) return toast('La boîte à rythmes est pleine : retire une piste');
  beatMark();
  if (!t) beat.tracks.push(t = newTrack(role, uniqueLabel(ROLES[role].label)));
  guard(() => assign(t, s, false))();
  toast(`« ${s.name} » est dans la boîte à rythmes, piste ${t.label}`);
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
const hasEvents = (t) => (t.mode === 'loop' ? Boolean(t.id) : t.mode === 'drum' ? t.steps.some(Boolean) : t.notes.length > 0);
async function renderLoop(repeats) {
  await readyHits();
  if (!beat.tracks.some((t) => audible(t) && hasEvents(t) && (t.id ? hits.has(t.id) : t.synth))) throw new Error('Rien à exporter : ajoute des pas ou des notes');
  audioContext();
  const rate = 44100, length = stepLength(), count = cycleSteps() * repeats, frames = Math.round(count * length * rate);
  const c = new OfflineAudioContext(2, frames + rate * 4, rate), g = buildGraph(c);
  mix(g, 0.8);
  for (let n = 0; n < count; n++) playStep(g, n, n * length + swingOf(n, length), length);
  // Comme à l'écoute, le premier coup du tour suivant coupe la queue du dernier.
  for (const [id, voice] of g.voices) {
    const t = beat.tracks.find((x) => x.uid === id);
    const first = t.mode === 'drum' ? t.steps.findIndex(Boolean) : Math.min(...t.notes.map((n) => n.s));
    fade(voice, (count + first) * length + swingOf(first, length));
  }
  for (const on of g.loops.values()) fade(on, count * length);
  const out = await c.startRendering();
  // La résonance qui dépasse revient au début : la boucle s'enchaîne sans coupure.
  return wavBlob([0, 1].map((side) => {
    const data = out.getChannelData(side), loop = data.slice(0, frames);
    for (let i = frames; i < data.length; i++) loop[(i - frames) % frames] += data[i];
    return loop;
  }), rate);
}
// Fichier MIDI : un canal par piste mélodique, la batterie sur le canal 10.
function midiBlob(repeats) {
  const NOTE = { kick: 36, snare: 38, clap: 39, hat: 42, openhat: 46, perc: 56, tom: 45, cymbal: 49 };
  const PROGRAM = { piano: 0, epiano: 4, bell: 14, guitar: 25, bass: 38, sub808: 39, strings: 48, brass: 61, lead: 81, pluck: 45, pad: 89, synth: 90 };
  const tracks = beat.tracks.filter((t) => audible(t) && hasEvents(t) && t.mode !== 'loop' && t.role !== 'loop');
  if (!tracks.length) return null;
  // Le motif est répété sur toute la durée des boucles.
  const total = cycleSteps(), end = total * repeats * 24;
  const tick = (step) => step * 24 + (step % 2 ? Math.round(beat.swing * 12) : 0);
  const varint = (v) => { const out = [v & 127]; while ((v >>>= 7)) out.unshift((v & 127) | 128); return out; };
  const text = (type, value) => { const bytes = [...new TextEncoder().encode(value)]; return [0xff, type, ...varint(bytes.length), ...bytes]; };
  const u32 = (v) => [v >>> 24, (v >>> 16) & 255, (v >>> 8) & 255, v & 255];
  // [instant, ordre, octets] : à instant égal, les notes s'éteignent avant que d'autres s'allument.
  const chunk = (events) => {
    events.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    let at = 0;
    const body = [];
    for (const [time, , bytes] of events) { body.push(...varint(time - at), ...bytes); at = time; }
    body.push(...varint(Math.max(0, end - at)), 0xff, 0x2f, 0);
    return [0x4d, 0x54, 0x72, 0x6b, ...u32(body.length), ...body];
  };
  const tempo = Math.round(60e6 / beatBpm());
  const chunks = [chunk([[0, 0, text(3, beat.name)], [0, 0, [0xff, 0x51, 3, tempo >> 16, (tempo >> 8) & 255, tempo & 255]], [0, 0, [0xff, 0x58, 4, 4, 2, 24, 8]]])];
  let melodic = 0;
  for (const t of tracks) {
    const channel = t.mode === 'drum' ? 9 : [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15][melodic++ % 15];
    const events = [[0, 0, text(3, t.label)]];
    if (channel !== 9) events.push([0, 0, [0xc0 | channel, PROGRAM[t.synth] ?? 80]]);
    const note = (from, to, key, v) => events.push([from, 2, [0x90 | channel, key, clamp(Math.round(v * 127), 1, 127)]], [to, 1, [0x80 | channel, key, 0]]);
    for (let at = 0; at < repeats * total; at += totalSteps()) {
      if (t.mode === 'drum') t.steps.forEach((v, s) => { if (v) note(tick(at + s), tick(at + s) + 12, NOTE[t.role] ?? 75, v); });
      else for (const n of t.notes) note(tick(at + n.s), tick(at + n.s + n.l), n.n, n.v);
    }
    chunks.push(chunk(events));
  }
  const head = [0x4d, 0x54, 0x68, 0x64, ...u32(6), 0, 1, 0, chunks.length, 0, 96];
  return new Blob([new Uint8Array([...head, ...chunks.flat()])], { type: 'audio/midi' });
}
// Le tempo et la tonalité dans le nom : l'analyse du serveur les reprend.
function loopName() {
  const time = new Date().toTimeString().slice(0, 8).replaceAll(':', '');
  const tuned = beat.scale !== 'chrom' && beat.tracks.some((t) => t.mode === 'notes' && t.notes.length);
  const key = tuned ? ` ${beat.key}${chordScale()[2] === 3 ? 'min' : 'maj'}` : '';
  return `${beat.name.replace(/[\\/:*?"<>|.]+/g, ' ').trim() || 'Rythme'}${key} ${Math.round(beatBpm())}bpm ${time}`;
}
function offerFile(blob, name) {
  const url = URL.createObjectURL(blob);
  h('a', { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
const repeats = () => Number($('#beat-reps').value);
async function downloadLoop() {
  offerFile(await renderLoop(repeats()), `${loopName()}.wav`);
}
function downloadMidi() {
  const blob = midiBlob(repeats());
  if (!blob) throw new Error('Rien à exporter en MIDI');
  offerFile(blob, `${loopName()}.mid`);
}
async function saveLoop() {
  const wav = await renderLoop(repeats()), midi = midiBlob(repeats()), file = loopName(), name = `Rythmes de ${me.username}`;
  const pack = (await api('/api/packs')).find((p) => p.name === name && p.editable && p.source === 'up');
  const data = new FormData();
  // L'ordre compte : le serveur lit ces champs avant les fichiers.
  data.append('name', name);
  data.append('visibility', 'private');
  if (pack) data.append('target', pack.id);
  data.append('files', wav, `${file}.wav`);
  if (midi) data.append('files', midi, `${file}.mid`);
  const r = await fetch('/api/packs', { method: 'POST', body: data });
  const result = await r.json().catch(() => null);
  if (!r.ok) throw new Error(result?.error || `Erreur ${r.status}`);
  await Promise.all([loadFacets(), loadTree()]);
  // L'analyse du nouveau fichier (forme d'onde, tempo) se termine en arrière-plan.
  watchScan();
  const see = $('#beat-saved');
  see.hidden = false;
  see.onclick = () => openPack(result.id);
  toast(`« ${file} » ajouté à « ${name} »${midi ? ' (WAV et MIDI)' : ''}`);
}
