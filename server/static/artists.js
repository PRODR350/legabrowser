'use strict';
/* Artistes : les projets rangés par artiste, puis par état. Utilise les fonctions de `app.js`. */
const STATES = [['wip', 'En cours'], ['done', 'Terminés'], ['paused', 'En pause · archivés'], ['todo', 'À classer']];
const STATE_HINT = { manual: 'Choisi à la main', folder: 'Déduit du nom du dossier', '': 'Aucun dossier ne l’indique' };
const board = { list: [], shown: [], state: '', picked: new Set(), open: new Map(), no: 0 };
const collator = new Intl.Collator('fr', { sensitivity: 'base', numeric: true });
const fold = (s) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
const SORTS = {
  date: (a, b) => b.mtime - a.mtime || collator.compare(a.name, b.name),
  name: (a, b) => collator.compare(a.name, b.name) || b.mtime - a.mtime,
  bpm: (a, b) => (a.bpm ?? 1e9) - (b.bpm ?? 1e9) || collator.compare(a.name, b.name),
};

async function loadArtists() {
  const no = ++board.no;
  const { items: list } = await api('/api/projects');
  if (no !== board.no) return;
  board.list = list;
  renderArtists();
}

async function classify(ids, change) {
  for (let i = 0; i < ids.length; i += 500) await api('/api/projects', 'PUT', { ids: ids.slice(i, i + 500), ...change });
  await loadArtists();
}

function artistGroups(list) {
  const groups = new Map();
  for (const p of list) {
    const key = fold(p.artist);
    if (!groups.has(key)) groups.set(key, { key, spellings: new Map(), projects: [] });
    const g = groups.get(key);
    g.projects.push(p);
    // La graphie saisie à la main l'emporte, sinon la plus fréquente.
    g.spellings.set(p.artist, (g.spellings.get(p.artist) || 0) + (p.artist_src === 'manual' ? 10000 : 1));
  }
  for (const g of groups.values()) g.name = [...g.spellings].sort((a, b) => b[1] - a[1])[0][0] || 'Sans artiste';
  return [...groups.values()].sort((a, b) => !a.key - !b.key || collator.compare(a.name, b.name));
}

function renderArtists() {
  const q = fold($('#artist-q').value.trim());
  const found = board.list.filter((p) => !q || fold(`${p.artist || 'Sans artiste'} ${p.name} ${p.pack}`).includes(q));
  board.shown = board.state ? found.filter((p) => p.state === board.state) : found;
  // Une action groupée ne doit jamais toucher un projet qui n'est plus affiché.
  const visible = new Set(board.shown.map((p) => p.id));
  for (const id of board.picked) if (!visible.has(id)) board.picked.delete(id);

  $('#artist-states').replaceChildren(...[['', 'Tous'], ...STATES].map(([value, label]) => h('button', {
    type: 'button', className: board.state === value ? 'active' : '', 'data-state': value,
    onclick: () => { board.state = value; renderArtists(); },
  }, label, h('small', {}, String(value ? found.filter((p) => p.state === value).length : found.length)))));

  const groups = artistGroups(board.shown);
  const named = groups.filter((g) => g.key).length;
  $('#artist-count').textContent = `${named} artiste${named > 1 ? 's' : ''} · ${board.shown.length} projet${board.shown.length > 1 ? 's' : ''}`;
  $('#artist-names').replaceChildren(...artistGroups(board.list).filter((g) => g.key).map((g) => new Option(g.name)));
  $('#artists').replaceChildren(...groups.map((g) => artistCard(g, Boolean(q) || groups.length <= 6)));
  if (!groups.length) {
    $('#artists').append(h('div', { className: 'empty' }, board.list.length ? 'Aucun projet ne correspond.' : 'Aucun projet dans la bibliothèque.'));
  }
  showPicked();
}

function artistCard(g, openByDefault) {
  const open = openByDefault || Boolean(board.open.get(g.key));
  const body = h('div', { className: 'artist-body' });
  const fill = () => {
    if (body.childElementCount) return;
    for (const [state, label] of STATES) {
      const list = g.projects.filter((p) => p.state === state).sort(SORTS[$('#artist-sort').value]);
      if (!list.length) continue;
      const all = h('input', { type: 'checkbox', title: 'Tout sélectionner', 'data-ids': list.map((p) => p.id).join(','),
        onchange: (e) => { for (const p of list) pickProject(p.id, e.target.checked); showPicked(); } });
      body.append(h('div', { className: `state-head s-${state}` }, all, h('span', {}, label), h('small', {}, String(list.length))),
        ...list.map(projectRow));
    }
    showPicked();
  };
  const card = h('details', { className: 'artist', open, ontoggle: (e) => { if (e.target.open) fill(); } },
    h('summary', { onclick: () => board.open.set(g.key, !card.open) },
      h('span', { className: `avatar${g.key ? '' : ' unknown'}`, style: `--hue:${hash(g.name) % 360}` }, g.key ? g.name.slice(0, 1).toUpperCase() : '?'),
      h('b', {}, g.name),
      h('span', { className: 'tally' }, STATES.map(([state, label]) => {
        const n = g.projects.filter((p) => p.state === state).length;
        const word = state === 'done' && n < 2 ? 'terminé' : label.split(' · ')[0].toLowerCase();
        return n > 0 && h('span', { className: `pill s-${state}` }, `${n} ${word}`);
      })),
      g.key && h('button', { type: 'button', className: 'mini', title: 'Renommer l’artiste', onclick: (e) => { e.preventDefault(); renameArtist(g); } }, ic('edit'))),
    body);
  if (open) fill();
  return card;
}

