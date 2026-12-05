'use strict';
/* ---------- boîte à rythmes : motifs, lead en boucle, son et export ---------- */
const BAR = 16, MAX_ROWS = 24, BAR_CHOICES = [1, 2, 4, 8];
// rôle, libellé, son intégré (vide : aucun), catégorie de la bibliothèque.
const ROLES = Object.fromEntries([
  ['kick', 'Kick', 'kick', 'kick'], ['snare', 'Snare', 'snare', 'snare'], ['clap', 'Clap', 'clap', 'clap'],
  ['hat', 'Hat', 'hat', 'hat'], ['openhat', 'Hat ouvert', 'openhat', 'hat'], ['perc', 'Perc', 'perc', 'perc'],
  ['808', '808', '808', '808'], ['tom', 'Tom', 'tom', 'tom'], ['cymbal', 'Cymbale', 'cymbal', 'cymbal'],
  ['vocal', 'Voix', '', 'vocal'], ['fx', 'FX', '', 'fx'], ['other', 'Son', '', ''],
].map(([role, label, synth, cat]) => [role, { label, synth, cat }]));
const PATTERN_ROLES = ['kick', 'snare', 'clap', 'hat', 'openhat', 'perc', '808'];

// « x » : un coup, « o » : un coup léger, « . » : un silence. Une ligne de 32 pas couvre deux mesures.
const P = (kick, snare, clap, hat, openhat, perc, bass) => ({ kick, snare, clap, hat, openhat, perc, 808: bass });
const FOUR = 'x...x...x...x...', BACK = '....x.......x...', OFF = '..x...x...x...x.', EIGHT = 'x.x.x.x.x.x.x.x.', SIXTEEN = 'xoxoxoxoxoxoxoxo', HALF = '........x.......';
const STYLES = {
  house: ['House', 124, [
    ['Classique', P(FOUR, '', BACK, OFF, '', '...x......x..x..')],
    ['Groovy', P('x...x...x...x..o', '', BACK, 'o..oo..oo..oo..o', OFF, '.......x.o.....x')],
    ['Peak time', P(FOUR, '....o.......o..o', BACK, SIXTEEN, OFF, '')]]],
  deephouse: ['Deep house', 120, [
    ['Classique', P(FOUR, '', BACK, '.o.o.o.o.o.o.o.o', OFF, '..........x.....')],
    ['Feutré', P(FOUR, '', '....x.......x..o', 'o...o...o...o...', OFF, '...o..o....o..o.')],
    ['Swing', P('x...x...x..ox...', '', BACK, '.xo..xo..xo..xo.', '..............x.', '......x.........')]]],
  techhouse: ['Tech house', 126, [
    ['Classique', P(FOUR, '', BACK, 'o.o.o.o.o.o.o.oo', OFF, '...x..x....x..x.')],
    ['Roulant', P(FOUR, '', BACK, 'ooxoooxoooxoooxo', OFF, 'x..x..x...x..x..')],
    ['Sec', P(FOUR, '.......o........', BACK, 'o.oo..o.o.oo..o.', '......x.......x.', '..x..x...x..x...', '...o......o.....')]]],
  jersey: ['Jersey club', 138, [
    ['Classique', P('x...x...x..x..x.', '', BACK, EIGHT, '', '..x.......x....x')],
    ['Rebond', P('x...x...x..x.xx.', '', BACK, 'xoxoxoxoxoxoxoxo', '', '.......x.......x')],
    ['Chaud', P('x...x...x.x..x..x...x...x.x..xx.', '', BACK, 'x.x.x.x.x.x.xxxx', '..............x.', '...x......x.....')]]],
  garage: ['UK garage', 132, [
    ['2-step', P('x.........x.....', '', BACK, '..xo.x.x..xo.x.o', '', '.......o.......o')],
    ['Shuffle', P('x......x..x.....', BACK, '', 'x.xo.xx.x.xo.xx.', '..x.......x.....', '...........o...o')],
    ['4x4', P(FOUR, '', BACK, '.ox..ox..ox..ox.', OFF, '.......x........')]]],
  techno: ['Techno', 132, [
    ['Classique', P(FOUR, '', BACK, 'oo.ooo.ooo.ooo.o', OFF, '......x......x..')],
    ['Hypnotique', P(FOUR, '', HALF, '..o...o...o...o.', '', '...o..o..o..o..o')],
    ['Industriel', P('x...x...x...x..x', '............x...', BACK, SIXTEEN, OFF, 'x.....x..x......')]]],
  trance: ['Trance', 138, [
    ['Classique', P(FOUR, '', BACK, 'oooooooooooooooo', OFF, '')],
    ['Montée', P(FOUR, 'o...o...o.o.oxxx', BACK, EIGHT, OFF, '')],
    ['Uplifting', P(FOUR, '', BACK, '.o.o.o.o.o.o.o.o', OFF, '..........o.....')]]],
  hardstyle: ['Hardstyle', 150, [
    ['Classique', P(FOUR, '', '', '', OFF, '')],
    ['Clap', P(FOUR, '', BACK, 'o.o.o.o.o.o.o.o.', OFF, '')],
    ['Galop', P('x...x...x...x.xx', '', BACK, '', OFF, '')]]],
  trap: ['Trap', 140, [
    ['Classique', P('x......x..x.....', '', HALF, 'x.x.x.x.x.x.xxxx', '', '', 'x......x..x.....')],
    ['Rolls', P('x.....x...x..x..', HALF, '', 'x.x.xxxxx.x.x.xxx.x.xxx.x.xxxxxx', '..............x.', '', 'x.....x...x..x..')],
    ['Aéré', P('x..........x....', '', HALF, 'x...x...x...x.xx', '......x.........', '...o.......o....', 'x..........x....')]]],
  drill: ['Drill', 142, [
    ['UK', P('x.........x.....x..x......x.....', '........x..................x....', '', 'x..x..x.x..x..x.x..x..x.x..x.xxx', '', '', 'x.........x.....x..x......x.....')],
    ['NY', P('x.....x...x.....x.....x..x......', '', '........x.................x.....', 'x..x..x..x..x.x.x..x..x..x..xxxx', '', '...........o...............o....', 'x.....x...x.....x.....x..x......')],
    ['Sombre', P('x..........x....', '........x.......', '..............x.', 'x..x..x...x..x..', '', '', 'x..........x....')]]],
  phonk: ['Phonk', 130, [
    ['Classique', P('x.....x.x.....x.', '', BACK, EIGHT, '', 'x..x..x.x.x..x..', 'x.....x.x.....x.')],
    ['Drift', P('x...x...x...x...', BACK, BACK, EIGHT, OFF, 'x.x..x.x..x.x...', 'x..x..x.x..x..x.')],
    ['Memphis', P('x......x.x......', BACK, '', 'x.xxx.x.x.xxx.x.', '', 'x...x.x...x.x...', 'x......x.x......')]]],
  boombap: ['Boom bap', 90, [
    ['Classique', P('x......x.xx.....', BACK, '', EIGHT, '', '')],
    ['Golden', P('x.x.......xx..x.', BACK, '', 'x.o.x.o.x.o.x.o.', '..............x.', '')],
    ['Dusty', P('x..x......x..x..', '....x..o....x...', '', 'o.x.o.x.o.x.o.xx', '', '...........o....')]]],
  hiphop: ['Hip-hop', 95, [
    ['Classique', P('x..x......x..x..', BACK, '', 'x.o.x.o.x.o.x.o.', '', '')],
    ['Bounce', P('x......x..x.....', '', BACK, 'x.x.xxx.x.x.x.x.', '......x.........', '...o.......o....', 'x......x..x.....')],
    ['West coast', P('x.....x.x.....x.', '', BACK, SIXTEEN, '', '..o...o...o...o.')]]],
  lofi: ['Lo-fi', 80, [
    ['Classique', P('x......o..x.....', BACK, '', 'x.o.x.o.x.o.x.oo', '', '...........o....')],
    ['Sieste', P('x.........x.....', BACK, '', 'x...x...x...x...', '', '.......o........')],
    ['Bancal', P('x..o......x..o..', '....x.......x..o', '', 'o.x.o.xoo.x.o.x.', '', '..o.......o.....')]]],
  rnb: ['R&B', 70, [
    ['Classique', P('x......x.x......', '', BACK, SIXTEEN, '', '', 'x......x.x......')],
    ['Slow jam', P('x.........x.....', BACK, '', 'x.o.x.o.x.o.x.oo', '', '..........o.....', 'x.........x.....')],
    ['Moderne', P('x......x..x..x..', '', HALF, 'x.x.xxx.x.x.x.xx', '..............x.', '....o...........', 'x......x..x..x..')]]],
  dembow: ['Reggaeton', 95, [
    ['Dembow', P(FOUR, '...x..x....x..x.', '', EIGHT, '', '')],
    ['Perreo', P(FOUR, '...x..x....x..x.', '............x...', 'x.xox.xox.xox.xo', '..............x.', '..o.......o.....')],
    ['Moderne', P('x...x...x...x...', '...x..x....x..x.', '', 'o.o.o.o.o.o.o.oo', '', '......x.......x.', 'x..x....x..x....')]]],
  dancehall: ['Dancehall', 102, [
    ['Classique', P(FOUR, '...x..x....x..x.', '', OFF, '', '....o.......o...')],
    ['Bashment', P('x..x..x.x..x..x.', '...x..x....x..x.', '', EIGHT, '', '..........o..o..')],
    ['Léger', P('x.......x.......', '...x..x....x..x.', '', 'x...x...x...x...', '......x.........', '')]]],
  moombahton: ['Moombahton', 108, [
    ['Classique', P(FOUR, '...x..x....x..x.', '............x...', 'x.o.x.o.x.o.x.o.', '', '')],
    ['Club', P(FOUR, '...x..x....x..x.', BACK, SIXTEEN, OFF, '')],
    ['Percus', P(FOUR, '...x..x....x..x.', '', EIGHT, '', 'x.x..x.x..x..x.x')]]],
  afrobeat: ['Afrobeat', 105, [
    ['Classique', P('x......x..x.....', '', '...x..x.....x...', 'x.xox.x.x.xox.x.', '', 'x..x..x...x.x...')],
    ['Afropop', P('x..x....x..x....', '......x.......x.', '...x.......x....', EIGHT, '', '..o..o.o..o..o.o')],
    ['Percus', P('x.......x.x.....', '', BACK, 'x.xx.xx.x.xx.xx.', '..............x.', 'x..x.x..x..x.x..')]]],
  amapiano: ['Amapiano', 112, [
    ['Classique', P(FOUR, '', BACK, '..o.oo.o..o.oo.o', '', 'o.o.o.o.o.o.o.o.', '...x..x...x..x..')],
    ['Log drum', P(FOUR, '', '....x.......x..o', 'o.oo.o.oo.oo.o.o', '', '.......x.......x', 'x..x...x..x.x...')],
    ['Doux', P('x.......x.......', '', BACK, '..o...o...o...o.', '', 'o..o..o.o..o..o.', '......x.......x.')]]],
  bailefunk: ['Baile funk', 130, [
    ['Tamborzão', P('x..x..x...x.x...', '', BACK, EIGHT, '', '.x....x..x....x.')],
    ['Montagem', P('x..x..x.x..x..x.', '', '......x.......x.', SIXTEEN, '', '..x.......x.....', 'x..x..x.x..x..x.')],
    ['Automotivo', P('x..x...x..x.x...', '....x.......x..x', '', 'x...x...x...x...', OFF, 'xx....x.xx....x.')]]],
  dnb: ['Drum and bass', 174, [
    ['Two-step', P('x.........x.....', BACK, '', EIGHT, '', '')],
    ['Roller', P('x.........x.....', '....x..o.o..x...', '', 'x.xox.xox.xox.xo', '', '')],
    ['Neurofunk', P('x.x.......x..x..', BACK, '', 'oooooooooooooooo', '..x.............', '')]]],
  jungle: ['Jungle', 168, [
    ['Amen', P('x.x.......xx....x.x.......x.....', '....x..o.o..x..o....x..o.o....x.', '', EIGHT, '', '')],
    ['Think', P('x.....x...x.....', '....x..o.x..x...', '', 'x.x.x.x.x.x.x.x.', '......x.......x.', '')],
    ['Chopé', P('x.x...x...x....x', '....x..x.o..x.o.', '', 'x.x.xxx.x.x.x.xx', '', '...o......o.....')]]],
  dubstep: ['Dubstep', 140, [
    ['Classique', P('x.........x.....', HALF, '', EIGHT, '', '', 'x.........x.....')],
    ['Riddim', P('x..............x', HALF, HALF, 'x...x...x...x...', OFF, '', 'x..x..x.........')],
    ['Brostep', P('x.x.......x..x..', HALF, '', 'x.x.xxx.x.x.x.xx', '', '', 'x.x.......x..x..')]]],
  futurebass: ['Future bass', 150, [
    ['Classique', P('x.......x.x.....', '', HALF, 'x.x.x.x.x.x.xxx.', '', '', 'x.......x.x.....')],
    ['Rebond', P('x..x......x..x..', '', HALF, 'x.x.xxx.x.x.xxxx', '......x.........', '', 'x..x......x..x..')],
    ['Drop', P('x.....x.x.x.....', HALF, HALF, EIGHT, '..............x.', '', 'x.....x.x.x.....')]]],
  disco: ['Disco', 118, [
    ['Classique', P(FOUR, BACK, '', EIGHT, OFF, '')],
    ['Funky', P(FOUR, BACK, BACK, 'xooxxooxxooxxoox', OFF, '..o..o....o..o..')],
    ['Nu disco', P(FOUR, '', BACK, '.o.o.o.o.o.o.o.o', OFF, 'x.....x.x.....x.')]]],
  funk: ['Funk', 105, [
    ['Classique', P('x.x.......xx....', '....x..o.o..x..o', '', SIXTEEN, '', '')],
    ['Breakbeat', P('x.x.....x.x..x..', '....x..o.o..x...', '', EIGHT, '..............x.', '')],
    ['Syncopé', P('x..x..x...x..x..', '....x....o..x..o', '', 'xooxxooxxooxxoox', '', '.......o.......o')]]],
  synthwave: ['Synthwave', 100, [
    ['Classique', P('x.......x.......', BACK, '', EIGHT, '', '')],
    ['Drive', P(FOUR, BACK, BACK, SIXTEEN, '', '')],
    ['Rétro', P('x.......x.x.....', BACK, '', EIGHT, '..............x.', '')]]],
  pop: ['Pop', 116, [
    ['Classique', P('x.......x.x.....', '', BACK, EIGHT, '', '')],
    ['Dansante', P(FOUR, '', BACK, OFF, '', '..........x.....')],
    ['Ballade', P('x......x........', HALF, '', EIGHT, '', '')]]],
  rock: ['Rock', 112, [
    ['Classique', P('x.......x.x.....', BACK, '', EIGHT, '', '')],
    ['Énergique', P('x.x.....x.x.....', BACK, '', 'x.x.x.x.x.x.x.x.', '', '')],
    ['Stade', P('x.x.....x.x.....', BACK, BACK, 'x...x...x...x...', '', '')]]],
};
const STYLE_GROUPS = [
  ['House et club', ['house', 'deephouse', 'techhouse', 'jersey', 'garage']],
  ['Techno et trance', ['techno', 'trance', 'hardstyle']],
  ['Hip-hop', ['trap', 'drill', 'phonk', 'boombap', 'hiphop', 'lofi', 'rnb']],
  ['Latino et afro', ['dembow', 'dancehall', 'moombahton', 'afrobeat', 'amapiano', 'bailefunk']],
  ['Bass music', ['dnb', 'jungle', 'dubstep', 'futurebass']],
  ['Autres', ['disco', 'funk', 'synthwave', 'pop', 'rock']],
];
// Catégories d'une boucle qui peut mener le morceau, avec leur poids au tirage.
const LEAD_CATS = [['lead', 5], ['melody', 5], ['synth', 3], ['pluck', 3], ['arp', 3], ['keys', 3], ['guitar', 2], ['chord', 2], ['strings', 1], ['brass', 1], ['pad', 1], ['vocal', 1]];

