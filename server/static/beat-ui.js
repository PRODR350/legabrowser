'use strict';
/* ---------- boîte à rythmes : interface ---------- */
const beatUi = { page: 0, follow: true, sel: null, playing: -1, filters: { category: '', key: '', near: false }, picker: false, search: '' };
let bxPaint = null;
const bxButton = (label, title, run, on) => h('button', { type: 'button', title, 'aria-label': title, 'aria-pressed': on === undefined ? undefined : String(Boolean(on)), onclick: guard(run) }, label);
const bxEdit = (change) => { beatMark(); change(); saveBeat(); renderBeat(); };
const chosenRow = () => beat.rows.find((r) => r.uid === beatUi.sel);
const barsText = (steps) => (steps % BAR ? plural(steps / 4, 'temps', 'temps') : plural(steps / BAR, 'mesure'));
// Un envoi, un tirage ou un rendu à la fois : un double-clic ne les lance pas deux fois.
const exclusive = (button, run) => (button.onclick = guard(async () => {
  button.disabled = true;
  try { await run(); } finally { button.disabled = false; }
}));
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
function bxSlider(label, value, min, max, step, format, apply, reset) {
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
  return h('label', { className: 'bx-slider' }, h('span', {}, label), el, text);
}
const percent = (v) => `${Math.round(v * 100)} %`;
const semitones = (v) => (v ? `${v > 0 ? '+' : ''}${v} demi-ton${Math.abs(v) > 1 ? 's' : ''}` : 'd’origine');
const sides = (v) => (Math.abs(v) < 0.05 ? 'centre' : `${Math.round(Math.abs(v) * 100)} % ${v < 0 ? 'gauche' : 'droite'}`);

/* ---------- genre et motifs ---------- */
function chooseGenre(genre) {
  const wasEmpty = !beat.lead;
  bxEdit(() => {
    applyPattern(beat, genre, 0);
    setTempo(STYLES[genre][1]);
  });
  if (!wasEmpty) toast(`${STYLES[genre][0]} à ${STYLES[genre][1]} BPM : la lead suit le tempo`);
}
function renderGenres() {
  $('#beat-genres').replaceChildren(...STYLE_GROUPS.map(([group, ids]) => h('div', { className: 'bx-group' }, h('span', {}, group),
    ids.map((id) => bxButton(STYLES[id][0], `${STYLES[id][0]} · ${STYLES[id][1]} BPM`, () => chooseGenre(id), beat.genre === id)))));
  const variants = STYLES[beat.genre][2];
  $('#beat-patterns').replaceChildren(h('span', {}, `Motifs ${STYLES[beat.genre][0]}`),
    ...variants.map(([name], i) => bxButton(`${'ABCDEF'[i]} · ${name}`, `Motif ${name}`, () => bxEdit(() => applyPattern(beat, beat.genre, i)), beat.variant === i)),
    ...(beat.variant < 0 ? [h('em', {}, 'motif personnalisé')] : []));
}

