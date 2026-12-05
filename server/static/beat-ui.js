'use strict';
/* ---------- boîte à rythmes : écran ---------- */
const beatUi = { sel: null, bar: 0, follow: true, loopBar: false, length: 2, chord: 'one' };
const ROW = 20;
const LENGTHS = [[1, '1/16'], [2, '1/8'], [3, '1/8 pointée'], [4, '1/4'], [8, '1/2'], [16, '1 mesure']];
const SOUND_CATEGORIES = ['kick', 'snare', 'clap', 'hat', 'cymbal', 'tom', 'perc', 'drums', '808', 'bass', 'vocal', 'fx', 'pad', 'lead', 'pluck', 'arp', 'chord', 'keys', 'guitar', 'strings', 'brass', 'synth', 'ambience', 'melody'];
let painting = null, drag = null;

const chosenTrack = () => beat.tracks.find((t) => t.uid === beatUi.sel);
const barStart = () => beatUi.bar * BAR;
const beatEdit = (change) => { beatMark(); change(); saveBeat(); renderBeat(); };
const velocityAt = (t, step) => (t.mode === 'drum' ? t.steps[step] || 0 : Math.max(0, ...t.notes.filter((n) => n.s === step).map((n) => n.v)));
const synthName = (t) => (t.mode === 'drum' ? 'Batterie intégrée' : `${INSTRUMENTS.find(([id]) => id === t.synth)?.[1] || 'Instrument'} intégré`);
const beatButton = (label, title, run, on) => h('button', { type: 'button', title, 'aria-label': title, className: on ? 'on' : '', onclick: guard(run) }, label);
const pick = (label, options, value, change) => {
  const s = choice(label, options, value);
  s.setAttribute('aria-label', label);
  s.onchange = () => change(s.value);
  return s;
};
function slider(label, value, min, max, step, format, apply) {
  let marked = false;
  const text = h('output', {}, format(value));
  const fill = (el, v) => el.style.setProperty('--fill', `${((v - min) / (max - min)) * 100}%`);
  const el = h('input', {
    type: 'range', min, max, step, value, 'aria-label': label,
    oninput: () => {
      if (!marked) { beatMark(); marked = true; }
      const v = Number(el.value);
      apply(v);
      fill(el, v);
      text.textContent = format(v);
      saveBeat();
    },
    onchange: () => (marked = false),
  });
  fill(el, value);
  return h('label', {}, h('span', {}, label), text, el);
}
const check = (label, on, change) => h('label', { className: 'check' }, h('input', { type: 'checkbox', checked: on, onchange: (e) => change(e.target.checked) }), label);

/* ---------- grille des pistes ---------- */
document.addEventListener('pointerup', () => {
  if (painting === null) return;
  painting = null;
  renderBeat();
});
function stepCell(t, index) {
  const cell = h('button', { type: 'button', className: 'cell' });
  const step = () => barStart() + index;
  cell.show = () => {
    const at = step(), v = velocityAt(t, at);
    cell.dataset.step = at;
    cell.setAttribute('aria-label', `${t.label}, pas ${index + 1}`);
    cell.setAttribute('aria-pressed', String(v > 0));
    cell.classList.toggle('held', t.mode === 'notes' && !v && t.notes.some((n) => n.s < at && n.s + n.l > at));
    cell.style.setProperty('--v', v || 1);
  };
  const set = (on) => {
    const at = step();
    if (on === velocityAt(t, at) > 0) return;
    if (t.mode === 'drum') t.steps[at] = on ? 0.85 : 0;
    else if (!on) t.notes = t.notes.filter((n) => n.s !== at);
    else {
      const note = { s: at, l: Math.min(beatUi.length, totalSteps() - at), n: tonicNear(t), v: 0.85 };
      t.notes.push(note);
      settle(t, [note]);
    }
    cell.show();
    saveBeat();
  };
  cell.onpointerdown = (e) => {
    if (e.button) return;
    if (cell.hasPointerCapture(e.pointerId)) cell.releasePointerCapture(e.pointerId);
    beatMark();
    painting = !(velocityAt(t, step()) > 0);
    beatUi.sel = t.uid;
    set(painting);
  };
  cell.onpointerenter = (e) => { if (painting !== null && e.buttons) set(painting); };
  // Activation au clavier uniquement : la souris passe par pointerdown.
  cell.onclick = (e) => {
    if (e.detail) return;
    beatMark();
    set(!(velocityAt(t, step()) > 0));
  };
  cell.show();
  return cell;
}
function laneRow(t) {
  const select = () => { beatUi.sel = t.uid; renderBeat(); };
  const title = beatButton(t.label, `Régler la piste ${t.label}`, select);
  title.classList.add('track');
  const source = beatButton(t.name || (t.synth ? synthName(t) : 'Choisir un son'), `Son de la piste ${t.label}`, () => chooseSound(t));
  source.classList.add('hit');
  const volume = slider(`Volume (${t.label})`, t.vol, 0, 1, 0.01, () => '', (v) => (t.vol = v)).querySelector('input');
  return h('div', { className: `lane${audible(t) ? '' : ' muted'}${t.uid === beatUi.sel ? ' sel' : ''}` },
    title, source,
    beatButton('▶', `Écouter ${t.label}`, () => audition(t)),
    ROLES[t.role].cat || t.role === 'loop' ? beatButton('⚄', `Autre son au hasard (${t.label})`, () => reroll(t)) : h('span'),
    beatButton('M', `Couper ${t.label}`, () => beatEdit(() => (t.mute = !t.mute)), t.mute),
    beatButton('S', `Écouter ${t.label} seule`, () => beatEdit(() => (t.solo = !t.solo)), t.solo),
    volume,
    h('div', { className: 'cells' }, Array.from({ length: BAR }, (_, i) => stepCell(t, i))));
}

