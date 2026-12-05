'use strict';
/* Artistes : on choisit un artiste, ses projets sont rangés par pack. Utilise les fonctions de `app.js`. */
const STATES = [['wip', 'En cours'], ['done', 'Terminés'], ['paused', 'En pause · archivés'], ['todo', 'À classer']];
const STATE_HINT = { manual: 'Choisi à la main', folder: 'Déduit du nom du dossier', '': 'Aucun dossier ne l’indique' };
const board = { list: [], accounts: [], shown: [], state: '', artist: null, picked: new Set(), open: new Map(), no: 0 };
const collator = new Intl.Collator('fr', { sensitivity: 'base', numeric: true });
const fold = (s) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
const SORTS = {
  date: (a, b) => b.mtime - a.mtime || collator.compare(a.name, b.name),
  name: (a, b) => collator.compare(a.name, b.name) || b.mtime - a.mtime,
  bpm: (a, b) => (a.bpm ?? 1e9) - (b.bpm ?? 1e9) || collator.compare(a.name, b.name),
};

async function loadArtists() {
  const no = ++board.no;
  const [{ items: list, artists }] = await Promise.all([api('/api/projects'), loadAvatars().catch(() => {})]);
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

// Photos de profil, choisies par chaque compte dans ses réglages : pseudo → adresse de l'image.
let photos = {};
const photoOf = (name) => (Object.hasOwn(photos, name) ? photos[name] : '');
const avatar = (name) => h('span', { className: `avatar${name ? '' : ' unknown'}`, style: `--hue:${hash(name) % 360}` },
  photoOf(name) ? h('img', { src: photoOf(name), alt: '' }) : name ? name.slice(0, 1).toUpperCase() : '?');
const day = (time) => new Date(time * 1000).toLocaleDateString('fr-FR');

// Un artiste est un compte du serveur ; les projets qu'aucun compte ne revendique restent à part.
function artistChips(found) {
  const listed = board.state ? found.filter((p) => p.state === board.state) : found;
  const names = [...new Set([...board.accounts, ...board.list.map((p) => p.artist).filter(Boolean)])].sort(collator.compare);
  if (board.list.some((p) => !p.artist)) names.push('');
  return [null, ...names].map((name) => {
    const n = name === null ? listed.length : listed.filter((p) => p.artist === name).length;
    return h('button', {
      type: 'button', className: `person${name === null ? ' all' : ''}${board.artist === name ? ' active' : ''}${n ? '' : ' void'}`,
      'aria-pressed': String(board.artist === name), onclick: () => { board.artist = name; renderArtists(); },
    }, name !== null && avatar(name), h('span', {}, name === null ? 'Tous les artistes' : name || 'Sans artiste'), h('small', {}, String(n)));
  });
}

// Par date, les packs suivent leur projet le plus récent ; sinon ils vont par ordre alphabétique.
function packGroups(list) {
  const sort = $('#artist-sort').value;
  const groups = new Map();
  for (const p of [...list].sort(SORTS[sort])) {
    if (!groups.has(p.pack_id)) groups.set(p.pack_id, { id: p.pack_id, name: p.pack, projects: [] });
    groups.get(p.pack_id).projects.push(p);
  }
  const out = [...groups.values()];
  return sort === 'date' ? out : out.sort((a, b) => collator.compare(a.name, b.name));
}

function renderArtists() {
  const q = fold($('#artist-q').value.trim());
  const found = board.list.filter((p) => !q || fold(`${p.artist || 'Sans artiste'} ${p.name} ${p.pack}`).includes(q));
  const theirs = found.filter((p) => board.artist === null || p.artist === board.artist);
  board.shown = board.state ? theirs.filter((p) => p.state === board.state) : theirs;
  // Une action groupée ne doit jamais toucher un projet qui n'est plus affiché.
  const visible = new Set(board.shown.map((p) => p.id));
  for (const id of board.picked) if (!visible.has(id)) board.picked.delete(id);

  $('#artist-people').replaceChildren(...artistChips(found));
  $('#artist-states').replaceChildren(...[['', 'Tous'], ...STATES].map(([value, label]) => h('button', {
    type: 'button', className: board.state === value ? 'active' : '', 'data-state': value,
    onclick: () => { board.state = value; renderArtists(); },
  }, label, h('small', {}, String(value ? theirs.filter((p) => p.state === value).length : theirs.length)))));

  const groups = packGroups(board.shown);
  $('#artist-count').textContent = `${plural(board.shown.length, 'projet')} · ${plural(groups.length, 'pack')}`;
  $('#artists').replaceChildren(...groups.map((g) => packBundle(g, Boolean(q) || groups.length <= 3)));
  if (!groups.length) {
    $('#artists').append(h('div', { className: 'empty' }, board.artist && !q && !board.state ? 'Aucun projet attribué.' : 'Aucun projet ne correspond.'));
  }
  showPicked();
}

function packBundle(g, openByDefault) {
  const open = board.open.get(g.id) ?? openByDefault;
  const body = h('div', { className: 'bundle-body' });
  const fill = () => {
    if (body.childElementCount) return;
    body.append(...g.projects.map(projectRow));
    showPicked();
  };
  const all = h('input', { type: 'checkbox', title: 'Tout sélectionner', 'data-ids': g.projects.map((p) => p.id).join(','),
    onchange: (e) => { for (const p of g.projects) pickProject(p.id, e.target.checked); showPicked(); } });
  const bundle = h('details', { className: 'bundle', open, ontoggle: (e) => { if (e.target.open) fill(); } },
    h('summary', { onclick: (e) => { if (e.target !== all) board.open.set(g.id, !bundle.open); } },
      all, thumb(g.id), h('b', { title: g.name }, g.name),
      h('span', { className: 'tally' }, STATES.filter(([state]) => state !== 'todo').map(([state, label]) => {
        const n = g.projects.filter((p) => p.state === state).length;
        const word = state === 'done' && n < 2 ? 'terminé' : label.split(' · ')[0].toLowerCase();
        return n > 0 && h('span', { className: `state-pill s-${state}` }, `${n} ${word}`);
      })),
      h('small', {}, plural(g.projects.length, 'projet')),
      h('span', { className: 'date', title: 'Dernier enregistrement' }, day(Math.max(...g.projects.map((p) => p.mtime))))),
    body);
  if (open) fill();
  return bundle;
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
      h('div', { className: 'sub' }, [board.artist === null && p.artist, p.ext.toUpperCase(), plugins && plural(plugins, 'plugin')].filter(Boolean).join(' · '))),
    h('div', { className: 'bpm' }, p.bpm ? `${fmtBpm(p.bpm)} BPM` : h('span', { className: 'none' }, '—')),
    h('div', { className: 'date dim' }, day(p.mtime)),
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
  for (const box of $$('#artists summary input')) {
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

async function loadAvatars() {
  photos = await api('/api/avatars');
  const mine = photoOf(me.username);
  $('#who').classList.toggle('pic', Boolean(mine));
  $('#who').style.setProperty('--photo', mine ? `url("${mine}")` : 'none');
  $('#avatar-preview').replaceChildren(avatar(me.username));
  $('#avatar-remove').hidden = !mine;
}

// Recadrée au carré et réduite ici : le serveur ne reçoit qu'une petite image.
async function squarePhoto(file) {
  const image = await createImageBitmap(file).catch(() => { throw new Error('Image illisible'); });
  const side = Math.min(image.width, image.height);
  const canvas = h('canvas', { width: 256, height: 256 });
  const draw = canvas.getContext('2d');
  draw.imageSmoothingQuality = 'high';
  draw.drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, 256, 256);
  image.close();
  return new Promise((done) => canvas.toBlob(done, 'image/webp', 0.9));
}

$('#avatar-file').onchange = guard(async (e) => {
  const [file] = e.target.files;
  e.target.value = '';
  if (!file) return;
  const r = await fetch('/api/auth/avatar', { method: 'PUT', body: await squarePhoto(file) });
  if (!r.ok) throw new Error((await r.json().catch(() => null))?.error || `Erreur ${r.status}`);
  await loadAvatars();
  toast('Photo de profil enregistrée');
});
$('#avatar-remove').onclick = guard(async () => {
  await api('/api/auth/avatar', 'DELETE');
  await loadAvatars();
});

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