/* ---------- séquenceur de batterie ---------- */
function paintCell(cell, v) {
  cell.setAttribute('aria-pressed', String(Boolean(v)));
  cell.style.setProperty('--v', v || 1);
}
function setHit(row, at, v) {
  if (row.steps[at] === v) return;
  row.steps[at] = v;
  beat.variant = -1;
  const cell = $(`#beat-grid [data-row="${row.uid}"] [data-s="${at}"]`);
  if (cell) paintCell(cell, v);
}
function endPaint() {
  if (!bxPaint) return;
  bxPaint = null;
  saveBeat();
  renderGenres();
  renderTransport();
}
window.addEventListener('pointerup', endPaint);
window.addEventListener('pointercancel', endPaint);
window.addEventListener('blur', endPaint);
const cellAt = (e) => document.elementFromPoint(e.clientX, e.clientY)?.closest?.('#beat-grid .bx-cell');
// Un seul geste sur toute la grille : on peut peindre d'une piste à l'autre.
$('#beat-grid').addEventListener('pointerdown', (e) => {
  const cell = e.target.closest('.bx-cell');
  if (!cell || (e.button !== 0 && e.button !== 2)) return;
  e.preventDefault();
  const row = beat.rows.find((r) => r.uid === cell.closest('[data-row]').dataset.row), at = Number(cell.dataset.s);
  const value = e.button === 2 || (row.steps[at] && !e.shiftKey) ? 0 : e.shiftKey ? 0.45 : 1;
  beatMark();
  bxPaint = { value };
  if (cell.hasPointerCapture?.(e.pointerId)) cell.releasePointerCapture(e.pointerId);
  setHit(row, at, value);
  if (value && !beatOn) guard(() => audition(row))();
});
$('#beat-grid').addEventListener('pointermove', (e) => {
  if (!bxPaint) return;
  if (!e.buttons) return endPaint();
  const cell = cellAt(e);
  if (cell) setHit(beat.rows.find((r) => r.uid === cell.closest('[data-row]').dataset.row), Number(cell.dataset.s), bxPaint.value);
});
// Au clavier : Entrée sur une case la pose ou la retire.
$('#beat-grid').addEventListener('click', (e) => {
  const cell = e.target.closest('.bx-cell');
  if (!cell || e.detail) return;
  const row = beat.rows.find((r) => r.uid === cell.closest('[data-row]').dataset.row), at = Number(cell.dataset.s);
  bxEdit(() => { row.steps[at] = row.steps[at] ? 0 : 1; beat.variant = -1; });
  $(`#beat-grid [data-row="${row.uid}"] [data-s="${at}"]`)?.focus();
});
$('#beat-grid').addEventListener('contextmenu', (e) => { if (e.target.closest('.bx-cell')) e.preventDefault(); });
$('#beat-grid').addEventListener('wheel', (e) => {
  const cell = e.target.closest('.bx-cell');
  if (!cell || !e.altKey) return;
  e.preventDefault();
  const row = beat.rows.find((r) => r.uid === cell.closest('[data-row]').dataset.row), at = Number(cell.dataset.s);
  if (!row.steps[at]) return;
  bxEdit(() => (row.steps[at] = Math.round(clamp(row.steps[at] + (e.deltaY < 0 ? 0.1 : -0.1), 0.1, 1) * 100) / 100));
}, { passive: false });