let store = null, beat = null;
const beatPast = [], beatFuture = [];
const uid = () => Math.random().toString(36).slice(2, 10);
const clamp = (v, low, high) => Math.min(high, Math.max(low, v));
const pickOne = (list) => list[Math.floor(Math.random() * list.length)];
const drumSteps = () => beat.bars * BAR;
const beatBpm = () => clamp(Number(bpmInput.value) || 130, 40, 300);
const stepLength = () => 60 / beatBpm() / 4;
const swingOf = (step, length) => (step % 2 ? beat.swing * length * 0.5 : 0);
const gcd = (a, b) => (b ? gcd(b, a % b) : a);
/** Longueur d'un tour complet : la batterie et la lead retombent ensemble au début. */
function cycleSteps() {
  const drums = drumSteps(), lead = beat.lead?.steps || 0;
  if (!lead) return drums;
  const bars = Math.ceil(lead / BAR) * BAR, both = (drums * bars) / gcd(drums, bars);
  return both <= 512 ? both : Math.ceil(bars / drums) * drums;
}

/* ---------- morceaux ---------- */
function newRow(role, label, steps = drumSteps()) {
  return {
    uid: uid(), role, label: label || ROLES[role].label, id: null, name: '', pack: null, key: '', root: null,
    vol: role === 'hat' || role === 'openhat' ? 0.6 : 0.8, pan: 0, tune: 0, verb: 0, mute: false, solo: false, lock: false, follow: role === '808',
    steps: Array(steps).fill(0),
  };
}
function uniqueLabel(base) {
  let label = base;
  for (let i = 2; beat.rows.some((r) => r.label === label); i++) label = `${base} ${i}`;
  return label;
}
const lineSteps = (role, line, length) => Array.from({ length }, (_, i) => {
  const hit = line?.[i % line.length];
  if (hit === 'o') return 0.45;
  if (hit !== 'x') return 0;
  return role !== 'hat' ? 1 : i % 4 === 0 ? 0.9 : i % 2 ? 0.6 : 0.75;
});
function resizeSong(song, bars) {
  const total = bars * BAR;
  for (const row of song.rows) {
    const old = row.steps.length;
    row.steps = Array.from({ length: total }, (_, i) => row.steps[i % old] || 0);
  }
  song.bars = bars;
}
/** Pose un motif du genre ; les pistes verrouillées gardent le leur. */
function applyPattern(song, genre, variant) {
  const lines = STYLES[genre][2][variant][1];
  const needed = Math.max(1, ...Object.values(lines).map((l) => Math.ceil((l?.length || 0) / BAR)));
  if (song.bars < needed) resizeSong(song, needed);
  const done = new Set();
  for (const role of PATTERN_ROLES) {
    if (lines[role] && !song.rows.some((r) => r.role === role) && song.rows.length < MAX_ROWS) song.rows.push(newRow(role, undefined, song.bars * BAR));
  }
  for (const row of song.rows) {
    // Une seconde piste du même rôle (« Kick 2 ») appartient à l'utilisateur.
    if (!PATTERN_ROLES.includes(row.role) || done.has(row.role)) continue;
    done.add(row.role);
    if (!row.lock) row.steps = lineSteps(row.role, lines[row.role], song.bars * BAR);
  }
  song.genre = genre;
  song.variant = variant;
}
/** Un motif neuf, fidèle au genre : un de ses motifs, puis des coups déplacés, ajoutés ou retirés. */
function randomPattern(song) {
  const variants = STYLES[song.genre][2];
  applyPattern(song, song.genre, Math.floor(Math.random() * variants.length));
  const chance = (p) => Math.random() < p, done = new Set();
  for (const row of song.rows) {
    if (row.lock || done.has(row.role)) continue;
    done.add(row.role);
    const s = row.steps, total = s.length;
    for (let i = 1; i < total; i++) {
      if (row.role === 'hat') {
        if (!s[i] && chance(0.09)) s[i] = 0.4;
        else if (s[i] && i % 4 && chance(0.1)) s[i] = 0;
      } else if (row.role === 'kick' || row.role === '808') {
        if (i % 4 === 0) continue;
        if (!s[i] && !s[i - 1] && chance(0.05)) s[i] = 0.85;
        else if (s[i] && chance(0.2)) s[i] = 0;
      } else if (row.role === 'perc') {
        if (!s[i] && i % 2 && chance(0.07)) s[i] = 0.6;
        else if (s[i] && chance(0.2)) s[i] = 0;
      } else if (row.role === 'openhat' && i % BAR === 14 && chance(0.25)) s[i] = 0.7;
    }
    // Petite relance à la fin du motif.
    if ((row.role === 'snare' || row.role === 'clap') && s.some(Boolean) && chance(0.4)) {
      for (const back of pickOne([[1], [2, 1], [3, 1], [3, 2, 1]])) s[total - back] ||= 0.45 + 0.1 * (3 - back);
    }
  }
  // La 808 suit le kick là où elle existe.
  const kick = song.rows.find((r) => r.role === 'kick'), bass = song.rows.find((r) => r.role === '808');
  if (kick && bass && !bass.lock && bass.steps.some(Boolean)) bass.steps = kick.steps.map((v) => (v ? 1 : 0));
  song.variant = -1;
}
function freshSong(name = 'Mon rythme') {
  const key = NOTES.includes(PREFS.projectKey) ? PREFS.projectKey : 'A';
  const song = { v: 3, name, genre: 'house', variant: 0, bpm: beatBpm(), bars: 1, swing: 0, key, mode: PREFS.projectMode === 'maj' ? 'maj' : 'min', rows: [], lead: null };
  song.rows = PATTERN_ROLES.map((role) => newRow(role, undefined, BAR));
  applyPattern(song, 'house', 0);
  return song;
}