/* ---------- piste choisie ---------- */
function trackHead(t) {
  const move = (by) => beatEdit(() => {
    const at = beat.tracks.indexOf(t), to = clamp(at + by, 0, beat.tracks.length - 1);
    beat.tracks.splice(at, 1);
    beat.tracks.splice(to, 0, t);
  });
  return h('div', { className: 'beat-row' },
    h('input', { value: t.label, maxlength: 30, 'aria-label': 'Nom de la piste', onchange: (e) => beatEdit(() => (t.label = e.target.value.trim() || t.label)) }),
    pick('Type de piste', [['drum', 'Rythme (coups)'], ['notes', 'Mélodie (notes)']], t.mode, (mode) => {
      beatEdit(() => setMode(t, mode));
      if (mode === 'notes' && t.id) guard(async () => { const buffer = await loadHit(t.id); retune(t, rootOf({}, buffer)); saveBeat(); renderBeat(); })();
    }),
    h('span', { className: 'grow' }),
    beatButton('↑', 'Monter la piste', () => move(-1)),
    beatButton('↓', 'Descendre la piste', () => move(1)),
    beatButton('Dupliquer', 'Dupliquer la piste', () => {
      if (beat.tracks.length >= MAX_TRACKS) return toast('La boîte à rythmes est pleine : retire une piste');
      beatEdit(() => {
        const copy = { ...JSON.parse(JSON.stringify(t)), uid: uid(), label: uniqueLabel(t.label) };
        beat.tracks.splice(beat.tracks.indexOf(t) + 1, 0, copy);
        beatUi.sel = copy.uid;
      });
    }),
    beatButton('Supprimer', 'Supprimer la piste', () => beatEdit(() => beat.tracks.splice(beat.tracks.indexOf(t), 1))));
}
function soundPanel(t) {
  const instruments = t.mode === 'notes'
    ? INSTRUMENTS.filter(([id]) => id !== 'kit' && id !== 'drums')
    : [...DRUM_KINDS, 'openhat'].map((k) => [k, ROLES[k].label]);
  const options = [...(t.id ? [['', 'Son de la bibliothèque']] : t.synth ? [] : [['', 'Aucun']]), ...instruments];
  const percent = (v) => `${Math.round(v * 100)} %`;
  const seconds = (v) => `${v.toFixed(2)} s`;
  const source = h('div', { className: 'beat-row' },
    h('b', {}, t.name || (t.synth ? synthName(t) : 'Aucun son')),
    beatButton('Choisir dans la bibliothèque…', 'Choisir un son de la bibliothèque', () => chooseSound(t)),
    h('label', {}, 'Instrument intégré', pick('Instrument intégré', options, t.id ? '' : t.synth, (synth) => {
      if (!synth) return;
      beatEdit(() => Object.assign(t, { synth, id: null, name: '', sync: false }));
      guard(() => audition(t))();
    })));
  const knobs = h('div', { className: 'knobs' },
    slider('Volume', t.vol, 0, 1, 0.01, percent, (v) => (t.vol = v)),
    slider('Panoramique', t.pan, -1, 1, 0.05, (v) => (v ? `${Math.round(Math.abs(v) * 100)} % ${v < 0 ? 'gauche' : 'droite'}` : 'centre'), (v) => (t.pan = v)),
    slider('Hauteur', t.tune, -24, 24, 1, (v) => `${v > 0 ? '+' : ''}${v} demi-tons`, (v) => (t.tune = v)),
    t.id ? slider('Attaque', t.attack, 0, 0.5, 0.01, seconds, (v) => (t.attack = v)) : null,
    t.id && t.mode === 'notes' ? slider('Relâchement', t.release, 0.02, 2, 0.02, seconds, (v) => (t.release = v)) : null,
    slider('Réverbération', t.verb, 0, 0.8, 0.01, percent, (v) => (t.verb = v)),
    slider('Écho calé au tempo', t.delay, 0, 0.8, 0.01, percent, (v) => (t.delay = v)));
  const extras = h('div', { className: 'beat-row' },
    check('Un son à la fois (le suivant coupe le précédent)', t.mono, (on) => beatEdit(() => setMono(t, on))),
    t.id && t.mode === 'drum' && t.loopBpm ? check(`Caler la boucle au tempo (${fmtBpm(t.loopBpm)} BPM)`, t.sync, (on) => beatEdit(() => (t.sync = on))) : null,
    t.id && t.mode === 'notes' ? h('label', {}, 'Note d’origine du son',
      pick('Note d’origine du son', Array.from({ length: 85 }, (_, i) => [String(i + 12), noteName(i + 12)]), String(t.root), (v) => beatEdit(() => (t.root = Number(v))))) : null);
  return [source, knobs, extras];
}
function toolsRow(t) {
  const total = totalSteps();
  const idea = beatButton('Idée', 'Proposer une partie calée sur la gamme, la progression et le kick', () => beatEdit(() => compose(t)));
  idea.classList.add('primary');
  const humanize = () => beatEdit(() => {
    const vary = (v) => Math.round(clamp(v * (0.82 + Math.random() * 0.3), 0.2, 1) * 100) / 100;
    t.steps = t.steps.map((v) => v && vary(v));
    for (const n of t.notes) n.v = vary(n.v);
  });
  const common = [
    beatButton('◀', 'Décaler d’un pas vers la gauche', () => beatEdit(() => shiftTrack(t, -1))),
    beatButton('▶', 'Décaler d’un pas vers la droite', () => beatEdit(() => shiftTrack(t, 1))),
    beatButton('Humaniser', 'Varier un peu la force des coups', humanize),
    beatButton('Vider', 'Vider la piste', () => beatEdit(() => { t.steps = t.steps.map(() => 0); t.notes = []; })),
  ];
  if (t.mode === 'drum') {
    const fill = pick('Remplir', [['', 'Remplir…'], ['1', 'Tous les pas'], ['2', 'Tous les 2 pas'], ['4', 'Sur les temps'], ['off', 'En contretemps']], '', (v) => {
      if (!v) return;
      beatEdit(() => (t.steps = Array.from({ length: total }, (_, i) => ((v === 'off' ? i % 4 === 2 : i % Number(v) === 0) ? 0.85 : 0))));
    });
    return h('div', { className: 'beat-row' }, idea, fill, common);
  }
  const octave = (by) => beatEdit(() => (t.oct = clamp(t.oct + by, 0, 96)));
  return h('div', { className: 'beat-row' },
    idea,
    h('label', {}, 'Accords', pick('Progression d’accords', progressions().map(([name], i) => [String(i), name]), String(beat.prog % progressions().length), (v) => beatEdit(() => (beat.prog = Number(v))))),
    h('label', {}, 'Durée', pick('Durée des notes', LENGTHS.map(([v, l]) => [String(v), l]), String(beatUi.length), (v) => (beatUi.length = Number(v)))),
    t.mono ? null : h('label', {}, 'Un clic pose', pick('Un clic pose', [['one', 'Une note'], ['oct', 'Octave'], ['triad', 'Accord'], ['seventh', 'Accord de septième']], beatUi.chord, (v) => (beatUi.chord = v))),
    beatButton('Octave −', 'Voir une octave plus bas', () => octave(-12)),
    beatButton('Octave +', 'Voir une octave plus haut', () => octave(12)),
    common);
}
function chordFrom(t, pitch, step) {
  const list = [pitch];
  if (!t.mono && beatUi.chord === 'oct') list.push(pitch + 12);
  else if (!t.mono && beatUi.chord !== 'one') {
    const cs = chordScale(), base = rootAt(t.oct), degree = nearestDegree(pitch, base, cs);
    list.push(...(beatUi.chord === 'seventh' ? [2, 4, 6] : [2, 4]).map((o) => degreeNote(degree + o, base, cs)));
  }
  const l = Math.min(beatUi.length, totalSteps() - step);
  return list.filter((n) => n <= 127).map((n) => ({ s: step, l, n, v: 0.85 }));
}
// Deux octaves de la gamme, plus les notes écrites hors gamme pour qu'aucune ne se cache.
function rollPitches(t) {
  const low = rootAt(t.oct), list = [];
  for (let n = Math.min(127, low + 24); n >= Math.max(0, low); n--) if (inScale(n) || t.notes.some((x) => x.n === n)) list.push(n);
  return list;
}
function pianoRoll(t) {
  const pitches = rollPitches(t), start = barStart();
  const area = h('div', { className: 'roll-area', style: `height:${pitches.length * ROW}px` });
  const paint = () => area.replaceChildren(
    ...pitches.map((n, row) => h('div', { className: `roll-row${n % 12 === keyIndex() ? ' tonic' : ''}${inScale(n) ? '' : ' off'}`, style: `top:${row * ROW}px` })),
    ...t.notes.filter((x) => x.s < start + BAR && x.s + x.l > start && pitches.includes(x.n)).map((x) => {
      const from = Math.max(x.s, start), to = Math.min(x.s + x.l, start + BAR);
      return h('div', { className: 'note', style: `left:${((from - start) / BAR) * 100}%;width:${((to - from) / BAR) * 100}%;top:${pitches.indexOf(x.n) * ROW}px;--v:${x.v}` }, noteName(x.n));
    }),
    h('div', { className: 'playhead', hidden: true }));
  paint();
  const where = (e) => {
    const r = area.getBoundingClientRect(), x = clamp((e.clientX - r.left) / r.width, 0, 0.9999) * BAR;
    return { x, step: start + Math.floor(x), row: clamp(Math.floor((e.clientY - r.top) / ROW), 0, pitches.length - 1), width: r.width / BAR };
  };
  const noteAt = (p) => t.notes.find((n) => n.n === pitches[p.row] && p.step >= n.s && p.step < n.s + n.l);
  const onEdge = (p, n) => (n.s + n.l - start - p.x) * p.width < 8;
  const erase = (n) => t.notes.splice(t.notes.indexOf(n), 1);
  area.oncontextmenu = (e) => {
    e.preventDefault();
    e.stopPropagation();
    const n = noteAt(where(e));
    if (n) beatEdit(() => erase(n));
  };
  area.onpointerdown = (e) => {
    if (e.button) return;
    e.preventDefault();
    area.setPointerCapture(e.pointerId);
    const p = where(e), hit = noteAt(p);
    beatMark();
    if (hit) drag = { mode: onEdge(p, hit) ? 'size' : 'move', notes: [hit], from: p, origin: { ...hit }, changed: false };
    else {
      const added = chordFrom(t, pitches[p.row], p.step);
      t.notes.push(...added);
      drag = { mode: 'new', notes: added, from: p, changed: true };
      for (const n of added) guard(() => audition(t, n.n))();
      paint();
    }
  };
  area.onpointermove = (e) => {
    const p = where(e);
    if (!drag) {
      const n = noteAt(p);
      area.style.cursor = n ? (onEdge(p, n) ? 'ew-resize' : 'grab') : 'crosshair';
      return;
    }
    const steps = p.step - drag.from.step, rows = p.row - drag.from.row;
    if (drag.mode === 'move') {
      const [n] = drag.notes, o = drag.origin;
      if (!steps && !rows && !drag.changed) return;
      drag.changed = true;
      n.s = clamp(o.s + steps, 0, totalSteps() - o.l);
      const pitch = pitches[clamp(pitches.indexOf(o.n) + rows, 0, pitches.length - 1)];
      if (pitch !== n.n) {
        n.n = pitch;
        guard(() => audition(t, pitch, n.v))();
      }
    } else {
      if (!steps && !drag.changed) return;
      if (drag.mode === 'new' && !steps && !drag.stretched) return;
      drag.changed = drag.stretched = true;
      for (const n of drag.notes) n.l = clamp(p.step - n.s + 1, 1, totalSteps() - n.s);
    }
    paint();
  };
  area.onpointerup = area.onpointercancel = () => {
    if (!drag) return;
    const done = drag;
    drag = null;
    // Un clic sans glisser sur une note existante l'efface.
    if (done.mode !== 'new' && !done.changed) erase(done.notes[0]);
    else settle(t, done.notes);
    saveBeat();
    renderBeat();
  };
  return h('div', { className: 'roll' },
    h('div', { className: 'roll-keys' }, pitches.map((n) => h('button', {
      type: 'button', className: n % 12 === keyIndex() ? 'tonic' : '', title: `Écouter ${noteName(n)}`, onclick: guard(() => audition(t, n)),
    }, noteName(n)))),
    area);
}
function velocityLane(t) {
  const start = barStart();
  const bars = h('div', { className: 'velocity', 'aria-label': 'Force de chaque coup' });
  const paint = () => bars.replaceChildren(...Array.from({ length: BAR }, (_, i) => {
    const v = velocityAt(t, start + i);
    return h('div', { 'data-step': start + i }, v ? h('i', { style: `height:${v * 100}%` }) : null);
  }));
  paint();
  const set = (e) => {
    const r = bars.getBoundingClientRect();
    const step = start + clamp(Math.floor(((e.clientX - r.left) / r.width) * BAR), 0, BAR - 1);
    const v = Math.round(clamp(1 - (e.clientY - r.top) / r.height, 0.05, 1) * 100) / 100;
    if (t.mode === 'drum') { if (t.steps[step]) t.steps[step] = v; } else for (const n of t.notes) if (n.s === step) n.v = v;
    paint();
  };
  bars.onpointerdown = (e) => {
    if (e.button) return;
    e.preventDefault();
    bars.setPointerCapture(e.pointerId);
    beatMark();
    drag = { mode: 'velocity' };
    set(e);
  };
  bars.onpointermove = (e) => { if (drag?.mode === 'velocity') set(e); };
  bars.onpointerup = bars.onpointercancel = () => {
    if (!drag) return;
    drag = null;
    saveBeat();
    renderBeat();
  };
  return h('div', { className: 'velocity-row' }, h('span', { className: 'dim' }, 'Force'), bars);
}
function renderPattern() {
  const t = chosenTrack(), box = $('#beat-pattern');
  if (t && box) box.replaceChildren(...[t.mode === 'notes' ? pianoRoll(t) : null, velocityLane(t)].filter(Boolean));
}
function renderEditor() {
  const t = chosenTrack(), box = $('#beat-editor');
  box.hidden = !t;
  if (!t) return box.replaceChildren();
  box.replaceChildren(trackHead(t), ...soundPanel(t), toolsRow(t), h('div', { id: 'beat-pattern' }));
  renderPattern();
}