function drumRow(row) {
  const from = beatUi.page * BAR;
  const sound = row.id ? row.name : ROLES[row.role].synth ? 'Son intégré' : 'Choisir un son…';
  const head = h('div', { className: 'bx-head' },
    h('button', { type: 'button', className: 'bx-name', title: 'Écouter et régler la piste', onclick: guard(async () => { beatUi.sel = beatUi.sel === row.uid ? null : row.uid; renderDrums(); await audition(row); }) }, row.label),
    h('button', { type: 'button', className: `bx-sound${row.id && broken.has(row.id) ? ' bad' : ''}`, title: row.id && broken.has(row.id) ? 'Fichier illisible : choisis un autre son' : 'Choisir le son', onclick: () => chooseSound(row) }, sound),
    bxButton('🎲', `Autre son au hasard pour ${row.label}`, () => rerollRow(row)),
    bxButton('M', 'Couper la piste', () => bxEdit(() => (row.mute = !row.mute)), row.mute),
    bxButton('S', 'Entendre seulement cette piste', () => bxEdit(() => (row.solo = !row.solo)), row.solo),
    bxButton(row.lock ? '🔒' : '🔓', row.lock ? 'Verrouillée : le hasard n’y touche pas' : 'Verrouiller contre le hasard', () => bxEdit(() => (row.lock = !row.lock)), row.lock));
  const cells = h('div', { className: 'bx-cells' }, row.steps.slice(from, from + BAR).map((v, i) => {
    const at = from + i;
    const cell = h('button', { type: 'button', className: `bx-cell${Math.floor(i / 4) % 2 ? ' alt' : ''}`, 'aria-label': `${row.label}, pas ${at + 1}` });
    cell.dataset.s = at;
    paintCell(cell, v);
    return cell;
  }));
  const line = h('div', { className: `bx-row${audible(row) ? '' : ' muted'}${beatUi.sel === row.uid ? ' sel' : ''}` }, head, cells);
  line.dataset.row = row.uid;
  return line;
}
function rowSettings(row) {
  return h('div', { className: 'bx-settings' },
    h('strong', {}, row.label),
    bxSlider('Volume', row.vol, 0, 1.2, 0.01, percent, (v) => (row.vol = v), 0.8),
    bxSlider('Panoramique', row.pan, -1, 1, 0.05, sides, (v) => (row.pan = v), 0),
    bxSlider('Hauteur', row.tune, -12, 12, 1, semitones, (v) => (row.tune = v), 0),
    bxSlider('Réverbération', row.verb, 0, 0.8, 0.01, percent, (v) => (row.verb = v), 0),
    row.role === '808' ? h('label', { className: 'check' }, h('input', { type: 'checkbox', checked: row.follow, onchange: (e) => bxEdit(() => (row.follow = e.target.checked)) }), 'Accordée à la lead') : null,
    row.id && ROLES[row.role].synth ? bxButton('Son intégré', 'Revenir au son intégré', () => bxEdit(() => Object.assign(row, { id: null, name: '', root: null }))) : null,
    bxButton('Retirer la piste', 'Retirer la piste', () => bxEdit(() => { beat.rows = beat.rows.filter((r) => r !== row); beatUi.sel = null; })));
}
function renderDrums() {
  beatUi.page = clamp(beatUi.page, 0, beat.bars - 1);
  const pages = $('#beat-pages');
  pages.hidden = beat.bars === 1;
  pages.replaceChildren(h('span', {}, 'Mesure affichée'),
    ...Array.from({ length: beat.bars }, (_, i) => bxButton(String(i + 1), `Mesure ${i + 1}`, () => { beatUi.page = i; beatUi.follow = false; renderDrums(); }, beatUi.page === i)),
    h('label', { className: 'check' }, h('input', { type: 'checkbox', checked: beatUi.follow, onchange: (e) => (beatUi.follow = e.target.checked) }), 'Suivre la lecture'),
    bxButton('Recopier partout', 'Recopier la mesure affichée dans toutes les autres', () => bxEdit(() => {
      const from = beatUi.page * BAR;
      for (const row of beat.rows) { const bar = row.steps.slice(from, from + BAR); row.steps = row.steps.map((_, i) => bar[i % BAR]); }
      beat.variant = -1;
    })));
  const ruler = h('div', { className: 'bx-row bx-ruler' }, h('div', { className: 'bx-head' }), h('div', { className: 'bx-cells' }, Array.from({ length: BAR }, (_, i) => h('span', {}, i % 4 ? '·' : String(i / 4 + 1)))));
  $('#beat-grid').replaceChildren(ruler, ...beat.rows.map(drumRow));
  const row = chosenRow();
  $('#beat-row-settings').replaceChildren(...(row ? [rowSettings(row)] : []));
  markCells();
}
function chooseSound(row) {
  let chosen = null, timer = 0, latest = 0;
  const { cat } = ROLES[row.role];
  const query = h('input', { type: 'search', placeholder: 'Nom du son, du pack…' });
  const category = choice('category', [['', 'Toutes les catégories'], ...['kick', 'snare', 'clap', 'hat', 'cymbal', 'tom', 'perc', '808', 'bass', 'vocal', 'fx', 'drums'].map((c) => [c, ROLES[c]?.label || c[0].toUpperCase() + c.slice(1)])], cat);
  const pack = choice('pack', [['', 'Tous les packs']], '');
  guard(async () => {
    for (const p of await api('/api/packs')) if (p.samples) pack.add(new Option(p.name, p.id));
  })();
  const list = h('div', { className: 'picker' });
  const load = guard(async () => {
    const mine = ++latest;
    const params = new URLSearchParams({ family: 'audio', kind: 'oneshot', limit: 60, sort: 'name' });
    if (query.value) params.set('q', query.value);
    if (category.value) params.set('category', category.value);
    if (pack.value) params.set('pack', pack.value);
    const { items } = await api(`/api/samples?${params}`);
    if (mine !== latest) return;
    // Le pack et son dernier dossier : « Mon pack / Kicks ».
    const place = (s) => [...new Set([s.pack, s.folder?.split('/').pop()])].filter(Boolean).join(' / ');
    list.replaceChildren(...(items.length ? items.map((s) => h('button', {
      type: 'button', 'aria-pressed': 'false', title: place(s),
      onclick: (e) => {
        chosen = s;
        for (const b of list.children) b.setAttribute('aria-pressed', String(b === e.currentTarget));
        guard(() => previewSample(s))();
      },
    }, h('span', {}, s.name, h('em', {}, place(s))), h('small', {}, s.duration != null ? fmtDur(s.duration) : '')))
      : [h('p', { className: 'dim' }, 'Aucun son trouvé : essaie « Toutes les catégories » ou « Tous les packs »')]));
  });
  query.oninput = () => { clearTimeout(timer); timer = setTimeout(load, 250); };
  query.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); load(); } };
  category.onchange = pack.onchange = load;
  dialog(`Son de « ${row.label} »`, [field('Recherche', query), field('Catégorie', category), field('Pack', pack), list], () => { if (chosen) return assignRow(row, chosen); }, 'Utiliser ce son');
  load();
}