/* ---------- reprise des rythmes des versions précédentes (l'ancien enregistrement reste tel quel) ---------- */
function fromV2(old) {
  const bars = BAR_CHOICES.find((b) => b >= (old.bars || 1)) || 8, total = bars * BAR;
  const song = { ...freshSong(old.name || 'Mon rythme'), bars, bpm: old.bpm || beatBpm(), swing: old.swing || 0, rows: [], genre: STYLES[old.style] ? old.style : 'house', variant: -1, key: old.key || 'A' };
  const length = (old.bars || 1) * BAR;
  for (const t of old.tracks || []) {
    if (t.mode === 'loop') {
      if (t.id && !song.lead) song.lead = newLead({ id: t.id, name: t.name, pack_id: t.pack, bpm: t.loopBpm });
      continue;
    }
    const role = t.role === 'loop' ? 'other' : t.role;
    if (!ROLES[role] || (t.mode === 'notes' && role !== '808') || song.rows.length >= MAX_ROWS) continue;
    const row = newRow(role, t.label, total);
    Object.assign(row, { id: t.id || null, name: t.name || '', pack: t.pack || null, vol: t.vol ?? row.vol, pan: t.pan || 0, mute: Boolean(t.mute) });
    const hits = Array(length).fill(0);
    if (t.mode === 'drum') (t.steps || []).forEach((v, i) => { if (i < length) hits[i] = v; });
    else for (const n of t.notes || []) if (n.s < length) hits[n.s] = n.v || 1;
    row.steps = Array.from({ length: total }, (_, i) => hits[i % length]);
    // Une piste jamais écrite ni remplie n'apporte rien.
    if (row.id || row.steps.some(Boolean)) song.rows.push(row);
  }
  return song;
}
function fromV1(old) {
  if (!old?.lanes?.length) return null;
  const song = freshSong();
  Object.assign(song, { swing: old.swing || 0, genre: STYLES[old.style] ? old.style : 'house', variant: -1, rows: [] });
  for (const lane of old.lanes) {
    const role = ROLES[lane.role] ? lane.role : 'other', row = newRow(role, lane.label, BAR);
    Object.assign(row, { id: lane.id || null, name: lane.name || '', vol: lane.vol ?? row.vol, mute: Boolean(lane.mute), steps: Array.from({ length: BAR }, (_, i) => (lane.on?.[i] ? 1 : 0)) });
    song.rows.push(row);
  }
  return song;
}
function upgradeSong(song) {
  song.bars = BAR_CHOICES.includes(song.bars) ? song.bars : 1;
  if (!STYLES[song.genre]) song.genre = 'house';
  for (const row of song.rows) {
    if (!ROLES[row.role]) row.role = 'other';
    row.steps = Array.from({ length: song.bars * BAR }, (_, i) => row.steps?.[i] || 0);
  }
}
function saveBeat() {
  if (!store) return;
  beat.bpm = beatBpm();
  store.songs[store.current] = beat;
  try {
    localStorage.setItem(`lb-beats3:${store.owner}`, JSON.stringify({ current: store.current, songs: store.songs }));
  } catch {
    toast('Rythme non enregistré : le stockage de l’application est plein');
  }
}
// Les rythmes sont rangés par compte.
function openStore() {
  if (store?.owner === me.username) return;
  stopBeat();
  const owner = me.username;
  const read = (key) => { try { return JSON.parse(localStorage.getItem(key)); } catch { return null; } };
  const saved = read(`lb-beats3:${owner}`);
  let songs = saved?.songs?.length ? saved.songs : null;
  let current = saved?.current || 0;
  if (!songs) {
    const older = read(`lb-beats:${owner}`);
    songs = older?.songs?.length ? older.songs.map(fromV2) : [fromV1(read('lb-beat')) || freshSong()];
    current = older?.current || 0;
  }
  songs.forEach(upgradeSong);
  store = { owner, current: clamp(current, 0, songs.length - 1), songs };
  beat = songs[store.current];
  beatPast.length = beatFuture.length = 0;
  if (!saved && beat.bpm) setTempo(beat.bpm);
  saveBeat();
}
function openSong(index) {
  store.current = index;
  beat = store.songs[index];
  beatPast.length = beatFuture.length = 0;
  setTempo(beat.bpm);
  saveBeat();
  if (beatOn) readySounds();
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
  if (beatOn) readySounds();
  renderBeat();
}
const beatRedo = () => beatUndo(beatFuture, beatPast);