function projectRow(p) {
  const state = h('select', { className: `state s-${p.state}`, title: STATE_HINT[p.state_src], onchange: guard((e) => classify([p.id], { state: e.target.value })) },
    STATES.map(([v, l]) => new Option(l, v)), p.state_src === 'manual' && new Option('Automatique', ''));
  state.value = p.state;
  const plugins = p.plugins.length;
  const el = h('div', { className: 'project', draggable: true, title: p.rel_path, 'data-id': p.id, ondblclick: (e) => { if (!e.target.closest('button,a,input,select')) guard(details)(p); } },
    h('input', { type: 'checkbox', className: 'pick', title: 'Sélectionner', onchange: (e) => { pickProject(p.id, e.target.checked); showPicked(); } }),
    h('div', { style: 'min-width:0' },
      h('div', { className: 'title' }, p.name),
      h('div', { className: 'sub' }, [p.pack, p.ext.toUpperCase(), plugins && `${plugins} plugin${plugins > 1 ? 's' : ''}`].filter(Boolean).join(' · '))),
    h('div', { className: 'bpm' }, p.bpm ? `${fmtBpm(p.bpm)} BPM` : h('span', { className: 'none' }, '—')),
    h('div', { className: 'date dim' }, new Date(p.mtime * 1000).toLocaleDateString('fr-FR')),
    state,
    h('div', { className: 'actions' },
      h('button', { type: 'button', title: 'Détails', onclick: guard(() => details(p)) }, ic('project')),
      h('button', { type: 'button', title: 'Artiste et état', onclick: () => classifyDialog(p) }, ic('edit')),
      native
        ? h('button', { type: 'button', title: 'Sauvegarder dans le dossier FL', onclick: guard(() => sendNative('save', pickedWith(p))) }, ic('save'))
        : h('a', { title: 'Télécharger', href: `/api/samples/${p.id}/download`, download: p.filename }, ic('download'))));
  draggableFile(el, p, () => pickedWith(p));
  return el;
}

const pickedWith = (p) => (board.picked.has(p.id) && board.picked.size > 1 ? board.shown.filter((x) => board.picked.has(x.id)) : [p]);

function pickProject(id, on) {
  if (on) board.picked.add(id);
  else board.picked.delete(id);
}

function showPicked() {
  for (const el of $$('#artists .project')) {
    const on = board.picked.has(Number(el.dataset.id));
    el.classList.toggle('selected', on);
    el.querySelector('.pick').checked = on;
  }
  for (const box of $$('#artists .state-head input')) {
    const ids = box.dataset.ids.split(',').map(Number), n = ids.filter((id) => board.picked.has(id)).length;
    box.checked = n === ids.length;
    box.indeterminate = n > 0 && n < ids.length;
  }
  const n = board.picked.size;
  $('#artist-bulk').hidden = !n;
  $('#bulk-count').textContent = `${n} projet${n > 1 ? 's' : ''}`;
}

const artistInput = (name, value) => input(name, value, { list: 'artist-names', maxLength: 80, placeholder: 'Vide : détection automatique', autocomplete: 'off' });

function classifyDialog(p) {
  const artist = p.artist_src === 'manual' ? p.artist : '';
  const state = p.state_src === 'manual' ? p.state : '';
  dialog(p.name, [
    field(p.artist && !artist ? `Artiste (détecté : ${p.artist})` : 'Artiste', artistInput('artist', artist)),
    field('État', choice('state', [['', 'Automatique (selon le dossier)'], ...STATES], state)),
  ], async (d) => {
    const change = {};
    if (d.get('artist') !== artist) change.artist = d.get('artist');
    if (d.get('state') !== state) change.state = d.get('state');
    if (Object.keys(change).length) await classify([p.id], change);
  });
}

function renameArtist(g) {
  // Tous ses projets, y compris ceux que le filtre masque.
  const ids = board.list.filter((p) => fold(p.artist) === g.key).map((p) => p.id);
  dialog(`Renommer « ${g.name} » (${ids.length} projet${ids.length > 1 ? 's' : ''})`, [field('Artiste', artistInput('artist', g.name))],
    (d) => classify(ids, { artist: d.get('artist') }));
}

$('#bulk-state').append(new Option('Changer l’état…', '-'), ...STATES.map(([v, l]) => new Option(l, v)), new Option('Automatique', ''));
$('#bulk-state').onchange = guard(async (e) => {
  const state = e.target.value;
  e.target.value = '-';
  if (state !== '-') await classify([...board.picked], { state });
});
const assignPicked = guard(async () => {
  const artist = $('#bulk-artist').value.trim();
  if (!artist) return toast('Écris le nom de l’artiste');
  await classify([...board.picked], { artist });
  $('#bulk-artist').value = '';
});
$('#bulk-assign').onclick = assignPicked;
$('#bulk-artist').onkeydown = (e) => { if (e.key === 'Enter') assignPicked(); };
$('#bulk-clear').onclick = () => { board.picked.clear(); showPicked(); };
$('#artist-q').oninput = () => renderArtists();
$('#artist-sort').onchange = () => renderArtists();