/* ---------- lead ---------- */
function drawLead(canvas) {
  const lead = beat.lead, buffer = lead && hits.get(lead.id);
  const width = canvas.clientWidth, height = canvas.clientHeight, ratio = window.devicePixelRatio || 1;
  if (!width) return;
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  const g = canvas.getContext('2d');
  g.scale(ratio, ratio);
  if (!buffer || !lead.steps) return;
  const data = buffer.getChannelData(0), used = Math.min(data.length, Math.round(lead.span * buffer.sampleRate));
  const cycle = cycleSteps(), turn = (width * lead.steps) / cycle, peaks = [];
  for (let x = 0; x < Math.ceil(turn); x++) {
    let top = 0;
    const a = Math.floor((x / turn) * used), b = Math.min(used, Math.floor(((x + 1) / turn) * used) + 1);
    for (let i = a; i < b; i += 4) top = Math.max(top, Math.abs(data[i]));
    peaks.push(top);
  }
  const max = Math.max(0.01, ...peaks), css = getComputedStyle(canvas);
  g.fillStyle = css.color;
  for (let x = 0; x < width; x++) {
    const h2 = Math.max(1, (peaks[Math.floor(x % turn)] / max) * (height - 6));
    g.globalAlpha = Math.floor(x / turn) ? 0.55 : 1;
    g.fillRect(x, (height - h2) / 2, 1, h2);
  }
  g.globalAlpha = 1;
  g.fillStyle = css.borderTopColor;
  for (let bar = 1; bar < cycle / BAR; bar++) g.fillRect(Math.round((bar * BAR * width) / cycle), 0, 1, height);
}
function renderFilters() {
  const f = beatUi.filters;
  const category = choice('lead-category', [['', 'Tous les instruments'], ...LEAD_CATS.map(([c]) => [c, c[0].toUpperCase() + c.slice(1)])], f.category);
  category.setAttribute('aria-label', 'Instrument de la lead');
  const keys = NOTES.flatMap((n) => [[`${n} min`, `${n} mineur`], [`${n} maj`, `${n} majeur`]]);
  const key = choice('lead-key', [['', 'Toutes les tonalités'], ...keys], f.key);
  key.setAttribute('aria-label', 'Tonalité de la lead');
  const near = h('input', { type: 'checkbox', checked: f.near });
  category.onchange = () => { f.category = category.value; renderPicker(); };
  key.onchange = () => { f.key = key.value; renderPicker(); };
  near.onchange = () => { f.near = near.checked; renderPicker(); };
  $('#beat-filters').replaceChildren(category, key, h('label', { className: 'check' }, near, 'Tempo proche du projet'));
}
function renderLead() {
  const lead = beat.lead, box = $('#beat-lead');
  $('#beat-remove-lead').disabled = !lead;
  $('#beat-choose-lead').setAttribute('aria-pressed', String(beatUi.picker));
  if (!lead) {
    box.replaceChildren(h('p', { className: 'bx-empty' }, 'Aucune lead pour l’instant. « Lead au hasard » ou « Choisir » : la boucle tourne sur toute la longueur, calée sur le tempo.'));
    return;
  }
  const own = loopBpmOf(lead), bad = broken.has(lead.id);
  const info = [lead.steps ? barsText(lead.steps) : 'lecture du fichier…', own ? `${fmtBpm(own)} BPM → ${fmtBpm(beatBpm())} BPM` : null, lead.key || null].filter(Boolean).join(' · ');
  const canvas = h('canvas', { className: 'bx-wave', 'aria-hidden': 'true' }), head = h('i', { className: 'bx-playhead', hidden: true });
  const length = (factor) => () => {
    const steps = lead.steps * factor;
    if (steps < 4 || steps > 512 || steps % 1) return toast('Longueur impossible pour cette boucle');
    bxEdit(() => (lead.steps = steps));
  };
  box.replaceChildren(
    h('div', { className: `bx-leadline${audible(lead) ? '' : ' muted'}` },
      h('div', { className: 'bx-leadname' }, h('strong', { className: bad ? 'bad' : '' }, lead.name), h('span', {}, bad ? 'Fichier illisible : choisis une autre boucle' : info)),
      bxButton('▶ Écouter', 'Écouter la boucle seule, au tempo du projet', () => previewSample({ id: lead.id, bpm: lead.bpm, kind: 'loop' })),
      bxButton('M', 'Couper la lead', () => bxEdit(() => (lead.mute = !lead.mute)), lead.mute),
      bxButton('S', 'Entendre seulement la lead', () => bxEdit(() => (lead.solo = !lead.solo)), lead.solo),
      bxButton(lead.lock ? '🔒' : '🔓', lead.lock ? 'Verrouillée : le hasard n’y touche pas' : 'Verrouiller contre le hasard', () => bxEdit(() => (lead.lock = !lead.lock)), lead.lock)),
    h('div', { className: 'bx-wavebox' }, canvas, head),
    h('div', { className: 'bx-settings' },
      bxSlider('Volume', lead.vol, 0, 1.2, 0.01, percent, (v) => (lead.vol = v), 0.8),
      bxSlider('Hauteur', lead.tune, -12, 12, 1, semitones, (v) => (lead.tune = v), 0),
      bxSlider('Réverbération', lead.verb, 0, 0.8, 0.01, percent, (v) => (lead.verb = v), 0.1),
      bxSlider('Écho', lead.delay, 0, 0.8, 0.01, percent, (v) => (lead.delay = v), 0),
      h('label', { className: 'check', title: 'Décoché : la hauteur monte ou descend avec le tempo, comme un vinyle' },
        h('input', { type: 'checkbox', checked: lead.keep, onchange: (e) => bxEdit(() => (lead.keep = e.target.checked)) }), 'Garder la hauteur d’origine'),
      h('span', { className: 'bx-length' }, 'La boucle sonne trop vite ou trop lente ?', bxButton('÷2', 'La compter sur deux fois moins de mesures', length(0.5)), bxButton('×2', 'La compter sur deux fois plus de mesures', length(2))),
      own && Math.abs(own - beatBpm()) > 0.5 ? bxButton(`Prendre son tempo (${fmtBpm(own)})`, 'Mettre le projet au tempo d’origine de la boucle', () => bxEdit(() => setTempo(Math.round(own * 100) / 100))) : null));
  drawLead(canvas);
  if (!hits.has(lead.id) && !bad) loadHit(lead.id).then(() => { if (beat.lead === lead && view === 'beat') { if (!lead.steps) { fitLead(lead, hits.get(lead.id)); saveBeat(); renderBeat(); } else drawLead(canvas); } })
    .catch(() => { broken.add(lead.id); if (beat.lead === lead) renderLead(); });
}
let pickerRun = 0, pickerTimer = 0;
function renderPicker() {
  const box = $('#beat-picker');
  box.hidden = !beatUi.picker;
  if (!beatUi.picker) return;
  if (!box.firstChild) {
    const query = h('input', { type: 'search', placeholder: 'Chercher une boucle : nom, pack, genre…', 'aria-label': 'Chercher une boucle', value: beatUi.search });
    query.oninput = () => { beatUi.search = query.value; clearTimeout(pickerTimer); pickerTimer = setTimeout(renderPicker, 250); };
    box.append(query, h('div', { className: 'picker' }));
  }
  const list = box.lastChild, run = ++pickerRun, f = beatUi.filters;
  guard(async () => {
    const params = new URLSearchParams({ family: 'audio', limit: 60, sort: 'name', ...leadQuery(f) });
    if (f.category) params.set('category', f.category);
    if (beatUi.search) params.set('q', beatUi.search);
    const found = await api(`/api/samples?${params}`);
    if (run !== pickerRun) return;
    // Sans catégorie choisie, les boucles de batterie ne sont pas des leads.
    const items = f.category || beatUi.search ? found.items : found.items.filter((s) => !['kick', 'snare', 'clap', 'hat', 'cymbal', 'tom', 'perc', 'drums', '808', 'fx'].includes(s.category));
    list.replaceChildren(...(items.length ? items.map((s) => h('button', {
      type: 'button', 'aria-pressed': String(beat.lead?.id === s.id),
      onclick: guard(async () => {
        await assignLead(s);
        // À l'arrêt on l'entend tout de suite ; en lecture elle prend sa place dans le rythme.
        if (!beatOn) await previewSample(s);
      }),
    }, h('span', {}, s.name, h('em', {}, [s.pack, s.category].filter(Boolean).join(' · '))), h('small', {}, [s.bpm && `${fmtBpm(s.bpm)} BPM`, s.key, s.duration != null && fmtDur(s.duration)].filter(Boolean).join(' · '))))
      : [h('p', { className: 'dim' }, 'Aucune boucle avec ces critères')]));
  })();
}