/* ---------- lead : longueur de la boucle et étirement sans changer la hauteur ---------- */
const newLead = (s, previous) => ({
  id: s.id, name: s.name, pack: s.pack_id || null, key: s.key || '', bpm: s.bpm || 0, steps: 0, span: 0,
  vol: previous?.vol ?? 0.8, tune: 0, keep: previous?.keep ?? true, verb: previous?.verb ?? 0.1, delay: previous?.delay ?? 0, mute: false, solo: false, lock: false,
});
/** Nombre de pas d'une boucle et durée utile du fichier ; sans tempo connu, la longueur la plus proche du projet. */
function loopFit(duration, bpm, near = beatBpm()) {
  if (!bpm) {
    const gap = (b) => Math.abs(Math.log(b / near)) + (b < 65 || b > 190 ? 1 : 0);
    bpm = [0.5, 1, 2, 4, 8, 16, 32].map((bars) => (bars * 240) / duration).sort((a, b) => gap(a) - gap(b))[0];
  }
  const bars = (duration * bpm) / 240, whole = Math.round(bars);
  if (whole && Math.abs(bars - whole) <= whole * 0.025) return { steps: whole * BAR, span: duration };
  // Une queue après la dernière mesure : seules les mesures entières tournent.
  const steps = bars > 1 ? Math.floor(bars) * BAR : Math.max(1, Math.round(bars * 4)) * 4;
  return { steps, span: Math.min(duration, (steps * 15) / bpm) };
}
const loopBpmOf = (lead) => (lead.span ? (lead.steps * 15) / lead.span : 0);

