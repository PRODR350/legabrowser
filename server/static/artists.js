'use strict';
/* Artistes : les projets rangés par artiste, puis par état. Utilise les fonctions de `app.js`. */
const STATES = [['wip', 'En cours'], ['done', 'Terminés'], ['paused', 'En pause · archivés'], ['todo', 'À classer']];
const STATE_HINT = { manual: 'Choisi à la main', folder: 'Déduit du nom du dossier', '': 'Aucun dossier ne l’indique' };
const board = { list: [], accounts: [], shown: [], state: '', picked: new Set(), open: new Map(), no: 0 };
const collator = new Intl.Collator('fr', { sensitivity: 'base', numeric: true });
const fold = (s) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
const SORTS = {
  date: (a, b) => b.mtime - a.mtime || collator.compare(a.name, b.name),
  name: (a, b) => collator.compare(a.name, b.name) || b.mtime - a.mtime,
  bpm: (a, b) => (a.bpm ?? 1e9) - (b.bpm ?? 1e9) || collator.compare(a.name, b.name),
};

async function loadArtists() {
  const no = ++board.no;
  const { items: list, artists } = await api('/api/projects');
  if (no !== board.no) return;
  board.list = list;
  board.accounts = artists;
  fillArtistChoices();
  renderArtists();
}

async function classify(ids, change) {
  for (let i = 0; i < ids.length; i += 500) await api('/api/projects', 'PUT', { ids: ids.slice(i, i + 500), ...change });
  await loadArtists();
}

// Un artiste est un compte du serveur ; les projets qu'aucun compte ne revendique restent à part.
function artistGroups(list, accounts) {
  const groups = new Map(accounts.map((name) => [name, { key: name, name, projects: [] }]));
  for (const p of list) {
    if (!groups.has(p.artist)) groups.set(p.artist, { key: p.artist, name: p.artist || 'Sans artiste', projects: [] });
    groups.get(p.artist).projects.push(p);
  }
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

  // Un filtre d'état ne montre que les comptes qui ont un projet dans cet état.
  const groups = artistGroups(board.shown, board.state ? [] : board.accounts.filter((a) => !q || fold(a).includes(q)));
  const named = groups.filter((g) => g.key).length;
  $('#artist-count').textContent = `${named} artiste${named > 1 ? 's' : ''} · ${board.shown.length} projet${board.shown.length > 1 ? 's' : ''}`;
  $('#artists').replaceChildren(...groups.map((g) => artistCard(g, Boolean(q) || groups.length <= 6)));
  if (!groups.length) {
    $('#artists').append(h('div', { className: 'empty' }, 'Aucun projet ne correspond.'));
  }
  showPicked();
}

function artistCard(g, openByDefault) {
  const open = openByDefault || Boolean(board.open.get(g.key));
  const body = h('div', { className: 'artist-body' });
  const fill = () => {
    if (body.childElementCount) return;
    if (!g.projects.length) body.append(h('p', { className: 'dim no-project' }, 'Aucun projet attribué.'));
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
        return n > 0 && h('span', { className: `state-pill s-${state}` }, `${n} ${word}`);
      }))),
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

const accountOptions = () => board.accounts.map((a) => [a, a]);
function fillArtistChoices() {
  $('#bulk-artist').replaceChildren(new Option('Attribuer à…', '-'), ...accountOptions().map(([v, l]) => new Option(l, v)), new Option('Automatique', ''));
}

function classifyDialog(p) {
  const artist = p.artist_src === 'manual' ? p.artist : '';
  const state = p.state_src === 'manual' ? p.state : '';
  const auto = p.artist && !artist ? `Automatique (${p.artist})` : 'Automatique';
  dialog(p.name, [
    field('Artiste (compte du serveur)', choice('artist', [['', auto], ...accountOptions()], artist)),
    field('État', choice('state', [['', 'Automatique (selon le dossier)'], ...STATES], state)),
  ], async (d) => {
    const change = {};
    if (d.get('artist') !== artist) change.artist = d.get('artist');
    if (d.get('state') !== state) change.state = d.get('state');
    if (Object.keys(change).length) await classify([p.id], change);
  });
}

$('#bulk-state').append(new Option('Changer l’état…', '-'), ...STATES.map(([v, l]) => new Option(l, v)), new Option('Automatique', ''));
$('#bulk-state').onchange = guard(async (e) => {
  const state = e.target.value;
  e.target.value = '-';
  if (state !== '-') await classify([...board.picked], { state });
});
$('#bulk-artist').onchange = guard(async (e) => {
  const artist = e.target.value;
  e.target.value = '-';
  if (artist !== '-') await classify([...board.picked], { artist });
});
$('#bulk-clear').onclick = () => { board.picked.clear(); showPicked(); };
$('#artist-q').oninput = () => renderArtists();
$('#artist-sort').onchange = () => renderArtists();