/* ---------- écran ---------- */
function renderTransport() {
  $('#beat-song').replaceChildren(...store.songs.map((s, i) => new Option(s.name, i)));
  $('#beat-song').value = store.current;
  if (document.activeElement !== $('#beat-tempo')) $('#beat-tempo').value = beatBpm();
  $('#beat-swing').value = beat.swing;
  $('#beat-swing').style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  $('#beat-undo').disabled = !beatPast.length;
  $('#beat-redo').disabled = !beatFuture.length;
  $('#beat-bars').replaceChildren(...BAR_CHOICES.map((b) => bxButton(String(b), plural(b, 'mesure'), () => bxEdit(() => resizeSong(beat, b)), beat.bars === b)));
}
function renderBeat() {
  if (!me) return;
  openStore();
  renderTransport();
  renderGenres();
  renderDrums();
  renderFilters();
  renderLead();
  renderPicker();
  showTransport();
}
function markCells() {
  const step = beatUi.playing < 0 ? -1 : beatUi.playing % drumSteps();
  for (const el of $('#beat-grid').querySelectorAll('.bx-cell.now')) el.classList.remove('now');
  if (step < 0) return;
  for (const el of $('#beat-grid').querySelectorAll(`.bx-cell[data-s="${step}"]`)) el.classList.add('now');
}
function markStep(n) {
  beatUi.playing = n;
  if (view !== 'beat' || !beat) return;
  const page = Math.floor((n % drumSteps()) / BAR);
  if (n >= 0 && beatUi.follow && page !== beatUi.page && !bxPaint) {
    beatUi.page = page;
    renderDrums();
  } else markCells();
  const head = $('#beat-lead .bx-playhead');
  if (head) {
    head.hidden = n < 0;
    head.style.left = `${(n / cycleSteps()) * 100}%`;
  }
}
function setBpm(value) {
  setTempo(clamp(Math.round(value * 100) / 100 || beatBpm(), 40, 300));
  $('#beat-tempo').value = beatBpm();
  saveBeat();
  renderLead();
}
function randomDrums(sounds, pattern) {
  return async () => {
    beatMark();
    if (pattern) {
      randomPattern(beat);
      saveBeat();
      renderBeat();
    }
    if (sounds) await randomKit(false);
  };
}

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
  (data) => bxEdit(() => (beat.name = data.get('name').trim() || beat.name)), 'Renommer');