/**
 * Étire sans changer la hauteur : de courtes tranches reposées plus loin ou plus près, chacune
 * calée sur la forme d'onde de la précédente. Tout est pris en boucle : la fin rejoint le début.
 */
function stretchLoop(channels, outLength, rate) {
  const inLength = channels[0].length;
  const count = Math.max(4, Math.round(outLength / (rate * 0.022)));
  const hop = outLength / count, size = 2 * Math.ceil(hop), search = Math.round(rate * 0.012);
  const mono = new Float32Array(inLength);
  for (const c of channels) for (let i = 0; i < inLength; i++) mono[i] += c[i] / channels.length;
  const at = (i) => ((i % inLength) + inLength) % inLength;
  const out = channels.map(() => new Float32Array(outLength)), weight = new Float32Array(outLength);
  const window_ = Float32Array.from({ length: size }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * (i + 0.5)) / size));
  const overlap = Math.floor(size / 2);
  // Le décalage (±12 ms) qui, depuis `center`, ressemble le plus à la forme d'onde à `target`.
  const nearest = (center, target, short = 0) => {
    const score = (d, skip) => {
      let product = 0, energy = 1e-9;
      for (let i = 0; i < overlap; i += skip) {
        const x = mono[at(center + d + i)];
        product += x * mono[at(target + i)];
        energy += x * x;
      }
      const likeness = product / Math.sqrt(energy);
      return likeness > 0 ? likeness * (1 - (short * Math.abs(d)) / search) : likeness;
    };
    let best = 0, top = -Infinity;
    for (let d = -search; d <= search; d += 6) { const v = score(d, 6); if (v > top) { top = v; best = d; } }
    const coarse = best;
    top = -Infinity;
    for (let d = coarse - 5; d <= coarse + 5; d++) { const v = score(d, 3); if (v > top) { top = v; best = d; } }
    return best;
  };
  const alikeness = (i, j, length = overlap) => {
    let ab = 0, aa = 1e-9, bb = 1e-9;
    for (let n = 0; n < length; n++) {
      const a = mono[at(i + n)], b = mono[at(j + n)];
      ab += a * b; aa += a * a; bb += b * b;
    }
    return ab / Math.sqrt(aa * bb);
  };
  // La dernière tranche se prolonge exactement dans le premier temps.
  const lastTo = Math.round((count - 1) * hop), lastFrom = inLength - (outLength - lastTo);
  let previous = 0, placed = 0, beforeLast = [0, 0];
  for (let k = 0; k < count; k++) {
    const to = Math.round(k * hop), nominal = Math.round((k * inLength) / count);
    let from = nominal;
    if (k === count - 1) from = lastFrom;
    else if (k) {
      let target = previous + (to - placed);
      const left = count - 1 - k;
      // Sur un son tenu, les dernières tranches glissent peu à peu vers la phase imposée par la fin :
      // pas de creux au raccord. Un son sans phase nette (accord, bruit) n'y gagnerait rien.
      if (left <= 12) {
        const back = lastFrom - (lastTo - to), slip = nearest(target, back, 0.2);
        if (alikeness(target + slip, back) > 0.95) target += Math.round(slip / (left + 1));
      }
      from = nominal + nearest(nominal, target);
    }
    for (let i = 0; i < size; i++) {
      const o = (to + i) % outLength, s = at(from + i), w = window_[i];
      weight[o] += w;
      for (let c = 0; c < channels.length; c++) out[c][o] += channels[c][s] * w;
    }
    previous = from;
    placed = to;
    if (k === count - 2) beforeLast = [to, from];
  }
  for (const c of out) for (let i = 0; i < outLength; i++) c[i] /= weight[i] || 1;
  // Sur un accord, la phase imposée par la fin ne tombe pas toujours juste : fondu à puissance constante.
  const [to2, from2] = beforeLast, end = Math.min(outLength, to2 + size);
  const alike = Math.max(0, alikeness(from2 + lastTo - to2, lastFrom, end - lastTo));
  for (let o = lastTo; o < end; o++) {
    const u = window_[o - to2], v = window_[o - lastTo];
    const lift = (u + v) / Math.sqrt(u * u + v * v + 2 * u * v * alike);
    for (const c of out) c[o] *= lift;
  }
  return out;
}
/** Les `span` premières secondes du fichier, ramenées à `seconds` secondes. */
function stretchBuffer(source, span, seconds) {
  const rate = source.sampleRate, used = Math.min(source.length, Math.round(span * rate));
  const channels = Array.from({ length: Math.min(2, source.numberOfChannels) }, (_, i) => source.getChannelData(i).subarray(0, used));
  const length = Math.max(1, Math.round(seconds * rate));
  const out = new AudioBuffer({ length, numberOfChannels: channels.length, sampleRate: rate });
  stretchLoop(channels, length, rate).forEach((data, i) => out.copyToChannel(data, i));
  return out;
}
const stretched = new Map();
let stretchTimer = 0, stretchWanted = '';
/** Comment faire sonner la lead à ce tempo : fichier d'origine ou version étirée, vitesse et durée utile. */
function leadPlan(lead, buffer, now = false) {
  const target = lead.steps * stepLength(), vinyl = { buffer, span: lead.span, rate: lead.span / target, key: 'v' };
  if (!lead.keep) return vinyl;
  const pitch = 2 ** (lead.tune / 12);
  if (Math.abs(lead.span / target - 1) < 0.002 && !lead.tune) return vinyl;
  const key = `${lead.id}|${lead.steps}|${lead.span.toFixed(4)}|${beatBpm()}|${lead.tune}`;
  const build = () => {
    // Plus long de « pitch », puis rejoué plus vite : la hauteur monte, la durée reste.
    stretched.set(key, stretchBuffer(buffer, lead.span, target * pitch));
    if (stretched.size > 8) stretched.delete(stretched.keys().next().value);
  };
  if (!stretched.has(key) && now) build();
  const ready = stretched.get(key);
  if (ready) return { buffer: ready, span: ready.duration, rate: pitch, key };
  // Pendant le calcul (ou tant que le tempo bouge), la boucle suit déjà le tempo, à la façon d'un vinyle.
  if (stretchWanted !== key) {
    stretchWanted = key;
    clearTimeout(stretchTimer);
    stretchTimer = setTimeout(build, 180);
  }
  return vinyl;
}

