'use strict';
/* ---------- boîte à rythmes : écran ---------- */
// zoom : pixels par pas, 0 pour tout faire tenir. picked : notes sélectionnées au piano roll.
const beatUi = { sel: null, length: 2, chord: 'one', zoom: 0, step: 16, rollStep: 16, rollX: 0, picked: new Set(), clip: [], playing: -1 };
const ROW = 20;
const LENGTHS = [[1, '1/16'], [2, '1/8'], [3, '1/8 pointée'], [4, '1/4'], [8, '1/2'], [16, '1 mesure']];
const SOUND_CATEGORIES = ['kick', 'snare', 'clap', 'hat', 'cymbal', 'tom', 'perc', 'drums', '808', 'bass', 'vocal', 'fx', 'pad', 'lead', 'pluck', 'arp', 'chord', 'keys', 'guitar', 'strings', 'brass', 'synth', 'ambience', 'melody'];
let drag = null;
const round01 = (v) => Math.round(clamp(v, 0.05, 1) * 100) / 100;
// Si la grille a été redessinée pendant un geste, le relâchement n'arrive qu'ici.
const release = () => { if (drag) { drag = null; saveBeat(); renderBeat(); } };
document.addEventListener('pointerup', release);
document.addEventListener('pointercancel', release);

const chosenTrack = () => beat.tracks.find((t) => t.uid === beatUi.sel);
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
function slider(label, value, min, max, step, format, apply, reset) {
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
  tweak(el, min, max, step, (max - min) / 50, reset);
  return h('label', {}, h('span', {}, label), text, el);
}
// Molette sur un réglage, double-clic pour revenir à sa valeur d'origine.
function tweak(el, min, max, step, notch, reset) {
  let done = 0;
  const move = (v) => {
    el.value = Math.round(clamp(v, min, max) / step) * step;
    el.dispatchEvent(new Event('input'));
    clearTimeout(done);
    done = setTimeout(() => el.dispatchEvent(new Event('change')), 500);
  };
  el.addEventListener('wheel', (e) => {
    if (e.ctrlKey) return;
    e.preventDefault();
    e.stopPropagation();
    move(Number(el.value) + (e.deltaY < 0 ? 1 : -1) * Math.max(step, notch));
  }, { passive: false });
  if (reset !== undefined) el.addEventListener('dblclick', () => move(reset));
}
const check = (label, on, change) => h('label', { className: 'check' }, h('input', { type: 'checkbox', checked: on, onchange: (e) => change(e.target.checked) }), label);

/* ---------- frise : toutes les mesures côte à côte ---------- */
const headWidth = () => parseFloat(getComputedStyle($('#view-beat')).getPropertyValue('--head')) || 298;
// Largeur d'un pas qui fait tenir tout le motif, sauf zoom choisi.
function fitStep(taken, low, high) {
  if (beatUi.zoom) return Math.max(low, beatUi.zoom);
  const width = $('#beat-grid').clientWidth || $('main').clientWidth - 72;
  // Au 1/64 de pixel, la précision de la mise en page : la règle et les cases restent alignées.
  return clamp(Math.floor(((width - taken) / totalSteps()) * 64) / 64, low, high);
}
const stepAt = (el, e, step) => clamp(Math.floor((e.clientX - el.getBoundingClientRect().left) / step), 0, totalSteps() - 1);
const between = (a, b) => Array.from({ length: Math.abs(b - a) + 1 }, (_, i) => a + (b > a ? i : -i));
// Plusieurs crans de molette de suite ne font qu'une annulation.
let wheeled = 0;
function wheelMark() {
  if (Date.now() - wheeled > 600) beatMark();
  wheeled = Date.now();
}

function ruler(step) {
  const el = h('div', { className: 'ruler', style: `width:${totalSteps() * step}px;--step:${step}px`, title: 'Clic : départ de lecture · glisser : passage en boucle · double-clic : tout rejouer', 'data-step': step },
    Array.from({ length: beat.bars }, (_, i) => h('span', { style: `width:${BAR * step}px` }, String(i + 1))),
    h('i', { className: 'region', hidden: true }), h('i', { className: 'cursor' }));
  let from = null;
  el.oncontextmenu = (e) => { e.preventDefault(); e.stopPropagation(); setRegion(null); };
  el.onpointerdown = (e) => {
    if (e.button) return;
    e.preventDefault();
    el.setPointerCapture(e.pointerId);
    from = { step: stepAt(el, e, step), x: e.clientX, dragged: false };
  };
  el.onpointermove = (e) => {
    if (!from || (!from.dragged && Math.abs(e.clientX - from.x) < 5)) return;
    from.dragged = true;
    const to = stepAt(el, e, step), low = Math.min(from.step, to), high = Math.max(from.step, to);
    setRegion([low - (low % 4), Math.min(totalSteps(), high - (high % 4) + 4)]);
  };
  el.onpointerup = () => {
    if (from && !from.dragged) setCursor(from.step - (from.step % 4));
    from = null;
  };
  el.onpointercancel = () => (from = null);
  el.ondblclick = () => setRegion(null);
  return el;
}
function setCursor(step) {
  beatCursor = clamp(step, 0, totalSteps() - 1);
  if (beatRegion && (beatCursor < beatRegion[0] || beatCursor >= beatRegion[1])) beatRegion = null;
  if (beatOn) beatStep = startStep();
  paintMarks();
}
function setRegion(region) {
  beatRegion = region;
  if (region) beatCursor = region[0];
  paintMarks();
}
function paintMarks() {
  for (const el of $$('#view-beat .ruler')) {
    const step = Number(el.dataset.step), band = el.querySelector('.region');
    el.querySelector('.cursor').style.left = `${beatCursor * step}px`;
    band.hidden = !beatRegion;
    if (beatRegion) Object.assign(band.style, { left: `${beatRegion[0] * step}px`, width: `${(beatRegion[1] - beatRegion[0]) * step}px` });
  }
  $('#beat-region').textContent = beatRegion ? `Boucle : temps ${beatRegion[0] / 4 + 1} à ${beatRegion[1] / 4}` : '';
}