$('#beat-delete').onclick = () => {
  if (!confirm(`Supprimer le rythme « ${beat.name} » ?`)) return;
  store.songs.splice(store.current, 1);
  if (!store.songs.length) store.songs.push(freshSong());
  openSong(Math.min(store.current, store.songs.length - 1));
};
$('#beat-undo').onclick = () => beatUndo();
$('#beat-redo').onclick = () => beatRedo();
$('#beat-play').onclick = guard(toggleBeat);
$('#beat-tempo').onchange = (e) => setBpm(Number(e.target.value));
$('#beat-tempo').addEventListener('wheel', (e) => { e.preventDefault(); setBpm(Math.round(beatBpm()) + (e.deltaY < 0 ? 1 : -1)); }, { passive: false });
$('#beat-slower').onclick = () => setBpm(Math.round(beatBpm()) - 1);
$('#beat-faster').onclick = () => setBpm(Math.round(beatBpm()) + 1);
$('#beat-tap').onclick = () => { tapTempo(); setBpm(beatBpm()); };
bpmInput.addEventListener('input', () => ($('#beat-tempo').value = bpmInput.value));
$('#beat-swing').oninput = (e) => {
  beat.swing = Number(e.target.value);
  e.target.style.setProperty('--fill', `${(beat.swing / 0.6) * 100}%`);
  saveBeat();
};
tweak($('#beat-swing'), 0, 0.6, 0.01, 0.02, 0);
exclusive($('#beat-random-drums'), randomDrums(true, true));
exclusive($('#beat-random-kit'), randomDrums(true, false));
exclusive($('#beat-random-pattern'), randomDrums(false, true));
exclusive($('#beat-random-lead'), () => randomLead(beatUi.filters));
$('#beat-choose-lead').onclick = () => { beatUi.picker = !beatUi.picker; renderLead(); renderPicker(); };
$('#beat-remove-lead').onclick = () => bxEdit(() => (beat.lead = null));
$('#beat-clear').onclick = () => bxEdit(() => {
  for (const row of beat.rows) if (!row.lock) row.steps = row.steps.map(() => 0);
  beat.variant = -1;
});
$('#beat-add').append(new Option('+ Ajouter une piste…', ''), ...Object.entries(ROLES).map(([role, { label }]) => new Option(label, role)));
$('#beat-add').onchange = (e) => {
  const role = e.target.value;
  e.target.value = '';
  if (!role) return;
  if (beat.rows.length >= MAX_ROWS) return toast('La boîte à rythmes est pleine : retire une piste');
  bxEdit(() => {
    const row = newRow(role, uniqueLabel(ROLES[role].label));
    beat.rows.push(row);
    beatUi.sel = row.uid;
  });
};
exclusive($('#beat-save'), saveLoop);
exclusive($('#beat-wav'), downloadLoop);
exclusive($('#beat-mid'), downloadMidi);
// La fenêtre Windows et le plugin refusent les adresses « blob: » : on y passe par la bibliothèque.
$('#beat-wav').hidden = $('#beat-mid').hidden = Boolean(window.LS_SHELL || window.LS_DESKTOP);
let waveWidth = 0;
new ResizeObserver(([entry]) => {
  const width = Math.round(entry.contentRect.width);
  if (!width || width === waveWidth) return;
  waveWidth = width;
  const canvas = $('#beat-lead canvas');
  if (canvas && view === 'beat') requestAnimationFrame(() => drawLead(canvas));
}).observe($('#beat-lead'));
// En phase de capture : sur cette page, ces touches pilotent le rythme et non le lecteur.
window.addEventListener('keydown', (e) => {
  if (view !== 'beat' || !me || $('#dialog').open || !$('#palette').hidden || e.altKey) return;
  const key = e.key.toLowerCase(), ctrl = e.ctrlKey || e.metaKey;
  if (e.target.closest?.('input:not([type=range]):not([type=checkbox]),textarea,select')) return;
  let run = null;
  if (ctrl) {
    if (key === 'z') run = e.shiftKey ? beatRedo : () => beatUndo();
    else if (key === 'y') run = beatRedo;
  } else if (key === ' ') run = guard(toggleBeat);
  else if (key === 'd') run = () => $('#beat-random-drums').click();
  else if (key === 'l') run = () => $('#beat-random-lead').click();
  // Les flèches ne lancent pas un fichier de la bibliothèque depuis cette page.
  else if (key.startsWith('arrow')) return e.stopImmediatePropagation();
  if (!run) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  run();
}, true);