/* ---------- son ---------- */
let beatOn = false, beatTimer = 0, beatRun = 0, beatStep = 0, beatNext = 0, beatGraph = null, beatMonitor = null;
const hits = new Map(), upcoming = [];
// Linéaire jusqu'à 0,7 puis arrondi : un mélange chargé ne claque pas.
const SOFT = Float32Array.from({ length: 2049 }, (_, i) => {
  const x = (i - 1024) / 512, a = Math.abs(x);
  return Math.sign(x) * (a < 0.7 ? a : 0.7 + 0.3 * Math.tanh((a - 0.7) / 0.3));
});
const loadHit = (id) => (hits.has(id) ? Promise.resolve(hits.get(id)) : loadSample(id).then((buffer) => (hits.set(id, buffer), buffer)));
const broken = new Set();
function fitLead(lead, buffer) {
  Object.assign(lead, loopFit(buffer.duration, lead.bpm));
  // La batterie s'allonge pour couvrir toute la boucle.
  const bars = BAR_CHOICES.find((b) => b * BAR >= lead.steps) || 8;
  if (bars > beat.bars) resizeSong(beat, bars);
}
/** Charge tous les fichiers du morceau ; un fichier illisible n'empêche pas les autres de jouer. */
async function readySounds() {
  const song = beat, failed = [];
  const read = (item, then) => loadHit(item.id).then((buffer) => {
    broken.delete(item.id);
    then(buffer);
  }).catch(() => { broken.add(item.id); failed.push(item.name); });
  const jobs = song.rows.filter((r) => r.id).map((row) => read(row, (buffer) => {
    if (row.role === '808' && row.root == null) row.root = rootOf({ key: row.key }, buffer);
  }));
  const lead = song.lead;
  if (lead) {
    jobs.push(read(lead, (buffer) => {
      if (song !== beat || lead.steps) return;
      fitLead(lead, buffer);
      saveBeat();
      renderBeat();
    }));
  }
  await Promise.all(jobs);
  if (failed.length) {
    toast(`Impossible de lire : ${failed.join(', ')}`);
    renderBeat();
  }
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
  return { c, out, clip, verb, echoIn, echo, strips: new Map(), voices: new Map(), lead: null, sources: new Set() };
}
const soloing = () => beat.rows.some((r) => r.solo) || Boolean(beat.lead?.solo);
const audible = (t) => !t.mute && (t.solo || !soloing());
// Tranche de console : volume, panoramique, départs vers la réverbération et l'écho.
function strip(g, name, t, force) {
  let s = g.strips.get(name);
  if (!s) {
    s = { input: g.c.createGain(), pan: g.c.createStereoPanner(), verb: g.c.createGain(), echo: g.c.createGain(), room: g.c.createGain() };
    // En stéréo dès l'entrée : au centre, un son mono garde son niveau.
    s.input.channelCount = 2;
    s.input.channelCountMode = 'explicit';
    s.input.connect(s.pan).connect(g.out);
    s.pan.connect(s.verb).connect(g.verb);
    s.pan.connect(s.echo).connect(g.echoIn);
    s.room.connect(g.verb);
    g.strips.set(name, s);
  }
  s.input.gain.value = s.room.gain.value = force || audible(t) ? t.vol : 0;
  s.pan.pan.value = t.pan || 0;
  s.verb.gain.value = t.verb || 0;
  s.echo.gain.value = t.delay || 0;
  return s;
}
function mix(g, volume) {
  g.out.gain.value = volume;
  g.echo.delayTime.value = Math.min(2, stepLength() * 3);
  for (const row of beat.rows) if (g.strips.has(row.uid)) strip(g, row.uid, row);
  if (beat.lead && g.strips.has('lead')) strip(g, 'lead', beat.lead);
}
function fade(voice, time) {
  voice.gate.gain.setTargetAtTime(0, time, 0.004);
  voice.source.stop(time + 0.03);
}
function startSource(g, buffer, rate, level, input, time, offset = 0) {
  const source = g.c.createBufferSource(), env = g.c.createGain(), gate = g.c.createGain();
  source.buffer = buffer;
  source.playbackRate.value = rate;
  env.gain.value = level;
  source.connect(env).connect(gate).connect(input);
  g.sources.add(source);
  source.onended = () => g.sources.delete(source);
  source.start(time, offset);
  return { source, gate, time };
}
/** Note visée par la 808 : la tonique de la lead, transposition comprise. */
function bassPitch() {
  const lead = beat.lead;
  const pc = lead?.key ? NOTES.indexOf(lead.key.split(' ')[0]) : -1;
  return pc < 0 ? null : (((pc + lead.tune) % 12) + 12) % 12;
}
function rowShift(row) {
  const target = bassPitch();
  if (row.role !== '808' || !row.follow || row.root == null || target == null) return row.tune;
  return row.tune + ((((target - row.root) % 12) + 18) % 12) - 6;
}
// 808 intégrée : la tonique entre Mi1 et Ré#2.
const synthBass = (row) => 28 + ((((bassPitch() ?? Math.max(0, NOTES.indexOf(beat.key))) - 4) % 12) + 12) % 12 + row.tune;
/** Un coup d'une piste. `length` : temps jusqu'au coup suivant, pour la 808 intégrée. */
function playRow(g, row, velocity, time, length, force) {
  const input = strip(g, row.uid, row, force).input;
  // La 808 coupe la précédente ; le charley fermé coupe l'ouvert.
  const choke = row.role === '808' ? row.uid : row.role === 'hat' ? 'openhat' : null;
  const old = choke && g.voices.get(choke);
  if (old && old.time < time) {
    fade(old, time);
    g.voices.delete(choke);
  }
  if (row.id) {
    const buffer = hits.get(row.id);
    if (!buffer) return;
    const voice = startSource(g, buffer, 2 ** (rowShift(row) / 12), velocity, input, time);
    if (row.role === '808') g.voices.set(row.uid, { ...voice, row: row.uid });
    if (row.role === 'openhat') g.voices.set('openhat', voice);
    return;
  }
  const kind = ROLES[row.role].synth;
  if (!kind) return;
  const s = strip(g, row.uid, row, force), bus = { dry: s.input, wet: s.room }, keep = ctx;
  ctx = g.c; // les instruments de midi.js jouent dans leur contexte global « ctx »
  try {
    if (kind === '808') play808(synthBass(row), velocity, time, length || 0.4, bus);
    else playDrum(kind, 45 + row.tune, velocity, time, bus);
  } finally {
    ctx = keep;
  }
}
function playLead(g, n, time, length, offline) {
  const lead = beat.lead, buffer = lead && hits.get(lead.id);
  const on = g.lead;
  if (!buffer || !lead.steps) {
    if (on) { fade(on, time); g.lead = null; }
    return;
  }
  const at = n % lead.steps, plan = leadPlan(lead, buffer, offline);
  const key = `${lead.id}|${lead.steps}|${beatBpm()}|${lead.tune}|${lead.keep}|${plan.key}`;
  // Une boucle coupée continue en silence : elle revient en place.
  const input = strip(g, 'lead', lead).input;
  if (on && at && on.next === n && n < on.until && on.key === key) {
    on.next++;
    return;
  }
  if (on) fade(on, time);
  const left = Math.min(lead.steps - at, cycleSteps() - n), end = time + left * length;
  const voice = startSource(g, plan.buffer, plan.rate, 1, input, time, (at / lead.steps) * plan.span);
  if (at) {
    voice.gate.gain.setValueAtTime(0, time);
    voice.gate.gain.linearRampToValueAtTime(1, time + 0.008);
  }
  voice.gate.gain.setTargetAtTime(0, end, 0.004);
  voice.source.stop(end + 0.03);
  g.lead = { ...voice, key, next: n + 1, until: n + left };
}
// Temps jusqu'au coup suivant de la piste, en pas.
function gapAfter(row, step) {
  const total = row.steps.length;
  for (let d = 1; d <= total; d++) if (row.steps[(step + d) % total]) return d;
  return total;
}
/** n : pas depuis le début du tour ; time : instant du pas sur la grille. */
function playStep(g, n, time, length, offline) {
  const step = n % drumSteps();
  playLead(g, n, time, length, offline);
  for (const row of beat.rows) {
    if (row.steps[step] && audible(row)) playRow(g, row, row.steps[step], time + swingOf(step, length), gapAfter(row, step) * length * 0.95);
  }
}
function schedule() {
  if (!me || me.username !== store.owner) return stopBeat();
  const now = beatGraph.c.currentTime;
  // Après une mise en veille, repartir de maintenant plutôt que de rattraper les pas manqués.
  if (beatNext < now - 0.2) beatNext = now;
  mix(beatGraph, audio.volume * 0.8);
  while (beatNext < now + 0.2) {
    const length = stepLength();
    if (beatStep >= cycleSteps()) beatStep = 0;
    playStep(beatGraph, beatStep, beatNext, length);
    upcoming.push([beatNext + swingOf(beatStep, length), beatStep]);
    beatNext += length;
    beatStep = (beatStep + 1) % cycleSteps();
  }
}
function followBeat(run) {
  if (!beatOn || !beatGraph || run !== beatRun) return;
  let step = null;
  while (upcoming.length && upcoming[0][0] <= beatGraph.c.currentTime) step = upcoming.shift()[1];
  if (step != null) markStep(step);
  requestAnimationFrame(() => followBeat(run));
}
function showTransport() {
  $('#beat-play').textContent = beatOn ? '■ Stop' : '▶ Lecture';
  $('#nav [data-view=beat]').classList.toggle('sounding', beatOn);
}
async function startBeat() {
  openStore();
  if (beatOn) return;
  const run = ++beatRun;
  deck.pause();
  audioContext().resume();
  stopPreview();
  beatOn = true;
  showTransport();
  if (!beat.rows.some((r) => r.id)) await randomKit(true).catch(() => {});
  await readySounds();
  if (!beatOn || run !== beatRun) return;
  // La lead est étirée avant de partir : elle sonne juste dès le premier temps.
  if (beat.lead && hits.has(beat.lead.id)) leadPlan(beat.lead, hits.get(beat.lead.id), true);
  beatGraph = buildGraph(audioContext());
  beatStep = 0;
  beatNext = beatGraph.c.currentTime + 0.06;
  clearInterval(beatTimer);
  beatTimer = setInterval(schedule, 25);
  schedule();
  followBeat(run);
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
audio.addEventListener('play', () => { stopBeat(); stopPreview(); });
const onHidden = window.LS_hidden;
window.LS_hidden = () => { stopBeat(); stopPreview(); onHidden?.(); };
const scorePlayed = scoreDeck.onplay;
scoreDeck.onplay = () => { stopBeat(); stopPreview(); scorePlayed?.(); };

function monitorGraph() {
  const c = audioContext();
  c.resume();
  beatMonitor ||= buildGraph(c);
  mix(beatMonitor, audio.volume * 0.8);
  return beatMonitor;
}
let previewed = null, previewRun = 0;
function stopPreview() {
  previewRun++;
  previewed?.stop();
  previewed = null;
}
async function audition(row) {
  const g = monitorGraph();
  if (row.id) await loadHit(row.id);
  playRow(g, row, 0.9, g.c.currentTime + 0.01, 0.4, true);
}
/** Écoute d'un son seul ; une boucle est jouée une fois, au tempo du projet. */
async function previewSample(s) {
  stopPreview();
  const run = previewRun, g = monitorGraph(), buffer = await loadHit(s.id);
  if (run !== previewRun) return;
  let heard = buffer;
  if (s.kind === 'loop') {
    const fit = loopFit(buffer.duration, s.bpm), target = fit.steps * stepLength();
    heard = stretchBuffer(buffer, fit.span, target);
  }
  previewed = g.c.createBufferSource();
  previewed.buffer = heard;
  previewed.connect(g.out);
  previewed.start();
}

/* ---------- choix des sons ---------- */
const findSamples = async (params) => (await api(`/api/samples?${new URLSearchParams({ family: 'audio', sort: 'random', seed: 1 + Math.floor(Math.random() * 99999), limit: 12, ...params })}`)).items;
// Un coup isolé du rôle, pris dans le pack demandé quand il en a un.
async function pickHit(row, pack) {
  const { cat } = ROLES[row.role];
  if (!cat) return null;
  const long = ['808', 'vocal', 'fx', 'cymbal'].includes(row.role);
  const choose = async (within) => {
    const shots = (await findSamples({ category: cat, dur_max: long ? 8 : 3, ...within })).filter((s) => s.kind !== 'loop');
    const open = (s) => /open/i.test(s.name);
    const wanted = row.role === 'openhat' ? shots.filter(open) : row.role === 'hat' ? shots.filter((s) => !open(s)) : shots;
    const list = wanted.length ? wanted : shots;
    return list.find((s) => s.id !== row.id) || list[0];
  };
  return (pack && (await choose({ pack }))) || choose({});
}
async function assignRow(row, s, record = true) {
  if (record) beatMark();
  Object.assign(row, { id: s.id, name: s.name, pack: s.pack_id || null, key: s.key || '', root: null });
  saveBeat();
  renderBeat();
  try {
    const buffer = await loadHit(s.id);
    broken.delete(s.id);
    if (row.id !== s.id || row.role !== '808') return;
    row.root = rootOf(s, buffer);
    saveBeat();
  } catch {
    broken.add(s.id);
    toast(`Impossible de lire « ${s.name} »`);
    renderBeat();
  }
}
/** Nouveaux sons de batterie, autant que possible du même pack que le kick. */
async function randomKit(onlyEmpty = false) {
  const song = beat;
  const wanted = song.rows.filter((r) => ROLES[r.role].cat && !r.lock && !(onlyEmpty && r.id));
  const first = wanted.find((r) => r.role === 'kick');
  const kick = first && (await pickHit(first));
  const pack = kick?.pack_id || song.rows.find((r) => r.role === 'kick' && r.id)?.pack || undefined;
  const found = await Promise.all(wanted.map((r) => (r === first ? kick : pickHit(r, pack))));
  if (song !== beat) return;
  const count = found.filter(Boolean).length;
  if (count) {
    if (!onlyEmpty) beatMark();
    await Promise.all(found.map((s, i) => s && assignRow(wanted[i], s, false)));
  }
  if (!onlyEmpty) toast(count ? `Nouveau kit : ${plural(count, 'son')}` : 'Aucun son de batterie dans la bibliothèque : les sons intégrés jouent');
}
async function rerollRow(row) {
  const s = await pickHit(row, beat.rows.find((r) => r !== row && r.role === 'kick' && r.id)?.pack);
  if (!s) return toast(`Aucun son « ${ROLES[row.role].label} » dans la bibliothèque`);
  await assignRow(row, s);
  if (!beatOn) await audition(row);
}
function shuffledCats() {
  const draw = LEAD_CATS.map(([cat, weight]) => [cat, Math.random() ** (1 / weight)]);
  return draw.sort((a, b) => b[1] - a[1]).map(([cat]) => cat);
}
/** Critères de la lead : catégorie, tonalité (« A min ») et tempo proche du projet. */
function leadQuery(filters) {
  const params = { kind: 'loop' };
  if (filters.key) Object.assign(params, { key: filters.key, compatible: '1' });
  if (filters.near) Object.assign(params, { bpm_min: String(Math.round(beatBpm() * 0.87)), bpm_max: String(Math.round(beatBpm() * 1.15)), bpm_double: '1' });
  return params;
}
/** Une boucle qui répond aux critères, autre que celle en place ; celle en place seulement s'il n'y en a pas d'autre. */
async function findLead(filters) {
  const current = beat.lead?.id;
  let same = null;
  const pick = async (category, limit, ok = () => true) => {
    const list = (await findSamples({ ...leadQuery(filters), category, limit })).filter(ok);
    same ||= list.find((s) => s.id === current);
    return list.find((s) => s.id !== current);
  };
  for (const category of filters.category ? [filters.category] : shuffledCats()) {
    const found = await pick(category, 8);
    if (found) return found;
  }
  // Des boucles sans catégorie nette mais avec une tonalité font aussi de bonnes leads.
  return (!filters.category && await pick('autre', 30, (s) => s.key)) || same;
}
async function assignLead(s, record = true) {
  if (record) beatMark();
  const song = beat, lead = newLead(s, song.lead);
  song.lead = lead;
  saveBeat();
  renderBeat();
  try {
    const buffer = await loadHit(s.id);
    broken.delete(s.id);
    if (song !== beat || beat.lead !== lead) return;
    fitLead(lead, buffer);
    if (hits.has(lead.id)) leadPlan(lead, buffer, true);
    saveBeat();
    renderBeat();
  } catch {
    broken.add(s.id);
    toast(`Impossible de lire « ${s.name} »`);
    renderBeat();
  }
}
async function randomLead(filters) {
  if (beat.lead?.lock) return toast('La lead est verrouillée : retire le cadenas pour en tirer une autre');
  let s = await findLead(filters);
  if (!s && (filters.key || filters.near)) {
    s = await findLead({ category: filters.category });
    if (s) toast('Aucune lead avec ces critères : tirée sans filtre de tonalité ni de tempo');
  }
  if (!s) return toast('Aucune boucle mélodique dans la bibliothèque');
  if (s.id === beat.lead?.id) return toast('C’est la seule boucle avec ces critères');
  await assignLead(s);
}
function sendToBeat(s) {
  openStore();
  if (s.kind === 'loop') {
    guard(() => assignLead(s))();
    return toast(`« ${s.name} » est la lead de la boîte à rythmes`);
  }
  const role = s.category === 'hat' && /open/i.test(s.name) ? 'openhat' : ROLES[s.category] ? s.category : 'other';
  let row = role === 'other' ? null : beat.rows.find((r) => r.role === role && !r.lock);
  if (!row && beat.rows.length >= MAX_ROWS) return toast('La boîte à rythmes est pleine : retire une piste');
  beatMark();
  if (!row) beat.rows.push(row = newRow(role, uniqueLabel(ROLES[role].label)));
  guard(() => assignRow(row, s, false))();
  toast(`« ${s.name} » est dans la boîte à rythmes, piste ${row.label}`);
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
const rowPlays = (row) => audible(row) && row.steps.some(Boolean) && (row.id ? hits.has(row.id) : Boolean(ROLES[row.role].synth));
async function renderLoop(repeats) {
  await readySounds();
  if (!beat.rows.some(rowPlays) && !(beat.lead && audible(beat.lead) && hits.has(beat.lead.id))) throw new Error('Rien à exporter : pose des pas ou choisis une lead');
  audioContext();
  const rate = 44100, length = stepLength(), cycle = cycleSteps(), count = cycle * repeats, frames = Math.round(count * length * rate);
  const c = new OfflineAudioContext(2, frames + rate * 4, rate), g = buildGraph(c);
  mix(g, 0.8);
  for (let n = 0; n < count; n++) playStep(g, n % cycle, n * length, length, true);
  // Comme à l'écoute, le premier coup du tour suivant coupe la queue du dernier.
  for (const voice of g.voices.values()) {
    const row = beat.rows.find((r) => r.uid === voice.row);
    if (!row) continue;
    const first = row.steps.findIndex(Boolean);
    fade(voice, count * length + first * length + swingOf(first, length));
  }
  const out = await c.startRendering();
  // La résonance qui dépasse revient au début : la boucle s'enchaîne sans coupure.
  return wavBlob([0, 1].map((side) => {
    const data = out.getChannelData(side), loop = data.slice(0, frames);
    for (let i = frames; i < data.length; i++) loop[(i - frames) % frames] += data[i];
    return loop;
  }), rate);
}
/** La batterie sur le canal 10 et la 808 en notes ; la lead, qui est un fichier audio, reste dans le WAV. */
function midiBlob(repeats) {
  const NOTE = { kick: 36, snare: 38, clap: 39, hat: 42, openhat: 46, perc: 56, tom: 45, cymbal: 49 };
  const rows = beat.rows.filter((r) => audible(r) && r.steps.some(Boolean));
  if (!rows.length) return null;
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
  for (const row of rows) {
    const bass = row.role === '808', channel = bass ? 0 : 9, events = [[0, 0, text(3, row.label)]];
    if (bass) events.push([0, 0, [0xc0, 38]]);
    const key = bass ? clamp(row.id ? (row.root ?? 36) + rowShift(row) : synthBass(row), 0, 127) : NOTE[row.role] ?? 75;
    for (let n = 0; n < total * repeats; n++) {
      const step = n % drumSteps(), v = row.steps[step];
      if (!v) continue;
      const from = tick(n), to = bass ? Math.min(end, tick(n + gapAfter(row, step))) : from + 12;
      events.push([from, 2, [0x90 | channel, Math.round(key), clamp(Math.round(v * 127), 1, 127)]], [to, 1, [0x80 | channel, Math.round(key), 0]]);
    }
    chunks.push(chunk(events));
  }
  const head = [0x4d, 0x54, 0x68, 0x64, ...u32(6), 0, 1, 0, chunks.length, 0, 96];
  return new Blob([new Uint8Array([...head, ...chunks.flat()])], { type: 'audio/midi' });
}
// Le tempo et la tonalité dans le nom : l'analyse du serveur les reprend.
function loopName() {
  const time = new Date().toTimeString().slice(0, 8).replaceAll(':', '');
  const pc = bassPitch();
  const key = pc == null ? '' : ` ${NOTES[pc]}${beat.lead.key.split(' ')[1] === 'maj' ? 'maj' : 'min'}`;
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
async function downloadMidi() {
  await readySounds();
  const blob = midiBlob(repeats());
  if (!blob) throw new Error('Rien à exporter en MIDI : pose des pas dans la batterie');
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