/* ---------- choix d'un son ---------- */
function chooseSound(t) {
  let chosen = null, timer = 0, latest = 0;
  const query = h('input', { type: 'search', placeholder: 'Nom du son, du pack…' });
  const category = choice('category', [['', 'Toutes les catégories'], ...SOUND_CATEGORIES.map((c) => [c, ROLES[c]?.label || c[0].toUpperCase() + c.slice(1)])], ROLES[t.role].cat);
  const list = h('div', { className: 'picker' });
  const load = guard(async () => {
    const mine = ++latest;
    const params = new URLSearchParams({ family: 'audio', limit: 60, sort: 'name' });
    if (query.value) params.set('q', query.value);
    if (category.value) params.set('category', category.value);
    if (t.role === 'loop') params.set('kind', 'loop');
    const { items } = await api(`/api/samples?${params}`);
    if (mine !== latest) return;
    list.replaceChildren(...(items.length ? items.map((s) => h('button', {
      type: 'button', 'aria-pressed': 'false',
      onclick: (e) => {
        chosen = s;
        for (const b of list.children) b.setAttribute('aria-pressed', String(b === e.currentTarget));
        guard(() => previewSample(s))();
      },
    }, h('span', {}, s.name), h('small', {}, [s.bpm && `${fmtBpm(s.bpm)} BPM`, s.key, s.duration != null && fmtDur(s.duration)].filter(Boolean).join(' · '))))
      : [h('p', { className: 'dim' }, 'Aucun son trouvé')]));
  });
  query.oninput = () => { clearTimeout(timer); timer = setTimeout(load, 250); };
  query.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); load(); } };
  category.onchange = load;
  dialog(`Son de « ${t.label} »`, [field('Recherche', query), field('Catégorie', category), list], () => { if (chosen) return assign(t, chosen); }, 'Utiliser ce son');
  load();
}