function showCell(cell, t, at) {
  const v = velocityAt(t, at);
  cell.setAttribute('aria-pressed', String(v > 0));
  cell.classList.toggle('held', t.mode === 'notes' && !v && t.notes.some((n) => n.s < at && n.s + n.l > at));
  cell.style.setProperty('--v', v || 1);
}
function setStep(t, at, on) {
  if (t.mode === 'drum') {
    if (on === t.steps[at] > 0) return false;
    t.steps[at] = on ? 0.85 : 0;
  } else if (!on) {
    const kept = t.notes.filter((n) => at < n.s || at >= n.s + n.l);
    if (kept.length === t.notes.length) return false;
    t.notes = kept;
  } else {
    if (velocityAt(t, at) > 0) return false;
    const note = { s: at, l: Math.min(beatUi.length, totalSteps() - at), n: tonicNear(t), v: 0.85 };
    t.notes.push(note);
    settle(t, [note]);
  }
  return true;
}
function nudgeVelocity(t, at, notes, by) {
  if (t.mode === 'drum') {
    if (t.steps[at]) t.steps[at] = round01(t.steps[at] + by);
  } else for (const n of notes) n.v = round01(n.v + by);
}
// Clic gauche : poser ou retirer en glissant ; clic droit : gommer ; Alt + molette : force.
function stepRow(t, step) {
  const row = h('div', { className: 'cells', 'aria-label': `Pas de ${t.label}` });
  const cells = Array.from({ length: totalSteps() }, (_, i) =>
    h('button', { type: 'button', className: 'cell', 'data-step': i, 'aria-label': `${t.label}, pas ${i + 1}` }));
  row.append(...cells);
  const refresh = () => cells.forEach((cell, i) => showCell(cell, t, i));
  refresh();
  let paint = null;
  const apply = (i) => {
    const before = paint.marked ? null : JSON.stringify(beat);
    if (!setStep(t, i, paint.on)) return;
    if (before) { beatMark(before); paint.marked = true; }
    if (t.mode === 'notes') refresh();
    else showCell(cells[i], t, i);
  };
  row.onpointerdown = (e) => {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    row.setPointerCapture(e.pointerId);
    const i = stepAt(row, e, step);
    paint = drag = { on: e.button === 0 && !(velocityAt(t, i) > 0), last: i };
    beatUi.sel = t.uid;
    apply(i);
  };
  row.onpointermove = (e) => {
    if (!paint) return;
    const i = stepAt(row, e, step);
    for (const k of between(paint.last, i)) apply(k);
    paint.last = i;
  };
  row.onpointerup = row.onpointercancel = () => {
    if (!paint) return;
    paint = drag = null;
    saveBeat();
    renderBeat();
  };
  row.oncontextmenu = (e) => { e.preventDefault(); e.stopPropagation(); };
  row.addEventListener('wheel', (e) => {
    if (!e.altKey) return;
    e.preventDefault();
    const i = stepAt(row, e, step);
    if (!(velocityAt(t, i) > 0)) return;
    wheelMark();
    nudgeVelocity(t, i, t.notes.filter((n) => n.s === i), (e.deltaY || e.deltaX) < 0 ? 0.05 : -0.05);
    saveBeat();
    showCell(cells[i], t, i);
    if (t.uid === beatUi.sel) renderPattern();
  }, { passive: false });
  // Activation au clavier uniquement : la souris passe par pointerdown.
  row.onclick = (e) => {
    if (e.detail || !e.target.dataset.step) return;
    const i = Number(e.target.dataset.step);
    beatUi.sel = t.uid;
    beatEdit(() => setStep(t, i, !(velocityAt(t, i) > 0)));
  };
  return row;
}
const loopLength = (t) => (t.loopSteps % BAR ? `${t.loopSteps / 4} temps` : plural(t.loopSteps / BAR, 'mesure'));
const waiting = new Set();
// La forme d'onde d'un tour de boucle : une valeur par pixel.
function loopWave(buffer, t, width) {
  const data = buffer.getChannelData(0), span = (t.loopSteps * 15 / t.loopBpm) * buffer.sampleRate;
  return Array.from({ length: width }, (_, x) => {
    let peak = 0;
    const end = Math.min(data.length, Math.round(((x + 1) / width) * span));
    for (let i = Math.round((x / width) * span); i < end; i += 4) peak = Math.max(peak, Math.abs(data[i]));
    return Math.min(1, peak);
  });
}
// Le fichier wav, répété sur toute la frise comme des clips.
function loopRow(t, step) {
  const total = totalSteps(), buffer = hits.get(t.id), row = h('div', { className: 'clips', style: `width:${total * step}px`, 'data-steps': t.loopSteps });
  let wave = null;
  for (let at = 0; at < total; at += t.loopSteps) {
    const width = Math.max(1, Math.round(Math.min(t.loopSteps, total - at) * step) - 1);
    const canvas = h('canvas', { width, height: 28 });
    if (buffer) {
      wave ||= loopWave(buffer, t, Math.max(1, Math.round(t.loopSteps * step)));
      const g = canvas.getContext('2d');
      g.fillStyle = '#d6ccff99';
      for (let x = 0; x < width; x++) g.fillRect(x, 14 - Math.max(0.5, wave[x] * 13), 1, Math.max(1, wave[x] * 26));
    }
    row.append(h('div', { className: 'clip', style: `left:${at * step}px;width:${width}px` }, canvas));
  }
  // Posé sur la ligne : un clip étroit ne le coupe pas.
  row.append(h('span', {}, `Boucle wav · ${loopLength(t)} · ${fmtBpm(t.loopBpm)} BPM`));
  if (!buffer && !waiting.has(t.id)) {
    waiting.add(t.id);
    // En cas d'échec, l'identifiant reste en attente : pas de relance en boucle.
    loadHit(t.id).then(() => { waiting.delete(t.id); if (view === 'beat' && !drag) renderBeat(); }, () => {});
  }
  row.onclick = () => { beatUi.sel = t.uid; renderBeat(); };
  return row;
}
function laneRow(t, step) {
  const select = () => { beatUi.sel = t.uid; renderBeat(); };
  const title = beatButton(t.label, `Régler la piste ${t.label}`, select);
  title.classList.add('track');
  const source = beatButton(t.name || (t.synth ? 'Intégré' : 'Choisir…'), `Son de la piste ${t.label}`, () => chooseSound(t));
  source.classList.add('hit');
  source.title = `${t.name || (t.synth ? synthName(t) : 'Aucun son')} : cliquer pour choisir un son`;
  const volume = slider(`Volume (${t.label})`, t.vol, 0, 1, 0.01, () => '', (v) => (t.vol = v), newTrack(t.role).vol).querySelector('input');
  return h('div', { className: `lane${audible(t) ? '' : ' muted'}${t.uid === beatUi.sel ? ' sel' : ''}` },
    h('div', { className: 'lane-head' }, title, source,
      beatButton('▶', `Écouter ${t.label}`, () => audition(t)),
      ROLES[t.role].cat || t.role === 'loop' ? beatButton('⚄', `Autre son au hasard (${t.label})`, () => reroll(t)) : h('span'),
      beatButton('M', `Couper ${t.label} (M)`, () => beatEdit(() => (t.mute = !t.mute)), t.mute),
      beatButton('S', `Écouter ${t.label} seule (S)`, () => beatEdit(() => (t.solo = !t.solo)), t.solo),
      volume),
    t.mode === 'loop' ? loopRow(t, step) : stepRow(t, step));
}
function renderGrid() {
  const grid = $('#beat-grid'), x = grid.scrollLeft, step = (beatUi.step = fitStep(headWidth() + 2, 4, 34));
  grid.replaceChildren(h('div', { className: 'timeline', style: `--step:${step}px` },
    h('div', { className: 'lane rule' }, h('div', { className: 'lane-head' }, h('span', { className: 'dim' }, 'Pistes')), ruler(step)),
    beat.tracks.map((t) => laneRow(t, step)),
    h('div', { className: 'playline', hidden: true, 'data-step': step, style: `width:${step}px` })));
  grid.scrollLeft = x;
}
function zoomBy(factor, box, clientX) {
  const roll = box.id !== 'beat-grid', old = roll ? beatUi.rollStep : beatUi.step;
  const next = clamp(factor > 1 ? Math.max(old + 1, Math.round(old * factor)) : Math.min(old - 1, Math.round(old * factor)), 4, 48);
  const head = roll ? 60 : headWidth();
  const at = clientX === undefined ? head : clientX - box.getBoundingClientRect().left;
  const under = (box.scrollLeft + at - head) / old;
  beatUi.zoom = next;
  renderBeat();
  const after = roll ? $('#beat-pattern') : $('#beat-grid');
  if (!after) return;
  after.scrollLeft = under * (roll ? beatUi.rollStep : beatUi.step) - (at - head);
  if (roll) beatUi.rollX = after.scrollLeft;
}
function zoomWheel(e) {
  const box = e.currentTarget.id === 'beat-grid' ? e.currentTarget : $('#beat-pattern');
  if (!e.ctrlKey || !box) return;
  e.preventDefault();
  zoomBy(e.deltaY < 0 ? 1.25 : 0.8, box, e.clientX);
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
    pick('Type de piste', [...(t.id ? [['loop', 'Boucle (fichier wav)']] : []), ['drum', 'Rythme (coups)'], ['notes', 'Mélodie (notes)']], t.mode, (mode) => {
      if (mode === 'loop') return guard(async () => { const buffer = await loadHit(t.id); beatEdit(() => makeLoop(t, buffer, t.loopBpm)); })();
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
  const loop = t.mode === 'loop', plays = loop ? t.back || ROLES[t.role].mode : t.mode;
  const instruments = plays === 'notes'
    ? INSTRUMENTS.filter(([id]) => id !== 'kit' && id !== 'drums')
    : [...DRUM_KINDS, 'openhat'].map((k) => [k, ROLES[k].label]);
  const options = [...(t.id ? [['', 'Son de la bibliothèque']] : t.synth ? [] : [['', 'Aucun']]), ...instruments];
  const percent = (v) => `${Math.round(v * 100)} %`;
  const seconds = (v) => `${v.toFixed(2)} s`;
  const base = newTrack(t.role);
  const source = h('div', { className: 'beat-row' },
    h('b', {}, t.name || (t.synth ? synthName(t) : 'Aucun son')),
    beatButton('Choisir dans la bibliothèque…', 'Choisir un son de la bibliothèque', () => chooseSound(t)),
    h('label', {}, 'Instrument intégré', pick('Instrument intégré', options, t.id ? '' : t.synth, (synth) => {
      if (!synth) return;
      beatEdit(() => Object.assign(t, { mode: plays, synth, id: null, name: '', sync: false }));
      guard(() => audition(t))();
    })));
  const knobs = h('div', { className: 'knobs' },
    slider('Volume', t.vol, 0, 1, 0.01, percent, (v) => (t.vol = v), base.vol),
    slider('Panoramique', t.pan, -1, 1, 0.05, (v) => (v ? `${Math.round(Math.abs(v) * 100)} % ${v < 0 ? 'gauche' : 'droite'}` : 'centre'), (v) => (t.pan = v), 0),
    loop ? null : slider('Hauteur', t.tune, -24, 24, 1, (v) => `${v > 0 ? '+' : ''}${v} demi-tons`, (v) => (t.tune = v), 0),
    t.id && !loop ? slider('Attaque', t.attack, 0, 0.5, 0.01, seconds, (v) => (t.attack = v), base.attack) : null,
    t.id && t.mode === 'notes' ? slider('Relâchement', t.release, 0.02, 2, 0.02, seconds, (v) => (t.release = v), base.release) : null,
    slider('Réverbération', t.verb, 0, 0.8, 0.01, percent, (v) => (t.verb = v), base.verb),
    slider('Écho calé au tempo', t.delay, 0, 0.8, 0.01, percent, (v) => (t.delay = v), base.delay));
  if (loop) {
    const moved = Math.abs(beatBpm() - t.loopBpm) > 0.01;
    return [source, knobs, h('div', { className: 'beat-row' },
      h('span', { className: 'dim' }, moved
        ? `Boucle calée de ${fmtBpm(t.loopBpm)} à ${fmtBpm(beatBpm())} BPM : sa hauteur change.`
        : 'Le fichier tourne en boucle, tel quel.'),
      moved ? beatButton(`Revenir à ${fmtBpm(t.loopBpm)} BPM`, 'Reprendre le tempo de la boucle', () => { setTempo(t.loopBpm); saveBeat(); renderBeat(); }) : null)];
  }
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
    h('label', {}, 'Durée', pick('Durée des notes', [...LENGTHS, ...(LENGTHS.some(([v]) => v === beatUi.length) ? [] : [[beatUi.length, `${beatUi.length}/16`]])].map(([v, l]) => [String(v), l]), String(beatUi.length), (v) => (beatUi.length = Number(v)))),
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
const eraseNotes = (t, gone) => (t.notes = t.notes.filter((n) => !gone.has(n)));
// Comme le piano roll de FL Studio : clic pose, glisser déplace, bord droit allonge, clic droit gomme,
// Ctrl sélectionne, Maj copie.
function pianoRoll(t, step) {
  const pitches = rollPitches(t), total = totalSteps();
  const area = h('div', { className: 'roll-area', style: `width:${total * step}px;height:${pitches.length * ROW}px;--step:${step}px` });
  const frame = h('div', { className: 'box', hidden: true });
  const line = h('div', { className: 'playline', hidden: true, 'data-step': step, style: `width:${step}px` });
  const paint = () => area.replaceChildren(
    ...pitches.map((n, row) => h('div', { className: `roll-row${n % 12 === keyIndex() ? ' tonic' : ''}${inScale(n) ? '' : ' off'}`, style: `top:${row * ROW}px` })),
    ...t.notes.filter((x) => pitches.includes(x.n)).map((x) =>
      h('div', { className: `note${beatUi.picked.has(x) ? ' picked' : ''}`, style: `left:${x.s * step}px;width:${x.l * step - 1}px;top:${pitches.indexOf(x.n) * ROW}px;--v:${x.v}` }, x.l * step > 22 ? noteName(x.n) : '')),
    frame, line);
  paint();
  const where = (e) => {
    const r = area.getBoundingClientRect(), x = clamp((e.clientX - r.left) / step, 0, total - 0.001), y = clamp(e.clientY - r.top, 0, r.height - 1);
    return { x, y, step: Math.floor(x), row: clamp(Math.floor(y / ROW), 0, pitches.length - 1) };
  };
  const noteAt = (p) => t.notes.findLast((n) => n.n === pitches[p.row] && p.x >= n.s && p.x < n.s + n.l);
  const onEdge = (p, n) => (n.s + n.l - p.x) * step < Math.min(8, (n.l * step) / 3);
  const change = () => { if (!drag.marked) { beatMark(drag.before); drag.marked = true; } };
  const erase = (p) => {
    const n = noteAt(p);
    if (!n) return;
    change();
    eraseNotes(t, new Set([n]));
    beatUi.picked.delete(n);
  };
  const hear = (note, v) => guard(() => audition(t, note, v))();
  area.oncontextmenu = (e) => { e.preventDefault(); e.stopPropagation(); };
  area.onpointerdown = (e) => {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    area.setPointerCapture(e.pointerId);
    const p = where(e), hit = noteAt(p), before = JSON.stringify(beat);
    if (e.button === 2) {
      drag = { mode: 'erase', from: p, before };
      erase(p);
      return paint();
    }
    if (e.ctrlKey || e.metaKey) {
      drag = { mode: 'box', from: p, base: new Set(beatUi.picked), keep: e.shiftKey, hit };
      return;
    }
    if (!hit) {
      const added = chordFrom(t, pitches[p.row], p.step);
      beatUi.picked = new Set();
      drag = { mode: 'move', from: p, before, notes: added, anchor: added[0], origin: added.map((n) => ({ ...n })) };
      change();
      t.notes.push(...added);
      for (const n of added) hear(n.n);
      return paint();
    }
    const sizing = !e.shiftKey && onEdge(p, hit);
    if (!beatUi.picked.has(hit)) beatUi.picked = new Set([hit]);
    let notes = t.notes.filter((n) => beatUi.picked.has(n)), anchor = hit, copies = null;
    if (e.shiftKey) {
      copies = notes.map((n) => ({ ...n }));
      anchor = copies[notes.indexOf(hit)];
      t.notes.push(...copies);
      beatUi.picked = new Set((notes = copies));
    }
    drag = { mode: sizing ? 'size' : 'move', from: p, before, notes, anchor, copies, origin: notes.map((n) => ({ ...n })) };
    hear(hit.n, hit.v);
    paint();
  };
  area.onpointermove = (e) => {
    const p = where(e);
    if (!drag) {
      const n = noteAt(p);
      area.style.cursor = n ? (onEdge(p, n) ? 'ew-resize' : 'grab') : 'crosshair';
      return;
    }
    if (drag.mode === 'erase') {
      // Un geste rapide saute des pas : tout le trajet est gommé.
      const a = drag.from, count = Math.max(1, Math.ceil(Math.max(Math.abs(p.x - a.x), Math.abs(p.row - a.row))) * 2);
      for (let i = 1; i <= count; i++) erase({ x: a.x + ((p.x - a.x) * i) / count, row: Math.round(a.row + ((p.row - a.row) * i) / count) });
      drag.from = p;
    } else if (drag.mode === 'box') {
      const a = drag.from;
      if (!drag.moved && Math.abs(p.x - a.x) * step < 4 && Math.abs(p.y - a.y) < 4) return;
      drag.moved = true;
      const left = Math.min(a.x, p.x), right = Math.max(a.x, p.x), top = Math.min(a.row, p.row), bottom = Math.max(a.row, p.row);
      beatUi.picked = new Set(drag.keep ? drag.base : []);
      for (const n of t.notes) {
        const row = pitches.indexOf(n.n);
        if (row >= top && row <= bottom && n.s < right && n.s + n.l > left) beatUi.picked.add(n);
      }
      Object.assign(frame.style, { left: `${left * step}px`, width: `${(right - left) * step}px`, top: `${Math.min(a.y, p.y)}px`, height: `${Math.abs(p.y - a.y)}px` });
      frame.hidden = false;
    } else if (drag.mode === 'move') {
      const o = drag.origin;
      const ds = clamp(p.step - drag.from.step, -Math.min(...o.map((n) => n.s)), total - Math.max(...o.map((n) => n.s + n.l)));
      const rows = o.map((n) => pitches.indexOf(n.n)).filter((r) => r >= 0);
      const dr = rows.length ? clamp(p.row - drag.from.row, -Math.min(...rows), pitches.length - 1 - Math.max(...rows)) : 0;
      if (!ds && !dr && !drag.moved) return;
      change();
      drag.moved = true;
      drag.notes.forEach((n, i) => {
        const row = pitches.indexOf(o[i].n), pitch = row < 0 ? o[i].n : pitches[row + dr];
        if (pitch !== n.n && n === drag.anchor) hear(pitch, n.v);
        n.s = o[i].s + ds;
        n.n = pitch;
      });
    } else {
      const i = drag.notes.indexOf(drag.anchor), o = drag.origin;
      const by = clamp(p.step - o[i].s + 1, 1, total - o[i].s) - o[i].l;
      if (!by && !drag.moved) return;
      change();
      drag.moved = true;
      drag.notes.forEach((n, k) => (n.l = clamp(o[k].l + by, 1, total - n.s)));
    }
    paint();
  };
  area.onpointerup = area.onpointercancel = () => {
    if (!drag) return;
    const done = drag;
    drag = null;
    if (done.mode === 'box') {
      if (!done.moved && done.hit) {
        if (!beatUi.picked.delete(done.hit)) beatUi.picked.add(done.hit);
      } else if (!done.moved) beatUi.picked.clear();
      frame.hidden = true;
      return paint();
    }
    // Maj + clic sans glisser : pas de copie posée sur l'original.
    if (done.copies && !done.moved) {
      eraseNotes(t, new Set(done.copies));
      beatUi.picked = new Set();
    } else if (done.marked && done.notes) settle(t, done.notes);
    // La longueur choisie sert pour les notes suivantes.
    if (done.mode === 'size' && done.moved) beatUi.length = done.anchor.l;
    saveBeat();
    renderBeat();
  };
  area.addEventListener('wheel', (e) => {
    const n = e.altKey && noteAt(where(e));
    if (!n) return;
    e.preventDefault();
    wheelMark();
    nudgeVelocity(t, n.s, beatUi.picked.has(n) ? [...beatUi.picked] : [n], (e.deltaY || e.deltaX) < 0 ? 0.05 : -0.05);
    saveBeat();
    renderPattern();
  }, { passive: false });
  return h('div', { className: 'roll' },
    h('div', { className: 'roll-keys' }, pitches.map((n) => h('button', {
      type: 'button', className: n % 12 === keyIndex() ? 'tonic' : '', title: `Écouter ${noteName(n)}`, onclick: guard(() => audition(t, n)),
    }, noteName(n)))),
    area);
}
function velocityLane(t, step) {
  const total = totalSteps();
  const bars = h('div', { className: 'velocity', 'aria-label': 'Force de chaque coup', style: `width:${total * step}px;--step:${step}px` });
  const columns = Array.from({ length: total }, (_, i) => h('div', { 'data-step': i }));
  bars.append(...columns);
  const show = (i) => {
    const v = velocityAt(t, i);
    columns[i].replaceChildren(...(v ? [h('i', { style: `height:${v * 100}%` })] : []));
  };
  columns.forEach((_, i) => show(i));
  let last = null;
  // Entre deux positions de la souris, la force suit une droite.
  const set = (e) => {
    const r = bars.getBoundingClientRect(), at = stepAt(bars, e, step), v = round01(1 - (e.clientY - r.top) / r.height);
    const from = last || { at, v };
    for (const i of between(from.at, at)) {
      const value = at === from.at ? v : round01(from.v + ((v - from.v) * (i - from.at)) / (at - from.at));
      if (t.mode === 'drum') { if (t.steps[i]) t.steps[i] = value; }
      else for (const n of t.notes) if (n.s === i && (!beatUi.picked.size || beatUi.picked.has(n))) n.v = value;
      show(i);
    }
    last = { at, v };
  };
  bars.onpointerdown = (e) => {
    if (e.button) return;
    e.preventDefault();
    bars.setPointerCapture(e.pointerId);
    beatMark();
    drag = { mode: 'velocity' };
    last = null;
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
  if (!t || !box || t.mode === 'loop') return;
  beatUi.picked = new Set(t.notes.filter((n) => beatUi.picked.has(n)));
  const step = beatUi.rollStep, x = beatUi.rollX;
  box.replaceChildren(...[
    h('div', { className: 'roll-top' }, h('span'), ruler(step)),
    t.mode === 'notes' ? pianoRoll(t, step) : null,
    velocityLane(t, step),
  ].filter(Boolean));
  box.scrollLeft = x;
  paintMarks();
  showPlayhead();
}
function renderEditor() {
  const t = chosenTrack(), box = $('#beat-editor');
  box.hidden = !t;
  if (!t) return box.replaceChildren();
  // Mesuré sur la frise : l'éditeur a ses marges et la colonne des notes en plus.
  beatUi.rollStep = fitStep(96, 14, 48);
  box.replaceChildren(trackHead(t), ...soundPanel(t), ...(t.mode === 'loop' ? [] : [toolsRow(t), h('div', { id: 'beat-pattern', onscroll: (e) => (beatUi.rollX = e.target.scrollLeft) })]));
  renderPattern();
}

/* ---------- choix d'un son ---------- */
function chooseSound(t) {
  let chosen = null, timer = 0, latest = 0;
  const query = h('input', { type: 'search', placeholder: 'Nom du son, du pack…' });
  const category = choice('category', [['', 'Toutes les catégories'], ...SOUND_CATEGORIES.map((c) => [c, ROLES[c]?.label || c[0].toUpperCase() + c.slice(1)])], ROLES[t.role].cat);
  const kind = choice('kind', [['loop', 'Boucles'], ['oneshot', 'Sons isolés'], ['', 'Tout']], t.mode === 'loop' || wantsLoop(t.role) ? 'loop' : '');
  const pack = choice('pack', [['', 'Tous les packs']], '');
  guard(async () => {
    for (const p of await api('/api/packs')) if (p.samples) pack.add(new Option(p.name, p.id));
  })();
  const list = h('div', { className: 'picker' });
  const load = guard(async () => {
    const mine = ++latest;
    const params = new URLSearchParams({ family: 'audio', limit: 60, sort: 'name' });
    if (query.value) params.set('q', query.value);
    if (category.value) params.set('category', category.value);
    if (kind.value) params.set('kind', kind.value);
    if (pack.value) params.set('pack', pack.value);
    const { items } = await api(`/api/samples?${params}`);
    if (mine !== latest) return;
    // Le pack et son dernier dossier : « Mon pack / Kicks ».
    const place = (s) => [...new Set([s.pack, s.folder?.split('/').pop()])].filter(Boolean).join(' / ');
    list.replaceChildren(...(items.length ? items.map((s) => h('button', {
      type: 'button', 'aria-pressed': 'false',
      onclick: (e) => {
        chosen = s;
        for (const b of list.children) b.setAttribute('aria-pressed', String(b === e.currentTarget));
        guard(() => previewSample(s))();
      },
      title: place(s),
    }, h('span', {}, s.name, h('em', {}, place(s))), h('small', {}, [s.bpm && `${fmtBpm(s.bpm)} BPM`, s.key, s.duration != null && fmtDur(s.duration)].filter(Boolean).join(' · '))))
      : [h('p', { className: 'dim' }, 'Aucun son trouvé : essaie « Toutes les catégories », « Tout » ou « Tous les packs »')]));
  });
  query.oninput = () => { clearTimeout(timer); timer = setTimeout(load, 250); };
  query.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); load(); } };
  category.onchange = kind.onchange = pack.onchange = load;
  dialog(`Son de « ${t.label} »`, [field('Recherche', query), field('Catégorie', category), field('Type', kind), field('Pack', pack), list], () => { if (chosen) return assign(t, chosen); }, 'Utiliser ce son');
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
  $('#beat-undo').disabled = !beatPast.length;
  $('#beat-redo').disabled = !beatFuture.length;
  $('#beat-bars').value = beat.bars;
  $('#beat-double').disabled = beat.bars * 2 > MAX_BARS;
}
function renderBeat() {
  if (!me) return;
  openStore();
  if (!chosenTrack()) beatUi.sel = (beat.tracks.find((t) => t.mode === 'notes') || beat.tracks[0])?.uid;
  // Après une annulation ou un raccourcissement, le départ et la boucle restent dans le motif.
  if (beatRegion && beatRegion[1] > totalSteps()) beatRegion = null;
  if (beatCursor >= totalSteps()) beatCursor = 0;
  renderHead();
  renderGrid();
  renderEditor();
  paintMarks();
  showPlayhead();
  showTransport();
  if (beat.tracks.some((t) => t.toLoop)) readyHits();
}
function showPlayhead() {
  const at = beatUi.playing;
  for (const line of $$('#view-beat .playline')) {
    line.hidden = at < 0;
    line.style.transform = `translateX(${at * line.dataset.step}px)`;
  }
}
// La frise tourne la page pour garder la tête de lecture à l'écran.
function followHead(box, step, head) {
  if (!box || drag) return;
  const x = beatUi.playing * step;
  if (x < box.scrollLeft || x + step > box.scrollLeft + box.clientWidth - head) box.scrollLeft = x;
}
function markStep(n) {
  beatUi.playing = n < 0 ? -1 : n % totalSteps();
  showPlayhead();
  if (n < 0) return;
  followHead($('#beat-grid'), beatUi.step, headWidth());
  followHead($('#beat-pattern'), beatUi.rollStep, 60);
}
function resize(bars) {
  if (bars !== beat.bars) beatEdit(() => resizeSong(bars));
}

/* ---------- raccourcis, comme dans FL Studio ---------- */
function beatShortcuts() {
  const rows = [
    ['Espace', 'Lecture / arrêt'], ['Début', 'Revenir au début'], ['Clic sur la règle', 'Départ de lecture'], ['Glisser sur la règle', 'Passage joué en boucle ; double-clic pour tout rejouer'],
    ['Clic gauche (pas)', 'Poser ou retirer ; glisser pour peindre'], ['Clic droit', 'Gommer ; glisser pour en gommer plusieurs'],
    ['Clic (piano roll)', 'Poser une note ; glisser pour la déplacer'], ['Bord droit d’une note', 'Changer sa durée'],
    ['Ctrl + glisser', 'Sélectionner un cadre'], ['Ctrl + clic', 'Ajouter ou retirer de la sélection'], ['Maj + glisser', 'Copier des notes'],
    ['Alt + molette', 'Force d’un coup ou d’une note'], ['Ctrl + molette', 'Zoom'], ['Maj + molette', 'Faire défiler les mesures'],
    ['Ctrl A / Ctrl D', 'Tout sélectionner / désélectionner'], ['Ctrl C / X / V', 'Copier / couper / coller au départ de lecture'],
    ['Ctrl B', 'Répéter la sélection à droite ; sans sélection, doubler les mesures'], ['Suppr', 'Effacer la sélection'],
    ['← →', 'Déplacer la sélection'], ['↑ ↓', 'Monter ou descendre dans la gamme ; avec Ctrl, d’une octave'], ['Maj ← →', 'Raccourcir ou allonger'],
    ['M / S', 'Couper / isoler la piste choisie'], ['Ctrl Z / Ctrl Y', 'Annuler / rétablir (aussi Ctrl Alt Z et Ctrl Maj Z)'],
    ['Réglage', 'Molette pour ajuster ; double-clic pour la valeur d’origine'], ['? ou F1', 'Cette aide'],
  ];
  dialog('Raccourcis de la boîte à rythmes', [h('dl', { className: 'facts beat-keys' }, rows.flatMap(([k, what]) => [h('dt', {}, h('kbd', {}, k)), h('dd', {}, what)]))],
    async () => {}, 'Fermer');
}
const melody = () => { const t = chosenTrack(); return t?.mode === 'notes' ? t : null; };
const picked = () => melody()?.notes.filter((n) => beatUi.picked.has(n)) || [];
function addNotes(t, notes) {
  const total = totalSteps();
  const kept = notes.filter((n) => n.s < total).map((n) => ({ ...n, l: Math.min(n.l, total - n.s) }));
  t.notes.push(...kept);
  settle(t, kept);
  beatUi.picked = new Set(kept);
}
function copyNotes(cut) {
  const t = melody(), notes = picked().length ? picked() : t.notes;
  if (!notes.length) return;
  const first = Math.min(...notes.map((n) => n.s));
  beatUi.clip = notes.map((n) => ({ ...n, s: n.s - first }));
  if (cut) beatEdit(() => eraseNotes(t, new Set(notes)));
  else toast(notes.length > 1 ? `${notes.length} notes copiées` : '1 note copiée');
}
function pasteNotes() {
  const t = melody();
  if (beatUi.clip.length) beatEdit(() => addNotes(t, beatUi.clip.map((n) => ({ ...n, s: n.s + beatCursor }))));
}
function duplicateRight() {
  const t = melody(), notes = picked();
  if (!notes.length) {
    if (beat.bars * 2 > MAX_BARS) return toast(`${MAX_BARS} mesures au plus`);
    return resize(beat.bars * 2);
  }
  const first = Math.min(...notes.map((n) => n.s)), span = 4 * Math.ceil((Math.max(...notes.map((n) => n.s + n.l)) - first) / 4);
  const copies = notes.map((n) => ({ ...n, s: n.s + span }));
  const need = Math.min(MAX_BARS, Math.ceil(Math.max(...copies.map((n) => n.s + n.l)) / BAR));
  beatEdit(() => {
    if (need > beat.bars) resizeSong(need);
    addNotes(t, copies);
  });
}
function nudgeNotes(key, octave, length) {
  const t = melody(), notes = picked(), total = totalSteps();
  beatEdit(() => {
    if (key === 'arrowleft' || key === 'arrowright') {
      const by = key === 'arrowleft' ? -1 : 1;
      if (length) for (const n of notes) n.l = clamp(n.l + by, 1, total - n.s);
      else if (notes.every((n) => n.s + by >= 0 && n.s + n.l + by <= total)) for (const n of notes) n.s += by;
    } else {
      const up = key === 'arrowup' ? 1 : -1;
      for (const n of notes) {
        let next = n.n + (octave ? 12 * up : up);
        while (!octave && !inScale(next) && next > 0 && next < 127) next += up;
        n.n = clampNote(next);
      }
      // La vue suit la sélection quand elle sort des deux octaves affichées.
      if (notes.every((n) => n.n > rootAt(t.oct) + 24)) t.oct = clamp(t.oct + 12, 0, 96);
      if (notes.every((n) => n.n < rootAt(t.oct))) t.oct = clamp(t.oct - 12, 0, 96);
    }
    settle(t, notes);
  });
}

/* ---------- commandes ---------- */
// Un envoi ou un rendu à la fois : un double-clic créerait deux fois le fichier.
const exclusive = (button, run) => (button.onclick = guard(async () => {
  button.disabled = true;
  try { await run(); } finally { button.disabled = false; }
}));
$('#beat-key').append(...NOTES.map((n) => new Option(n, n)));
$('#beat-scale').append(...Object.entries(SCALES).map(([id, { label }]) => new Option(label, id)));
$('#beat-style').append(...STYLE_GROUPS.map(([group, ids]) => h('optgroup', { label: group }, ids.map((id) => new Option(STYLES[id][0], id)))));
$('#beat-bars').append(...Array.from({ length: MAX_BARS }, (_, i) => new Option(i + 1, i + 1)));
$('#beat-bars').onchange = (e) => resize(Number(e.target.value));
$('#beat-double').onclick = () => resize(beat.bars * 2);
$('#beat-zoom-out').onclick = () => zoomBy(0.75, $('#beat-grid'));
$('#beat-zoom-in').onclick = () => zoomBy(1.35, $('#beat-grid'));
$('#beat-zoom-fit').onclick = () => { beatUi.zoom = beatUi.rollX = 0; $('#beat-grid').scrollLeft = 0; renderBeat(); };
$('#beat-help').onclick = beatShortcuts;
$('#beat-grid').addEventListener('wheel', zoomWheel, { passive: false });
$('#beat-editor').addEventListener('wheel', zoomWheel, { passive: false });
// En mode « Ajuster », la frise suit la largeur de la fenêtre.
let gridWidth = 0;
new ResizeObserver(([entry]) => {
  const width = Math.round(entry.contentRect.width);
  if (!width || width === gridWidth) return;
  gridWidth = width;
  if (view === 'beat' && me && !beatUi.zoom && !drag) requestAnimationFrame(renderBeat);
}).observe($('#beat-grid'));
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
  if (chosenTrack()?.mode === 'loop') renderEditor();
};
bpmInput.addEventListener('input', () => ($('#beat-tempo').value = bpmInput.value));
$('#beat-key').onchange = (e) => beatEdit(() => retarget(e.target.value, beat.scale));
$('#beat-scale').onchange = (e) => beatEdit(() => retarget(beat.key, e.target.value));
$('#beat-style').onchange = (e) => {
  const style = e.target.value;
  const bars = Math.max(...Object.values(STYLES[style][2]).map((line) => line.length)) / BAR;
  beatMark();
  beat.style = style;
  if (beat.bars < bars) resizeSong(bars);
  applyStyle(beat, style);
  if (beat.tracks.some(isLoop)) toast('Tempo gardé : ce sont les boucles wav qui le donnent');
  else setTempo(STYLES[style][1]);
  saveBeat();
  renderBeat();
};
$('#beat-swing').oninput = (e) => {
  beat.swing = Number(e.target.value);
  e.target.style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  saveBeat();
};
tweak($('#beat-swing'), 0, 0.6, 0.01, 0.02, 0);
$('#beat-tempo').addEventListener('wheel', (e) => {
  e.preventDefault();
  e.target.value = beatBpm() + (e.deltaY < 0 ? 1 : -1);
  e.target.onchange(e);
}, { passive: false });
exclusive($('#beat-kit'), () => randomKit());
$('#beat-clear').onclick = () => beatEdit(() => {
  for (const t of beat.tracks) {
    t.steps = t.steps.map(() => 0);
    t.notes = [];
    if (t.mode === 'loop') Object.assign(t, { mode: t.back || ROLES[t.role].mode, id: null, name: '' });
  }
});
$('#beat-add').onchange = (e) => {
  const role = e.target.value;
  e.target.value = '';
  if (!role) return;
  if (beat.tracks.length >= MAX_TRACKS) return toast('La boîte à rythmes est pleine : retire une piste');
  beatEdit(() => {
    const t = newTrack(role, uniqueLabel(ROLES[role].label));
    beat.tracks.push(t);
    beatUi.sel = t.uid;
  });
};
exclusive($('#beat-save'), saveLoop);
exclusive($('#beat-wav'), downloadLoop);
exclusive($('#beat-mid'), async () => downloadMidi());
// La fenêtre Windows et le plugin refusent les adresses « blob: » : on y passe par la bibliothèque.
$('#beat-wav').hidden = $('#beat-mid').hidden = Boolean(window.LS_SHELL || window.LS_DESKTOP);
// En phase de capture : sur cette page, ces touches pilotent le rythme et non le lecteur.
window.addEventListener('keydown', (e) => {
  if (view !== 'beat' || !me || $('#dialog').open || !$('#palette').hidden) return;
  const key = e.key.toLowerCase(), ctrl = e.ctrlKey || e.metaKey;
  if (e.altKey && !(ctrl && key === 'z')) return;
  if (e.target.closest?.('input:not([type=range]):not([type=checkbox]),textarea,select')) return;
  const t = melody(), some = picked().length;
  let run = null;
  if (ctrl) {
    if (key === 'z') run = e.shiftKey ? () => beatRedo() : () => beatUndo();
    else if (key === 'y') run = () => beatRedo();
    else if (key === 'b') run = duplicateRight;
    else if (key === 'a' && t) run = () => { beatUi.picked = new Set(t.notes); renderPattern(); };
    else if (key === 'd') run = () => { beatUi.picked.clear(); renderPattern(); };
    else if ((key === 'c' || key === 'x') && t) run = () => copyNotes(key === 'x');
    else if (key === 'v' && t) run = pasteNotes;
    else if (some && (key === 'arrowup' || key === 'arrowdown')) run = () => nudgeNotes(key, true);
  } else if (key === ' ') run = guard(toggleBeat);
  else if (key === 'home' && e.target.type !== 'range') run = () => { setCursor(0); $('#beat-grid').scrollLeft = 0; };
  else if ((key === 'delete' || key === 'backspace') && some) run = () => beatEdit(() => eraseNotes(t, beatUi.picked));
  else if (key === 'escape' && some) run = () => { beatUi.picked.clear(); renderPattern(); };
  else if (key.startsWith('arrow')) {
    if (some) run = () => nudgeNotes(key, false, e.shiftKey);
    // Sans sélection, les flèches ne font que défiler : elles ne lancent pas un fichier.
    else return e.stopImmediatePropagation();
  } else if ((key === 'm' || key === 's') && chosenTrack()) {
    const track = chosenTrack();
    run = () => beatEdit(() => (key === 'm' ? (track.mute = !track.mute) : (track.solo = !track.solo)));
  } else if (key === '?' || key === 'f1') run = beatShortcuts;
  if (!run) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  run();
}, true);