/* ---------- écran ---------- */
function renderHead() {
  $('#beat-song').replaceChildren(...store.songs.map((s, i) => new Option(s.name, i)));
  $('#beat-song').value = store.current;
  $('#beat-tempo').value = beatBpm();
  $('#beat-key').value = beat.key;
  $('#beat-scale').value = beat.scale;
  $('#beat-style').value = beat.style;
  $('#beat-swing').value = beat.swing;
  $('#beat-swing').style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  $('#beat-size').value = beat.bars;
  $('#beat-prev').disabled = !beatUi.bar;
  $('#beat-undo').disabled = !beatPast.length;
  $('#beat-redo').disabled = !beatFuture.length;
  $('#beat-tabs').replaceChildren(...Array.from({ length: beat.bars }, (_, i) => h('button', {
    type: 'button', title: `Mesure ${i + 1}`, 'aria-pressed': String(i === beatUi.bar), onclick: () => showBar(i),
  }, i + 1)));
}
function showBar(bar) {
  beatUi.bar = bar;
  if (beatUi.loopBar) beatLoopBar = bar;
  renderHead();
  for (const cell of $$('#beat-grid .cell')) cell.show();
  renderPattern();
}
function renderBeat() {
  if (!me) return;
  openStore();
  if (!chosenTrack()) beatUi.sel = (beat.tracks.find((t) => t.mode === 'notes') || beat.tracks[0])?.uid;
  beatUi.bar = Math.min(beatUi.bar, beat.bars - 1);
  beatLoopBar = beatUi.loopBar ? beatUi.bar : null;
  renderHead();
  $('#beat-grid').replaceChildren(...beat.tracks.map(laneRow));
  renderEditor();
  showTransport();
}
function markStep(step) {
  if (step >= 0 && beatUi.follow && beatLoopBar == null && !drag && painting === null && Math.floor(step / BAR) !== beatUi.bar) showBar(Math.floor(step / BAR));
  for (const el of $$('#beat-grid .cell, #beat-editor .velocity>div')) el.classList.toggle('now', Number(el.dataset.step) === step);
  const head = $('#beat-editor .playhead'), at = step - barStart();
  if (head) {
    head.hidden = step < 0 || at < 0 || at >= BAR;
    head.style.left = `${(at / BAR) * 100}%`;
  }
  $$('#beat-tabs button').forEach((b, i) => b.classList.toggle('now', step >= 0 && Math.floor(step / BAR) === i));
}

/* ---------- commandes ---------- */
// Un envoi ou un rendu à la fois : un double-clic créerait deux fois le fichier.
const exclusive = (button, run) => (button.onclick = guard(async () => {
  button.disabled = true;
  try { await run(); } finally { button.disabled = false; }
}));
$('#beat-key').append(...NOTES.map((n) => new Option(n, n)));
$('#beat-scale').append(...Object.entries(SCALES).map(([id, { label }]) => new Option(label, id)));
$('#beat-style').append(...Object.entries(STYLES).map(([id, [label]]) => new Option(label, id)));
$('#beat-add').append(new Option('+ Ajouter une piste…', ''), ...ROLE_LIST.map((r) => new Option(`${ROLES[r].label} · ${ROLES[r].mode === 'notes' ? 'mélodie' : 'rythme'}`, r)));

$('#beat-song').onchange = (e) => { saveBeat(); openSong(Number(e.target.value)); };
const songName = (base) => {
  let name = base;
  for (let i = 2; store.songs.some((s) => s.name === name); i++) name = `${base} ${i}`;
  return name;
};
const addSong = (song) => {
  saveBeat();
  store.songs.push(song);
  openSong(store.songs.length - 1);
};
$('#beat-new').onclick = () => addSong(freshSong(songName('Mon rythme')));
$('#beat-copy').onclick = () => addSong({ ...JSON.parse(JSON.stringify(beat)), name: songName(`${beat.name} (copie)`) });
$('#beat-rename').onclick = () => dialog('Renommer le rythme', [field('Nom', input('name', beat.name, { maxlength: 60, required: true }))],
  (data) => beatEdit(() => (beat.name = data.get('name').trim() || beat.name)), 'Renommer');
$('#beat-delete').onclick = () => {
  if (!confirm(`Supprimer le rythme « ${beat.name} » ?`)) return;
  store.songs.splice(store.current, 1);
  if (!store.songs.length) store.songs.push(freshSong());
  openSong(Math.min(store.current, store.songs.length - 1));
};
$('#beat-undo').onclick = () => beatUndo();
$('#beat-redo').onclick = () => beatRedo();
$('#beat-play').onclick = guard(toggleBeat);
$('#beat-tempo').onchange = (e) => {
  setTempo(clamp(Math.round(Number(e.target.value)) || beatBpm(), 40, 300));
  e.target.value = beatBpm();
  saveBeat();
};
bpmInput.addEventListener('input', () => ($('#beat-tempo').value = bpmInput.value));
$('#beat-key').onchange = (e) => beatEdit(() => retarget(e.target.value, beat.scale));
$('#beat-scale').onchange = (e) => beatEdit(() => retarget(beat.key, e.target.value));
$('#beat-style').onchange = (e) => {
  const style = e.target.value;
  beatMark();
  beat.style = style;
  applyStyle(beat, style);
  setTempo(STYLES[style][1]);
  saveBeat();
  renderBeat();
};
$('#beat-swing').oninput = (e) => {
  beat.swing = Number(e.target.value);
  e.target.style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  saveBeat();
};
exclusive($('#beat-kit'), () => randomKit());
$('#beat-clear').onclick = () => beatEdit(() => {
  for (const t of beat.tracks) { t.steps = t.steps.map(() => 0); t.notes = []; }
});
$('#beat-size').onchange = (e) => beatEdit(() => resizeSong(Number(e.target.value)));
$('#beat-prev').onclick = () => { if (beatUi.bar) beatEdit(() => copyBar(beatUi.bar)); };
$('#beat-follow').onchange = (e) => (beatUi.follow = e.target.checked);
$('#beat-one').onchange = (e) => {
  beatUi.loopBar = e.target.checked;
  beatLoopBar = beatUi.loopBar ? beatUi.bar : null;
};
$('#beat-add').onchange = (e) => {
  const role = e.target.value;
  e.target.value = '';
  if (!role) return;
  if (beat.tracks.length >= MAX_TRACKS) return toast('La boîte à rythmes est pleine : retire une piste');
  beatEdit(() => {
    const t = newTrack(role, uniqueLabel(ROLES[role].label), beat.bars);
    beat.tracks.push(t);
    beatUi.sel = t.uid;
  });
};
exclusive($('#beat-save'), saveLoop);
exclusive($('#beat-wav'), downloadLoop);
exclusive($('#beat-mid'), async () => downloadMidi());
// La fenêtre Windows et le plugin refusent les adresses « blob: » : on y passe par la bibliothèque.
$('#beat-wav').hidden = $('#beat-mid').hidden = Boolean(window.LS_SHELL || window.LS_DESKTOP);
// En phase de capture : sur cette page, Espace pilote le rythme et non le lecteur.
window.addEventListener('keydown', (e) => {
  if (view !== 'beat' || !me || $('#dialog').open || !$('#palette').hidden || e.altKey) return;
  const key = e.key.toLowerCase();
  const take = () => { e.preventDefault(); e.stopImmediatePropagation(); };
  if (e.ctrlKey || e.metaKey) {
    if ((key !== 'z' && key !== 'y') || e.target.closest?.('input:not([type=range]):not([type=checkbox]),textarea')) return;
    take();
    if (key === 'y' || e.shiftKey) beatRedo();
    else beatUndo();
  } else if (key === ' ' && !e.target.closest?.('input,textarea,select')) {
    take();
    guard(toggleBeat)();
  }
}, true);
