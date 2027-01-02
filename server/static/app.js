'use strict';
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const NOTES = ['C','C#','D','D#','E','F','F#','G','G#','A','A#','B'];
const PAGE = 60;
const native = Boolean(window.LS_DESKTOP && window.ipc);
const SEARCHING = ['explore', 'favorites', 'mine', 'recent'];

let me = null;
let service = {};          // personnalisation et limites choisies par l'administrateur
const can = (perm) => Boolean(me) && (me.is_admin || me.perms.includes(perm));
const canZip = () => false;
let view = 'explore';
let scope = {};            // folder / collection / favorite / owner : contexte choisi dans la barre latérale
let items = [], total = 0;
let selected = new Set(), cursor = -1, current = null;
let seed = 1, requestNo = 0;
// Réponses de recherche récentes : revenir sur une frappe ou un filtre ne redemande rien au serveur.
const answers = new Map();

function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k in el && k !== 'list') el[k] = v;
    else el.setAttribute(k, v);
  }
  el.append(...children.flat().filter((c) => c !== null && c !== undefined && c !== false));
  return el;
}

async function api(path, method = 'GET', body, signal) {
  if (method !== 'GET') answers.clear();
  const r = await fetch(path, {
    method,
    signal,
    headers: body ? { 'Content-Type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await r.json().catch(() => null);
  if (!r.ok) {
    if (r.status === 401 && me) showAuth();
    throw new Error((data && data.error) || `Erreur ${r.status}`);
  }
  return data;
}

function toast(message) {
  const t = $('#toast');
  t.textContent = message;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), 3500);
}
const guard = (fn) => async (...a) => { try { await fn(...a); } catch (e) { toast(e.message); } };

/* ---------- comptes ---------- */
async function showAuth() {
  me = null;
  $('#upload-options').elements.projects_of.value = '';
  $('#import-options').open = false;
  const info = await api('/api/auth/me');
  $('#app').hidden = true;
  $('#auth').hidden = false;
  service = info.service;
  applyService();
  $('#register-btn').hidden = !info.registration_open;
  $('#auth-hint').textContent = info.first_user
    ? 'Premier lancement : le compte créé sera administrateur.' : service.welcome;
  const fields = $('#auth-form').elements;
  fields.namedItem('invite').hidden = !['invite', 'approval'].includes(info.registration);
  fields.namedItem('password').placeholder = `Mot de passe (${service.password_min} caractères min.)`;
}

$('#auth-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const f = e.target;
  const mode = (e.submitter && e.submitter.dataset.mode) || 'login';
  try {
    const done = await api(`/api/auth/${mode}`, 'POST', { username: f.username.value, password: f.password.value, invite: f.invite.value });
    f.reset();
    $('#auth-error').textContent = '';
    if (done.pending) {
      $('#auth-hint').textContent = 'Compte créé : un administrateur doit le valider avant la première connexion.';
      return;
    }
    await start();
  } catch (err) { $('#auth-error').textContent = err.message; }
});

$('#logout').onclick = guard(async () => {
  await api('/api/auth/logout', 'POST');
  audio.pause();
  scoreDeck.pause();
  await showAuth();
});
if (native) {
  $('#quit-app').hidden = false;
  $('#quit-app').onclick = () => window.ipc.postMessage(JSON.stringify({ cmd: 'win:quit' }));
}

/* ---------- filtres et URL ---------- */
const controls = $$('[data-f]');
function filters() {
  const out = {};
  const q = $('#q').value.trim();
  if (q) out.q = q;
  for (const c of controls) {
    if (bpmMode === 'exact' && ['bpm_min', 'bpm_max'].includes(c.dataset.f)) continue;
    const v = c.type === 'checkbox' ? (c.checked ? '1' : '') : c.value;
    if (v) out[c.dataset.f] = v;
  }
  if (bpmMode === 'exact' && $('#bpm-exact').value) out.bpm_min = out.bpm_max = $('#bpm-exact').value;
  // Le nom reste un choix explicite quand l'ordre naturel de la vue est l'écoute récente.
  if (scope.recent && !out.sort) out.sort = 'name';
  return { ...out, ...scope };
}
function applyFilters(params) {
  $('#q').value = params.q || '';
  for (const c of controls) {
    const v = c.dataset.f === 'sort'
      ? (params.sort === 'name' ? '' : params.sort || (params.recent ? 'recent' : ''))
      : params[c.dataset.f] || '';
    if (c.type === 'checkbox') c.checked = v === '1';
    else {
      if (v && c.tagName === 'SELECT' && ![...c.options].some((o) => o.value === v)) c.add(new Option(v, v));
      c.value = v;
    }
  }
  const lo = params.bpm_min || '', hi = params.bpm_max || '';
  $('#bpm-exact').value = lo && hi && Number(lo) === Number(hi) ? lo : '';
  setBpmMode(lo || hi ? ($('#bpm-exact').value ? 'exact' : 'range') : 'exact');
  scope = {};
  for (const k of ['folder', 'collection', 'favorite', 'owner', 'recent']) if (params[k]) scope[k] = params[k];
}
const queryString = () => new URLSearchParams(filters()).toString();

let bpmMode = 'exact';
function setBpmMode(mode) {
  bpmMode = mode;
  $('#bpm-range').hidden = mode === 'exact';
  $('#bpm-exact-field').hidden = mode !== 'exact';
  $$('[data-bpm-mode]').forEach((b) => {
    const active = b.dataset.bpmMode === mode;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', String(active));
  });
}
$$('[data-bpm-mode]').forEach((b) => b.onclick = () => {
  const next = b.dataset.bpmMode;
  if (next === bpmMode) return;
  const lo = $('[data-f=bpm_min]'), hi = $('[data-f=bpm_max]'), exact = $('#bpm-exact');
  if (next === 'range') lo.value = hi.value = exact.value;
  else exact.value = lo.value && hi.value && Number(lo.value) === Number(hi.value) ? lo.value : '';
  setBpmMode(next);
  changed(0);
});
$('#bpm-exact').addEventListener('input', () => changed(200));
$('#bpm-clear').onclick = () => {
  $('#bpm-exact').value = $('[data-f=bpm_min]').value = $('[data-f=bpm_max]').value = '';
  $('[data-f=bpm_double]').checked = false;
  changed(0);
};
setBpmMode('exact');

let debounce;
function changed(delay = 60) {
  clearTimeout(debounce);
  // Une réponse lancée avec les anciens filtres ne doit jamais remplacer les nouveaux résultats.
  ++requestNo;
  asking?.abort();
  awaited = -1;
  syncDrops();
  renderTags();
  beginSearch();
  debounce = setTimeout(guard(() => search(false, true)), delay);
}
$('#q').addEventListener('input', () => {
  if (!SEARCHING.includes(view)) {
    applyFilters({ q: $('#q').value });
    showView('explore', true);
  } else changed();
});
for (const c of controls) c.addEventListener('input', () => {
  if (c.dataset.f === 'sort' && c.value === 'random') seed = 1 + Math.floor(Math.random() * 99999);
  changed(c.type === 'number' ? 200 : 0);
});
$('#reset').onclick = () => {
  applyFilters({ ...scope });
  showView(view, true);
};

const filtersBox = $('.filters');
const filterLabel = (c) => c.tagName === 'SELECT' ? c.selectedOptions[0].text
  : c.type === 'checkbox' ? c.parentElement.textContent.trim() : `${c.placeholder} : ${c.value}`;
const sortSelect = $('select[data-f=sort]'), dirSelect = $('select[data-f=dir]'), familyInput = $('input[data-f=family]');
// En-têtes de colonnes et onglets de type reflètent les mêmes champs que le panneau de filtres.
function syncColumns() {
  sortSelect.querySelector('[value="recent"]').hidden = !scope.recent;
  dirSelect.options[0].text = sortSelect.value === 'recent' ? 'Plus récents' : '↑ croissant';
  dirSelect.options[1].text = sortSelect.value === 'recent' ? 'Plus anciens' : '↓ décroissant';
  $$('[data-sort]').forEach((b) => {
    const on = b.dataset.sort === sortSelect.value;
    b.classList.toggle('asc', on && !dirSelect.value);
    b.classList.toggle('desc', on && Boolean(dirSelect.value));
  });
  $$('[data-family]').forEach((b) => b.classList.toggle('active', b.dataset.family === familyInput.value));
}
$$('[data-sort]').forEach((b) => (b.onclick = () => {
  dirSelect.value = sortSelect.value === b.dataset.sort && !dirSelect.value ? 'desc' : '';
  sortSelect.value = b.dataset.sort;
  syncColumns();
  sortSelect.dispatchEvent(new Event('input'));
}));
$$('[data-family]').forEach((b) => (b.onclick = () => {
  familyInput.value = b.dataset.family;
  syncColumns();
  familyInput.dispatchEvent(new Event('input'));
}));
function filterBy(name, value) {
  const c = $(`[data-f=${name}]`);
  if (![...c.options].some((o) => o.value === value)) c.add(new Option(value, value));
  c.value = value;
  c.dispatchEvent(new Event('input'));
}
function sameFilterValue(name, a, b) {
  return String(a) === String(b) || (['genre', 'tag', 'plugin'].includes(name) && String(a).toLowerCase() === String(b).toLowerCase());
}
function filterIsActive(name, value) {
  return sameFilterValue(name, $(`[data-f=${name}]`).value, value);
}
function toggleFilter(name, value) {
  filterBy(name, filterIsActive(name, value) ? '' : value);
}
const genreList = (v) => v.split(',').map((g) => g.trim()).filter(Boolean);
let facetTags = [];
function renderTags() {
  const chosen = $('select[data-f=tag]').value;
  // Le tag actif reste accessible, même lorsque les autres filtres ne donnent aucun résultat.
  const tags = chosen ? [{ value: chosen }, ...facetTags.filter(t => !sameFilterValue('tag', t.value, chosen))] : facetTags;
  $('#tagbar').replaceChildren(...tags.slice(0, 24).map(({ value }) => {
    const active = filterIsActive('tag', value);
    return h('button', {
      type: 'button', className: active ? 'active' : '', 'aria-pressed': String(active),
      title: active ? 'Retirer le filtre' : 'Filtrer par ce tag', onclick: () => toggleFilter('tag', value),
    }, value);
  }));
}
function setDrop(id, label, value) {
  $(`${id} summary`).textContent = value || label;
  $(id).classList.toggle('set', Boolean(value));
}
function syncDrops() {
  const v = (name) => $(`[data-f=${name}]`).value;
  setDrop('#drop-key', 'Tonalité', [v('key'), { maj: 'majeur', min: 'mineur' }[v('mode')]].filter(Boolean).join(' '));
  const { bpm_min: lo, bpm_max: hi } = filters();
  setDrop('#drop-bpm', 'BPM', (lo || hi) && `${lo && hi ? (Number(lo) === Number(hi) ? lo : `${lo}–${hi}`) : lo ? `≥ ${lo}` : `≤ ${hi}`} BPM`);
}
document.addEventListener('pointerdown', (e) => $$('.drop-filter[open]').forEach((d) => { if (!d.contains(e.target)) d.open = false; }));
$$('.drop-filter').forEach((d) => d.addEventListener('keydown', (e) => { if (e.key === 'Escape') { d.open = false; d.querySelector('summary').focus(); } }));
// Filtres du panneau replié : compteur sur le bouton, et pastilles retirables.
function syncFilterUi() {
  syncColumns();
  syncDrops();
  renderTags();
  const active = controls.filter((c) => filtersBox.contains(c) && (c.type === 'checkbox' ? c.checked : c.value));
  $('#filter-count').textContent = active.length || '';
  $('#active-filters').replaceChildren(...(filtersBox.hidden ? active.map((c) => h('button', {
    className: 'pill', title: 'Retirer ce filtre',
    onclick: () => { if (c.type === 'checkbox') c.checked = false; else c.value = ''; c.dispatchEvent(new Event('input')); },
  }, filterLabel(c), h('span', {}, '×'))) : []));
}
function showFilters(open) {
  filtersBox.hidden = !open;
  $('#toggle-filters').classList.toggle('on', open);
  localStorage.setItem('ls-filters', open ? '1' : '0');
  syncFilterUi();
}
$('#toggle-filters').onclick = () => showFilters(filtersBox.hidden);
$('#shuffle').onclick = () => { sortSelect.value = 'random'; syncColumns(); sortSelect.dispatchEvent(new Event('input')); };
showFilters(localStorage.getItem('ls-filters') === '1');
document.addEventListener('keydown', (e) => {
  if (!me || $('#dialog').open) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    if ($('#palette').hidden) openPalette(); else closePalette();
    return;
  }
  if (e.key !== '/' || e.target.closest('input,textarea,select')) return;
  e.preventDefault();
  if (view === 'packs') return $('#packs-q').select();
  if (!SEARCHING.includes(view)) showView('explore');
  $('#q').focus();
  $('#q').select();
});

/* ---------- palette de commandes ---------- */
let packList = [];
const PACK_BATCH = 36;
const packsPage = { all: [], rows: [], stamp: '', shown: PACK_BATCH, top: 0, loadedAt: 0, userId: null,
  layout: localStorage.getItem('packs-layout') === 'list' ? 'list' : 'grid', sort: localStorage.getItem('packs-sort') || 'name' };
const palette = { items: [], index: 0, no: 0, timer: 0 };
function openPalette() {
  $('#palette').hidden = false;
  $('#pal-q').value = '';
  renderPalette();
  $('#pal-q').focus();
}
function closePalette() { $('#palette').hidden = true; }
async function paletteResults(q) {
  const ql = q.trim().toLowerCase();
  const pages = [['home', 'Accueil'], ['explore', 'Explorer'], ['favorites', 'Favoris'], ['recent', 'Récents'], ['mine', 'Mes imports'], ['packs', 'Packs'], ['artists', 'Artistes'], ['beat', 'Boîte à rythmes'], ['wanted', 'Packs voulus'], ['import', 'Importer'], ['settings', 'Réglages'], ['admin', 'Administration']]
    .filter(([v]) => !$(`#nav [data-view=${v}]`).hidden)
    .map(([v, label]) => ({ group: 'Pages', label, svg: $(`#nav [data-view=${v}] svg`).outerHTML, run: () => showView(v) }));
  const packs = packList.map((p) => ({ group: 'Packs', label: p.name, hint: `${p.count} fichiers`, hue: hash(p.name) % 360,
    run: () => { applyFilters({ pack: String(p.id) }); showView('explore', true); } }));
  const cols = [...collectionNames].map(([id, name]) => ({ group: 'Collections', label: name, text: '★', run: () => openScope({ collection: id }) }));
  let out = [...pages, ...paletteActions(), ...packs, ...cols].filter((x) => !ql || x.label.toLowerCase().includes(ql));
  if (ql) {
    const data = await api(`/api/samples?${new URLSearchParams({ q, limit: 6 })}`);
    const samples = data.items.map((s) => ({ group: 'Fichiers', label: s.name, hue: artHue(s),
      hint: [s.family !== 'audio' && s.ext.toUpperCase(), s.plugins[0], s.key, s.bpm && `${fmtBpm(s.bpm)} BPM`, s.pack].filter(Boolean).join(' · '),
      run: async () => {
        applyFilters({ q: `"${s.name}"` });
        showView('explore', true);
        await search();
        const i = items.findIndex((x) => x.id === s.id);
        if (i >= 0) activate(i);
      } }));
    out = [{ group: 'Recherche', label: `Chercher « ${q.trim()} »`, hint: `${data.total} fichiers`, svg: $('.search svg').outerHTML,
      run: () => { applyFilters({ q: q.trim() }); showView('explore', true); } }, ...samples, ...out];
  }
  return out.slice(0, 40);
}
async function renderPalette() {
  const no = ++palette.no;
  const list = await paletteResults($('#pal-q').value).catch(() => []);
  if (no !== palette.no) return;
  palette.items = list;
  let group = '';
  $('#pal-list').replaceChildren(...list.flatMap((it, i) => {
    const icon = h('span', { className: it.hue != null ? 'pal-ico art-ico' : 'pal-ico', style: it.hue != null ? `--hue:${it.hue}` : '' }, it.text || '');
    if (it.svg) icon.innerHTML = it.svg;
    const head = it.group !== group ? h('div', { className: 'pal-group' }, (group = it.group)) : null;
    return [head, h('button', { className: 'pal-item', 'data-i': i, onclick: () => runPalette(i), onmousemove: () => markPalette(i) },
      icon, h('span', { className: 'pal-label' }, it.label), it.hint && h('small', {}, it.hint), h('kbd', {}, '↵'))].filter(Boolean);
  }));
  if (!list.length) $('#pal-list').append(h('div', { className: 'pal-empty' }, 'Aucun résultat'));
  markPalette(0);
}
function markPalette(i) {
  palette.index = i;
  $$('.pal-item').forEach((b) => b.classList.toggle('active', Number(b.dataset.i) === i));
}
function runPalette(i) {
  const it = palette.items[i];
  if (!it) return;
  closePalette();
  guard(it.run)();
}
$('#pal-q').addEventListener('input', () => { clearTimeout(palette.timer); palette.timer = setTimeout(renderPalette, 120); });
$('#pal-q').addEventListener('keydown', (e) => {
  const n = palette.items.length;
  if (e.key === 'Escape') closePalette();
  else if (e.key === 'Enter') runPalette(palette.index);
  else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && n) {
    markPalette((palette.index + (e.key === 'ArrowDown' ? 1 : n - 1)) % n);
    $('.pal-item.active').scrollIntoView({ block: 'nearest' });
  } else return;
  e.preventDefault();
});
$('#palette').addEventListener('mousedown', (e) => { if (e.target.id === 'palette') closePalette(); });

const FRESH = 30000;
let asking, awaited = 0, loadedQuery = '', offset = 0;
const loadedIds = new Set();
function beginSearch() {
  lastFacets = null;
  $('#count').textContent = 'Recherche…';
  $('#loaded-count').textContent = '';
  $('#results').classList.add('loading');
  $('#results').setAttribute('aria-busy', 'true');
  $('#more').hidden = true;
  $$('[data-family] small').forEach((el) => { el.textContent = ''; });
  $$('[data-f] option[data-label]').forEach((el) => { el.textContent = el.dataset.label; });
}
async function search(append = false, reuse = false) {
  const params = new URLSearchParams(filters());
  params.set('seed', seed);
  // La liste des récents reste stable pendant qu'on parcourt ses pages.
  if (params.has('recent')) params.set('ids', append ? new URLSearchParams(loadedQuery).get('ids') || '0' : recentIds().join(',') || '0');
  const key = params.toString();
  if (append && (awaited || key !== loadedQuery || $('#more').hidden || !SEARCHING.includes(view))) return;
  const hash = new URLSearchParams(filters());
  history.replaceState(null, '', hash.toString() ? `#${hash}` : location.pathname);
  const no = ++requestNo;
  if (!append) { awaited = no; beginSearch(); }
  asking?.abort();
  asking = new AbortController();
  params.set('limit', PAGE);
  params.set('offset', append ? offset : 0);
  if (!append) params.set('facets', '1');
  const query = `/api/samples?${params}`;
  const known = reuse && answers.get(query);
  let data = known && Date.now() - known.at < FRESH && structuredClone(known.data);
  if (!data) {
    if (!append) $('#results').classList.add('loading');
    try { data = await api(query, 'GET', undefined, asking.signal); }
    catch (e) {
      if (no !== requestNo) return;
      awaited = 0;
      $('#results').classList.remove('loading');
      $('#results').setAttribute('aria-busy', 'false');
      if (!append) {
        clearSampleRows(); items = []; selected.clear(); cursor = -1;
        total = offset = 0;
        loadedIds.clear();
        $('#count').textContent = 'Recherche impossible';
        $('#results').replaceChildren(h('div', { className: 'empty' }, 'La recherche a échoué. Modifie un filtre pour réessayer.'));
        syncPickAll();
      }
      throw e;
    }
    if (no !== requestNo) return;
    if (!append) {
      answers.delete(query);
      answers.set(query, { at: Date.now(), data: structuredClone(data) });
      if (answers.size > 8) answers.delete(answers.keys().next().value);
    }
  }
  $('#results').classList.remove('loading');
  $('#results').setAttribute('aria-busy', 'false');
  awaited = 0;
  if (SEARCHING.includes(view) && trail.list[trail.at]?.view === view) trail.list[trail.at].query = filters();
  total = data.total;
  if (!append) {
    const resetPosition = reuse || key !== loadedQuery;
    clearSampleRows();
    items = []; selected.clear(); cursor = -1;
    loadedIds.clear();
    offset = 0;
    loadedQuery = key;
    if (resetPosition) $('main').scrollTop = 0;
  }
  offset += data.items.length;
  for (const s of data.items) {
    if (loadedIds.has(s.id)) continue;
    loadedIds.add(s.id);
    items.push(s);
  }
  if (!items.length) $('#results').replaceChildren(h('div', { className: 'empty' }, params.has('recent') && !recentIds().length ? 'Rien écouté pour le moment.' : 'Aucun fichier ne correspond.'));
  else renderSampleRows();
  $('#count').textContent = `${total.toLocaleString('fr-FR')} fichier${total > 1 ? 's' : ''}`;
  $('#loaded-count').textContent = offset < total ? `${items.length.toLocaleString('fr-FR')} chargés` : '';
  $('#more').hidden = offset >= total || !data.items.length;
  if (!append && data.facets) renderFacets(data.facets);
  // Ré-observer redemande un avis : le bouton peut être resté à portée après l'ajout.
  nextPage.unobserve($('#more'));
  if (!$('#more').hidden) nextPage.observe($('#more'));
  crumbs();
  markScope();
  syncFilterUi();
  syncPickAll();
  updateSearchScope();
}
let following;
// Une seule page suivante à la fois, et jamais par-dessus une nouvelle recherche.
function loadMore() {
  if (awaited || $('#more').hidden || !SEARCHING.includes(view)) return Promise.resolve();
  if (!following) {
    const button = $('#more');
    button.disabled = true;
    button.textContent = 'Chargement…';
    following = search(true).finally(() => {
      following = null;
      button.disabled = false;
      button.textContent = 'Charger plus de fichiers';
    });
  }
  return following;
}
$('#more').onclick = guard(loadMore);
const nextPage = new IntersectionObserver((seen) => { if (seen.some((e) => e.isIntersecting)) guard(loadMore)(); },
  { root: $('main'), rootMargin: '0px 0px 600px' });

function crumbs() {
  const el = $('#crumbs');
  el.replaceChildren();
  if (!scope.folder) return;
  const parts = scope.folder.split('/');
  parts.forEach((p, i) => el.append(h('span', { className: 'sep' }, '›'),
    h('button', { className: 'crumb', onclick: () => openScope({ folder: parts.slice(0, i + 1).join('/') }) }, p)));
}

function openScope(next) {
  applyFilters(next);
  showView(next.favorite ? 'favorites' : next.owner ? 'mine' : 'explore', true);
}

const openPack = (id) => { applyFilters({ pack: String(id) }); showView('explore', true); };
$('#crumb-root').onclick = () => openScope({});

function updateSearchScope() {
  const pack = $('[data-f=pack]').value;
  const title = scope.collection ? collectionNames.get(scope.collection) || 'Collection'
    : scope.folder ? scope.folder.split('/').pop()
    : { favorites: 'Favoris', mine: 'Mes imports', recent: 'Récents' }[view]
      || (pack && packList.find(p => String(p.id) === pack)?.name) || 'Explorer';
  $('#view-title').textContent = title;
  const scoped = Boolean(Object.keys(scope).length || pack);
  $('#scope-hint').textContent = scope.recent ? 'Historique des 200 dernières écoutes sur cet appareil'
    : scoped ? `Recherche dans ${title}` : 'Recherche dans toute la bibliothèque';
  $('#search-global').hidden = !scoped;
  $('#q').placeholder = scoped ? `Rechercher dans ${title}…` : 'Rechercher dans la bibliothèque…';
}
$('#search-global').onclick = () => {
  const params = filters();
  for (const key of ['folder', 'collection', 'favorite', 'owner', 'recent', 'pack']) delete params[key];
  if (params.sort === 'recent' || params.sort === 'name') delete params.sort;
  applyFilters(params);
  showView('explore', true);
};

/* ---------- précédent / suivant ---------- */
const trail = { list: [], at: -1, replaying: false };
function remember() {
  const entry = { view, query: SEARCHING.includes(view) ? filters() : null };
  if (JSON.stringify(entry) !== JSON.stringify(trail.list[trail.at])) {
    trail.list.splice(trail.at + 1, Infinity, entry);
    trail.at = trail.list.length - 1;
  }
}
function syncTrail() {
  $('#back').disabled = trail.at <= 0;
  $('#forward').disabled = trail.at >= trail.list.length - 1;
}
function travel(d) {
  const entry = trail.list[trail.at + d];
  if (!entry) return;
  trail.at += d;
  trail.replaying = true;
  if (entry.query) applyFilters(entry.query);
  showView(entry.view, true);
  trail.replaying = false;
}
$('#back').onclick = () => travel(-1);
$('#forward').onclick = () => travel(1);
$('#brand').onclick = () => showView('home');
$$('[data-go]').forEach((b) => (b.onclick = () => showView(b.dataset.go)));
document.addEventListener('keydown', (e) => {
  if (!me || $('#dialog').open || !e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
  e.preventDefault();
  travel(e.key === 'ArrowLeft' ? -1 : 1);
});
document.addEventListener('mouseup', (e) => {
  if (!me || (e.button !== 3 && e.button !== 4)) return;
  e.preventDefault();
  travel(e.button === 3 ? -1 : 1);
});
// Fenêtre de bureau : secours si la webview ignore app-region sur la barre du haut.
$('#topbar').addEventListener('mousedown', (e) => {
  if (e.button !== 0 || !$('#ls-win') || e.target.closest('button,input,.search,.who')) return;
  e.preventDefault();
  window.ipc.postMessage(JSON.stringify({ cmd: e.detail > 1 ? 'win:max' : 'win:drag' }));
});

function showView(name, keepScope) {
  const page = $('#app>main'), leaving = view === 'packs';
  // Les packs retrouvent leur place au retour ; recliquer sur « Packs » remonte en haut.
  if (leaving) packsPage.top = name === 'packs' ? 0 : page.scrollTop;
  view = name;
  const searching = SEARCHING.includes(name);
  clearTimeout(debounce);
  if (searching && !keepScope) applyFilters({ favorites: {favorite:'1'}, mine: {owner:'me'}, recent: {recent:'1'} }[name] || {});
  if (!searching) { ++requestNo; asking?.abort(); awaited = 0; }
  $('#view-search').hidden = !searching;
  for (const v of ['home', 'packs', 'artists', 'beat', 'chords', 'wanted', 'import', 'settings', 'admin']) $(`#view-${v}`).hidden = name !== v;
  $$('#nav button').forEach((b) => b.classList.toggle('active', b.dataset.view === name));
  if (name === 'packs') page.scrollTop = packsPage.top;
  else if (leaving) page.scrollTop = 0;
  markScope();
  if (searching) { updateSearchScope(); syncColumns(); }
  if (!trail.replaying) remember();
  syncTrail();
  if (searching) guard(() => search())();
  // Sans filtre dans l'adresse, un rechargement revient à l'accueil.
  if (name === 'home') { history.replaceState(null, '', location.pathname); guard(loadHome)(); }
  if (name === 'packs') guard(() => loadPacks(false))();
  if (name === 'artists') guard(loadArtists)();
  if (name === 'wanted') guard(loadWanted)();
  if (name === 'beat') renderBeat();
  if (name === 'chords') renderChords();
  else cxPause();
  if (name === 'settings') guard(loadSettings)();
  if (name === 'admin') guard(loadAdmin)();
}
$$('#nav button').forEach((b) => (b.onclick = () => showView(b.dataset.view)));

/* ---------- liste ---------- */
const rootCss = getComputedStyle(document.documentElement);
const waveColors = ['--wave', '--wave-on', '--accent'].map((v) => rootCss.getPropertyValue(v).trim());
const dpr = () => window.devicePixelRatio || 1;
// Ajuste la définition du canevas à sa taille affichée (écrans haute densité).
function fitCanvas(canvas) {
  const w = Math.round(canvas.clientWidth * dpr()), hgt = Math.round(canvas.clientHeight * dpr());
  if (w && hgt && (canvas.width !== w || canvas.height !== hgt)) { canvas.width = w; canvas.height = hgt; }
}
const waveGeometry = new WeakMap();
function drawWave(canvas, peaks, progress = 0) {
  if (!canvas || !canvas.clientWidth || !canvas.clientHeight) return;
  fitCanvas(canvas);
  const g = canvas.getContext('2d');
  const { width: w, height: hgt } = canvas;
  g.clearRect(0, 0, w, hgt);
  if (!peaks.length) return;
  let geometry = waveGeometry.get(canvas);
  if (!geometry || geometry.peaks !== peaks || geometry.w !== w || geometry.hgt !== hgt) {
    const bars = Math.max(1, Math.min(peaks.length, Math.floor(w / (3 * dpr()))));
    const step = w / bars, bw = Math.max(1, step * 0.62);
    const path = new Path2D(), reflection = canvas.id ? new Path2D() : null;
    for (let i = 0; i < bars; i++) {
      const a = Math.floor((i * peaks.length) / bars), b = Math.max(a + 1, Math.floor(((i + 1) * peaks.length) / bars));
      let p = 0;
      for (let j = a; j < b; j++) p = Math.max(p, peaks[j]);
      const v = Math.max(bw, (p / 255) * hgt * 0.94);
      if (reflection) {
        const base = hgt * 0.68, up = Math.max(bw, (p / 255) * base * 0.96);
        path.roundRect(i * step, base - up, bw, up, bw / 2);
        reflection.roundRect(i * step, base + dpr(), bw, Math.max(bw, up * 0.42), bw / 2);
      } else path.roundRect(i * step, (hgt - v) / 2, bw, v, bw / 2);
    }
    geometry = { peaks, w, hgt, path, reflection };
    waveGeometry.set(canvas, geometry);
  }
  const paint = (color) => {
    g.fillStyle = color;
    g.fill(geometry.path);
    if (geometry.reflection) {
      g.globalAlpha = 0.28;
      g.fill(geometry.reflection);
      g.globalAlpha = 1;
    }
  };
  paint(waveColors[0]);
  if (progress > 0) {
    const played = g.createLinearGradient(0, 0, w, 0);
    played.addColorStop(0, waveColors[2]);
    played.addColorStop(1, waveColors[1]);
    g.save();
    g.beginPath();
    g.rect(0, 0, Math.min(1, progress) * w, hgt);
    g.clip();
    paint(played);
    g.restore();
  }
  if (progress > 0 && progress < 1 && canvas.id) {
    g.fillStyle = '#fff';
    g.fillRect(Math.round(progress * w) - dpr(), 0, 2 * dpr(), hgt);
  }
}
window.addEventListener('resize', () => drawPlayer());

const fmtDur = (d) => (d == null ? '…' : d < 60 ? `${d.toFixed(1)} s` : `${Math.floor(d / 60)}:${String(Math.floor(d % 60)).padStart(2, '0')}`);
// Teinte d'une tonalité : position sur la roue Camelot (1A..12B).
const hueOf = (c) => ((parseInt(c, 10) || 0) * 30 + 250) % 360;
const hash = (t) => [...t].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
// Teinte du dossier, légèrement décalée par sample pour garder une famille de couleurs sans uniformité.
const artHue = (s) => (hash(s.rel_path.split('/').slice(0, -1).join('/') || s.pack || '') + (hash(s.name) % 56)) % 360;
const fmtTime = (t) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, '0')}`;
const ICONS = {
  play: '<path d="M8 5.5v13l11-6.5z" fill="currentColor" stroke="none"/>',
  pause: '<path d="M8 6v12M16 6v12" stroke-width="3.5"/>',
  star: '<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
  save: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M12 10v6m-3-3 3 3 3-3"/>',
  download: '<path d="M12 4v11"/><path d="m7 10 5 5 5-5"/><path d="M5 20h14"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>',
  lock: '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  preset: '<path d="M6 4v16M12 4v16M18 4v16M3.5 15h5M9.5 8h5M15.5 13h5"/>',
  midi: '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>',
  project: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9h6M10 13h7M7 17h5"/>',
  archive: '<path d="M3 4h18v4H3z"/><path d="M5 8v12h14V8M10 12h4"/>',
  grid: '<path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z"/>',
  list: '<path d="M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>',
};
const FAMILIES = { audio: 'Sample', preset: 'Preset', midi: 'MIDI / partition', project: 'Projet', archive: 'Archive' };
function ic(name) {
  const t = document.createElement('template');
  t.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
  return t.content.firstChild;
}
const fmtBpm = (b) => (b == null ? '—' : String(Math.round(b * 10) / 10));

const coverRevision = new Map();
const coverImage = (pack, className, eager = false) => h('img', {
  className,
  alt: '', loading: eager ? 'eager' : 'lazy', decoding: 'async', fetchPriority: eager ? 'high' : 'low',
  draggable: false, onload: (e) => e.target.classList.add('loaded'), onerror: (e) => e.target.remove(),
  src: `/api/packs/${pack}/cover${coverRevision.has(pack) ? `?v=${coverRevision.get(pack)}` : ''}`,
});

// Les formes d'onde ne sont dessinées qu'à l'approche de l'écran.
const waveSight = new IntersectionObserver((seen) => {
  for (const { target, isIntersecting } of seen) {
    if (!isIntersecting) continue;
    waveSight.unobserve(target);
    drawWave(target, target.peaks, target.closest('.sample') === playingRow ? progress() : 0);
  }
}, { root: $('main'), rootMargin: '600px 0px' });

// Ne garder dans le DOM que les lignes proches de la fenêtre, même après des milliers de résultats.
const sampleRows = new Map();
const aboveRows = h('div', { className: 'sample-spacer', 'aria-hidden': 'true' });
const belowRows = h('div', { className: 'sample-spacer', 'aria-hidden': 'true' });
const sampleList = $('#results'), sampleViewport = $('main');
let rowFrame = 0, rowHeight = 60, playingRow = null;
function unmountSample(index, s) {
  const canvas = s.el?.querySelector('canvas');
  if (canvas) waveSight.unobserve(canvas);
  if (playingRow === s.el) playingRow = null;
  s.el?.remove();
  s.el = s.star = null;
  sampleRows.delete(index);
}
function clearSampleRows() {
  for (const [index, s] of sampleRows) unmountSample(index, s);
  sampleList.replaceChildren();
}
function renderSampleRows() {
  if (!SEARCHING.includes(view) || !items.length || $('#view-search').hidden) return;
  if (aboveRows.parentNode !== sampleList) sampleList.replaceChildren(aboveRows, belowRows);
  rowHeight = Number.parseFloat(getComputedStyle(sampleList).getPropertyValue('--sample-row-height')) || 60;
  const viewport = sampleViewport.getBoundingClientRect(), start = sampleList.getBoundingClientRect().top;
  const first = Math.max(0, Math.min(items.length, Math.floor((viewport.top - start) / rowHeight) - 8));
  const last = Math.max(first, Math.min(items.length, Math.ceil((viewport.bottom - start) / rowHeight) + 8));
  for (const [index, s] of sampleRows) if (index < first || index >= last) unmountSample(index, s);
  aboveRows.style.height = `${first * rowHeight}px`;
  belowRows.style.height = `${(items.length - last) * rowHeight}px`;
  let before = belowRows;
  for (let index = last - 1; index >= first; index--) {
    const s = items[index];
    if (!sampleRows.has(index)) {
      sampleRows.set(index, s);
      row(s, index);
    }
    if (s.el.nextSibling !== before) sampleList.insertBefore(s.el, before);
    before = s.el;
  }
}
function scheduleSampleRows() {
  if (!rowFrame) rowFrame = requestAnimationFrame(() => { rowFrame = 0; renderSampleRows(); });
}
sampleViewport.addEventListener('scroll', scheduleSampleRows, { passive: true });
function resizeSampleRows() {
  scheduleSampleRows();
  for (const s of sampleRows.values()) {
    const canvas = s.el.querySelector('canvas');
    if (canvas) { waveSight.unobserve(canvas); waveSight.observe(canvas); }
  }
}
new ResizeObserver(resizeSampleRows).observe(sampleViewport);
new MutationObserver(resizeSampleRows).observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
new MutationObserver(resizeSampleRows).observe(document.body, { attributes: true, attributeFilter: ['class'] });

function scrollToSample(index) {
  if (!SEARCHING.includes(view) || !items[index]) return;
  if (!items[index].el) {
    const top = sampleList.getBoundingClientRect().top - sampleViewport.getBoundingClientRect().top;
    sampleViewport.scrollTop += top + index * rowHeight - 80;
    renderSampleRows();
  }
  items[index].el?.scrollIntoView({ block: 'nearest' });
}

function row(s, index) {
  const sound = s.family === 'audio', playable = sound || isScore(s);
  const wave = sound ? h('canvas', { width: 300, height: 64 })
    : h('div', { className: 'file', title: s.info },
      h('b', {}, `.${s.ext}`), h('span', {}, s.info || (s.status === 2 ? 'illisible' : FAMILIES[s.family])));
  if (sound) {
    wave.peaks = s.peaks;
    waveSight.observe(wave);
  }
  const chip = (filter, value, label = value, kind = 'chip', title = '') => {
    const active = filterIsActive(filter, value);
    return h('button', {
      type: 'button', className: active ? `${kind} active` : kind, 'aria-pressed': String(active),
      title: active ? 'Retirer le filtre' : (title || `Filtrer par ${label}`),
      onclick: () => toggleFilter(filter, value),
    }, label);
  };
  const star = h('button', { title: 'Favori (F)', className: s.favorite ? 'on' : '', onclick: guard(() => toggleFavorite(s)) }, ic('star'));
  const el = h('div', { className: 'sample', draggable: native, title: s.rel_path, 'data-index': index },
    h('input', { type: 'checkbox', className: 'pick', title: 'Sélectionner', onclick: (e) => select(index, e.shiftKey ? e : { ctrlKey: true }) }),
    h('button', { type: 'button', className: 'art', style: `--hue:${hash(s.pack || s.name) % 360}`, title: `Ouvrir le pack ${s.pack}`, onclick: () => openPack(s.pack_id) },
      (s.pack || s.name).slice(0, 1).toUpperCase(), s.cover && coverImage(s.pack_id)),
    h('button', { type: 'button', className: 'go', title: playable ? 'Écouter' : 'Détails', onclick: () => (current?.id === s.id ? togglePlay() : activate(index)) }, ic(playable ? 'play' : s.family)),
    h('div', { style: 'min-width:0' },
      h('div', { className: 'title' }, s.name),
      h('div', { className: 'sub' },
        h('button', { type: 'button', className: 'link', onclick: () => openPack(s.pack_id) }, s.pack),
        s.owner && h('span', {}, `par ${s.owner}`),
        genreList(s.genre).slice(0, 2).map((g) => chip('genre', g, g, 'chip genre')),
        s.category && s.category !== 'autre' && chip('category', s.category),
        s.kind && chip('kind', s.kind, s.kind === 'loop' ? 'loop' : 'one-shot'),
        s.tags.slice(0, 3).map((t) => chip('tag', t)),
        h('span', {}, s.ext.toUpperCase()),
        s.status === 2 && h('span', {}, 'illisible'),
        s.copies > 1 && h('span', { className: 'chip', title: 'Le même son est rangé plusieurs fois ; chaque pack montre son exemplaire' }, `×${s.copies}`))),
    wave,
    h('div', { className: 'vst' }, s.plugins.length
      ? [chip('plugin', s.plugins[0], s.plugins[0], 'tag', s.plugins.join('\n')),
        s.plugins.length > 1 && h('small', { title: s.plugins.join('\n') }, `+${s.plugins.length - 1}`)]
      : h('span', { className: 'none' }, '—')),
    h('div', { className: 'dur dim' }, sound || s.duration != null ? fmtDur(s.duration) : h('span', { className: 'none' }, '—')),
    h('div', { className: 'key' }, s.key
      ? h('span', { className: 'badge', style: `--hue:${hueOf(s.camelot)}` }, s.key, s.camelot && h('small', {}, s.camelot))
      : h('span', { className: 'none' }, '—')),
    h('div', { className: 'bpm' }, s.bpm ? fmtBpm(s.bpm) : h('span', { className: 'none' }, '—')),
    h('div', { className: 'actions' },
      star,
      h('button', { title: 'Ajouter à une collection', onclick: guard(() => collectDialog(s)) }, ic('plus')),
      scope.collection && h('button', { title: 'Retirer de la collection', onclick: guard(async () => {
        await api(`/api/collections/${scope.collection}/samples/${s.id}`, 'DELETE');
        await search();
        await loadCollections();
      }) }, ic('minus')),
      s.editable && h('button', { title: 'Modifier les métadonnées', onclick: () => editSample(s) }, ic('edit'))));
  s.el = el;
  s.star = star;
  el.classList.toggle('selected', selected.has(s.id));
  el.querySelector('.pick').checked = selected.has(s.id);
  if (current?.id === s.id) {
    el.classList.add('playing'); playingRow = el;
    syncRowPlayback(!deck.paused);
  }
  el.addEventListener('click', (e) => { if (!e.target.closest('button,a,input')) select(index, e); });
  el.addEventListener('dblclick', (e) => { if (!e.target.closest('button,a,input')) activate(index); });
  // Le son commence à arriver dès que la souris s'arrête sur la ligne : le clic le trouve prêt.
  let hover;
  el.addEventListener('pointerenter', () => (hover = setTimeout(() => Sounds.warm(s), 120)));
  el.addEventListener('pointerleave', () => clearTimeout(hover));
  el.addEventListener('pointerdown', () => Sounds.warm(s));
  draggableFile(el, s, () => targets(s));
  return el;
}

function draggableFile(el, s, list) {
  if (!native) return;
  el.addEventListener('dragstart', (e) => {
    const files = list();
    files.forEach(noteRecent);
    e.preventDefault();
    guard(() => sendNative('drag', files))();
  });
}

const targets = (s) => (selected.has(s.id) && selected.size > 1 ? items.filter((x) => selected.has(x.id)) : [s]);

function select(index, e = {}) {
  const s = items[index];
  if (!s) return;
  if (e.shiftKey && cursor >= 0) {
    const [a, b] = [cursor, index].sort((x, y) => x - y);
    for (let i = a; i <= b; i++) selected.add(items[i].id);
  } else if (e.ctrlKey || e.metaKey) {
    if (selected.has(s.id)) selected.delete(s.id);
    else selected.add(s.id);
    cursor = index;
  } else {
    selected = new Set([s.id]);
    cursor = index;
  }
  markSelected();
}
function markSelected() {
  for (const x of sampleRows.values()) {
    const on = selected.has(x.id);
    x.el.classList.toggle('selected', on);
    x.el.querySelector('.pick').checked = on;
  }
  syncPickAll();
}
function syncPickAll() {
  const box = $('#pick-all');
  box.checked = items.length > 0 && selected.size === items.length;
  box.indeterminate = selected.size > 0 && selected.size < items.length;
}
$('#pick-all').onchange = (e) => {
  selected = new Set(e.target.checked ? items.map((x) => x.id) : []);
  markSelected();
};

async function toggleFavorite(s) {
  await api(`/api/samples/${s.id}/favorite`, s.favorite ? 'DELETE' : 'PUT');
  s.favorite = !s.favorite;
  s.star?.classList.toggle('on', s.favorite);
  if (scope.favorite && SEARCHING.includes(view)) await search();
}

/* ---------- application Windows ---------- */
let sharedFileDrag = window.LS_SHARED_FILE_DRAG === true || window.LS_PLUGIN === true ? true : null;

function showVersion(serverVersion) {
  const desktop = native && !window.LS_PLUGIN, version = window.LS_APP_VERSION;
  $('#desktop-version-row').hidden = !desktop;
  $('#desktop-version').textContent = version || 'Non communiquée';
  $('#server-version').textContent = serverVersion || 'Non communiquée';
  $('#app-version-description').textContent = desktop ? 'Application et serveur' : 'Serveur de la bibliothèque';
  $('#app-version-short').textContent = version || serverVersion || 'Version';
  $('#app-version-short').hidden = !(version || serverVersion);
  $('#check-update').hidden = window.LS_UPDATE_CHECK !== true;
  $('#update-automatic').hidden = window.LS_UPDATE_CHECK !== true;
  $('#update-automatic').textContent = window.LS_UPDATE_AUTOMATIC
    ? 'Vérification automatique au démarrage puis toutes les 6 heures. Les mises à jour sont téléchargées en arrière-plan.'
    : 'Les versions publiées peuvent être consultées manuellement depuis cette installation.';
}
function showUpdate(m) {
  const checking = m.state === 'checking';
  $('#check-update').disabled = checking;
  $('#check-update').classList.toggle('checking', checking);
  $('#install-update').hidden = m.state !== 'ready';
  const messages = {
    idle: 'Vérifie si une nouvelle version est disponible.',
    checking: 'Recherche de la dernière version…',
    current: 'Ton application est à jour.',
    ready: `La version ${m.version} est prête à être installée.`,
    published: `Dernière version publiée : ${m.version}.`,
    error: `Vérification impossible. ${m.message || 'Réessaie dans quelques instants.'}`,
  };
  $('#update-state').textContent = messages[m.state] || '';
  $('#update-state').classList.toggle('error', m.state === 'error');
  $('#app-version-short').classList.toggle('update-ready', m.state === 'ready');
}
$('#check-update').onclick = () => {
  if (!window.LS_UPDATE_CHECK) return;
  showUpdate({ state: 'checking' });
  window.ipc.postMessage(JSON.stringify({ cmd: 'win:check_update' }));
};
$('#install-update').onclick = () => window.ipc.postMessage(JSON.stringify({ cmd: 'win:update' }));
$('#release-link').onclick = (e) => {
  if (!native) return;
  e.preventDefault();
  const url = e.currentTarget.href;
  if (window.LS_OPEN_LINK) window.ipc.postMessage(JSON.stringify({ cmd: 'open_link', url }));
  else { copyText(url); toast('Lien des versions copié.'); }
};

function sendNative(cmd, list) {
  if (cmd === 'drag' && sharedFileDrag !== true) {
    if (sharedFileDrag === null) {
      window.ipc.postMessage(JSON.stringify({ cmd: 'config' }));
      return toast('Vérification de la version de LegaBrowser : réessaie le glisser-déposer.');
    }
    return toast('Mets à jour l’application LegaBrowser pour glisser les samples depuis le disque réseau.');
  }
  const files = list.slice(0, 100).map((s) => ({
    id: s.id, size: s.size, filename: s.filename,
    root: s.root, rel_path: s.rel_path, disk_rel_path: s.disk_rel_path, pack: s.pack,
  }));
  window.ipc.postMessage(JSON.stringify({ cmd, files }));
}
window.LS_native = (m) => {
  if (m.type === 'toast') toast(m.message);
  if (m.type === 'update') showUpdate(m);
  if (m.type === 'config') {
    // Les premières versions cloud annonçaient cette fonction dans le statut FL.
    sharedFileDrag = window.LS_SHARED_FILE_DRAG === true || window.LS_PLUGIN === true
      || m.fl_status === 'Mode cloud : aucune synchronisation locale';
    const previousLibrary = $('#local-library').textContent;
    if (!$('#library-path').value || $('#library-path').value === previousLibrary) {
      $('#library-path').value = m.library_dir || '';
    }
    $('#local-library').textContent = m.library_dir || 'non lié';
    $('#save-dir').textContent = m.save_dir;
    $('#server-url').textContent = m.server_url;
    if (!$('#cloud-share').value) {
      try { $('#cloud-share').value = `\\\\${new URL(m.server_url).hostname}\\Samples`; } catch { /* adresse à corriger */ }
    }
    $('#fl-state').textContent = m.fl_installed ? 'installé' : 'non installé';
    $('#fl-folder').textContent = m.fl_folder;
    $('#fl-status').textContent = m.fl_installed ? m.fl_status : '';
  }
  if (m.type === 'shell') showShell(m);
  if (m.type === 'library_picked') {
    $('#library-form').elements.namedItem('path').value = m.path;
    guard(() => setLibrary(m.path))();
  }
};
$$('[data-native]').forEach((b) => (b.onclick = () => window.ipc.postMessage(JSON.stringify({ cmd: b.dataset.native }))));
$('#use-library').onclick = () => window.ipc.postMessage(JSON.stringify({
  cmd: 'use_library', path: $('#library-path').value.trim(),
}));
$('#mount-drive').onclick = () => window.ipc.postMessage(JSON.stringify({
  cmd: 'mount_drive', path: $('#cloud-share').value.trim(), key: $('#cloud-letter').value,
}));

/* ---------- lecteur ---------- */
const audio = Sounds.player($('#audio'));
// Le lecteur pilote celui des samples ou, pour un MIDI, scoreDeck qui en imite l'interface.
let deck = audio;
let sweep = null;
const progress = () => (sweep?.preview ?? (deck.duration ? deck.currentTime / deck.duration : 0));
function drawPlayer() {
  if (!current) return;
  const canvas = $('#big-wave');
  if (deck === scoreDeck) return scoreDeck.draw(canvas);
  drawWave(canvas, current.peaks, progress());
  // Passage du son répété en boucle : [début, fin] en fraction de sa durée.
  const region = sweep?.loopRange || audio.region;
  if (!region) return;
  const g = canvas.getContext('2d');
  g.fillStyle = `${waveColors[2]}40`;
  g.fillRect(region[0] * canvas.width, 0, (region[1] - region[0]) * canvas.width, canvas.height);
}
function rate() {
  const midi = deck === scoreDeck, bpm = midi ? scoreDeck.bpm : current?.bpm;
  let r = 1;
  const target = Number($('#project-bpm').value);
  if ($('#sync').checked && current && bpm && target >= 40) {
    r = target / bpm;
    // L'audio se cale à l'octave la plus proche ; un MIDI se joue exactement au tempo demandé.
    while (!midi && r > Math.SQRT2) r /= 2;
    while (!midi && r < Math.SQRT1_2) r *= 2;
  }
  if (!midi) {
    audio.preservesPitch = true;
    audio.defaultPlaybackRate = r;
  }
  deck.playbackRate = r;
}
// Double-clic ou pochette : écoute pour l'audio et le MIDI, fiche détaillée pour le reste.
function activate(index) {
  const s = items[index];
  if (!s) return;
  if (s.family === 'audio' || isScore(s)) return play(index);
  if (!selected.has(s.id)) select(index);
  guard(() => details(s))();
}
async function playScore(s) {
  $('#instrument').replaceChildren();
  scoreDeck.loop = $('#loop').classList.contains('on');
  if (!(await scoreDeck.load(s)) || current !== s) return;
  rate();
  await scoreDeck.play();
  drawPlayer();
  await scoreDeck.fillChoices($('#instrument'));
}
let playlist = [];  // liste d'où vient le son en cours : l'enchaînement la suit même si l'écran change
const heard = [];   // sons quittés, pour revenir en arrière quand la liste ne le permet pas
function play(index) {
  const s = items[index];
  if (!s) return;
  if (!selected.has(s.id)) select(index);
  cursor = index;
  playSample(s, items);
}
function playSample(s, list, keep = true) {
  const midi = isScore(s);
  if (!midi && s.family !== 'audio') return;
  if (current && playingRow && current.family === 'audio') drawWave(playingRow.querySelector('canvas'), current.peaks);
  deck.pause();
  if (keep && current && current.id !== s.id && heard.push([current, playlist]) > 100) heard.shift();
  playlist = list;
  current = s;
  noteRecent(s);
  deck = midi ? scoreDeck : audio;
  $('#play').classList.remove('is-playing');
  $('#player').classList.toggle('score', midi);
  $('#time').textContent = $('#length').textContent = '0:00';
  playingRow = null;
  for (const x of sampleRows.values()) {
    const playing = x.id === s.id;
    x.el.classList.toggle('playing', playing);
    if (playing) playingRow = x.el;
    else if (x.el.classList.contains('listening')) {
      x.el.classList.remove('listening');
      x.el.querySelector('.go').replaceChildren(ic('play'));
      x.el.querySelector('.go').title = 'Écouter';
    }
  }
  syncRowPlayback(false);
  $('#art').style.setProperty('--hue', artHue(s));
  $('#art').classList.add('on');
  $('#art img')?.remove();
  if (s.cover) $('#art').append(coverImage(s.pack_id, '', true));
  $('#now').replaceChildren(h('b', {}, s.name), h('small', {}, [s.pack, s.key, s.bpm && `${fmtBpm(s.bpm)} BPM`].filter(Boolean).join(' · ')));
  for (const handle of [$('#art'), $('#now'), $('#drag-current')]) handle.draggable = native;
  $('#drag-current').disabled = !native;
  $('#drag-current').hidden = !native;
  if (midi) {
    scoreDeck.score = null;
    drawPlayer();
    guard(() => playScore(s))();
    return;
  }
  audio.load(s);
  audio.loop = $('#loop').classList.contains('on');
  rate();
  audio.play().catch((e) => { if (e.name !== 'AbortError') toast('Lecture impossible'); });
  drawPlayer();
  const at = list.findIndex((x) => x.id === s.id);
  Sounds.prefetch(list.slice(at + 1, at + 2));
}
// Voisin d'un son dans une liste, parmi ceux qui s'écoutent.
function neighbour(d, list, accepts = playableFile) {
  let i = list.findIndex((x) => x.id === current?.id);
  if (i < 0) return null;
  for (i += d; i >= 0 && i < list.length; i += d) if (accepts(list[i])) return { list, s: list[i] };
  return null;
}
function follow({ list, s }, keep) {
  const i = items.findIndex((x) => x.id === s.id);
  if (list !== items || i < 0) return playSample(s, list, keep);
  select(i);
  cursor = i;
  playSample(s, items, keep);
  scrollToSample(i);
}
const shownList = () => (items.some((x) => x.id === current?.id) ? items : playlist);
async function advance(list, accepts) {
  let next = neighbour(1, list, accepts);
  // Fin de la page affichée : la suite des résultats est chargée avant de continuer.
  while (!next && list === items && !$('#more').hidden) {
    const before = items.length;
    await loadMore();
    if (list !== items || items.length === before) break;
    next = neighbour(1, items, accepts);
  }
  if (next) follow(next);
}
// Les boutons partent du son en cours, quelle que soit la ligne sélectionnée.
function playPrevious() {
  if (!current) return step(-1);
  const before = neighbour(-1, shownList());
  if (before) return follow(before);
  const last = heard.pop();
  if (last) follow({ s: items.find((x) => x.id === last[0].id) || last[0], list: items.some((x) => x.id === last[0].id) ? items : last[1] }, false);
}
const playNext = () => (current ? guard(advance)(shownList()) : step(1));
function stopPlayback() {
  if (!current) return;
  deck.pause();
  if (deck === audio) audio.region = null;
  deck.currentTime = 0;
  $('#time').textContent = '0:00';
  drawPlayer();
}
function replayCurrent() {
  if (!current) return play(Math.max(cursor, 0));
  if (deck === audio) {
    audio.region = null;
    audio.restart();
  } else {
    deck.currentTime = 0;
    if (deck.paused) deck.play();
  }
  drawPlayer();
}
const togglePlay = () => (!current ? play(Math.max(cursor, 0)) : deck.paused ? deck.play() : stopPlayback());
function step(d) {
  const i = Math.min(items.length - 1, Math.max(0, cursor + d));
  if (!items[i]) return;
  select(i);
  play(i);
  scrollToSample(i);
}
// Depuis le lecteur, toujours glisser le fichier écouté, même si une autre ligne est sélectionnée.
for (const handle of [$('#art'), $('#now'), $('#drag-current')]) {
  handle.addEventListener('dragstart', (e) => {
    e.preventDefault();
    if (native && current) guard(() => sendNative('drag', [current]))();
  });
}
$('#drag-current').hidden = !native;
function toggleLoop() {
  audio.loop = scoreDeck.loop = $('#loop').classList.toggle('on');
  savePref('loop', audio.loop);
  // Un son en boucle ne finit jamais : la boucle et l'enchaînement s'excluent.
  if (audio.loop && PREFS.autoNext) setAutoNext(false);
}
$('#play').onclick = togglePlay;
$('#prev').onclick = playPrevious;
$('#next').onclick = playNext;
$('#loop').onclick = toggleLoop;
$('#sync').onchange = rate;
$('#project-bpm').oninput = rate;
$('#volume').oninput = (e) => {
  audio.volume = scoreDeck.volume = e.target.value;
  e.target.style.setProperty('--fill', `${e.target.value * 100}%`);
};
$('#instrument').onchange = guard(async (e) => {
  const list = e.target;
  list.blur();
  await scoreDeck.choose(list.value);
  await scoreDeck.fillChoices(list);
  drawPlayer();
});
audio.volume = 0.8;
function syncRowPlayback(playing) {
  if (!playingRow) return;
  const button = playingRow.querySelector('.go');
  playingRow.classList.toggle('listening', playing);
  button.replaceChildren(ic(playing ? 'pause' : 'play'));
  button.title = playing ? 'Mettre en pause' : 'Écouter';
}
for (const d of [audio, scoreDeck]) {
  d.onplay = () => {
    if (d !== deck || d.paused) return;
    $('#play').classList.add('is-playing');
    syncRowPlayback(true);
    requestPlayerFrame();
  };
  d.onpause = () => {
    if (d !== deck || !d.paused) return;
    $('#play').classList.remove('is-playing');
    syncRowPlayback(false);
    drawPlayer();
    updatePlayerTime();
  };
}
let lastPlayerFrame = 0, playerFrame = 0;
function updatePlayerTime() {
  if (!deck.duration) return;
  const t = fmtTime(deck.currentTime), d = fmtTime(deck.duration);
  if ($('#time').textContent !== t) $('#time').textContent = t;
  if ($('#length').textContent !== d) $('#length').textContent = d;
}
function requestPlayerFrame() {
  if (!playerFrame && !document.hidden && current && !deck.paused) playerFrame = requestAnimationFrame(animatePlayer);
}
function animatePlayer(now) {
  playerFrame = 0;
  // Les formes d'onde n'ont pas besoin de 60 dessins par seconde pendant l'écoute.
  if (now - lastPlayerFrame >= 33) {
    lastPlayerFrame = now;
    if (current && !deck.paused && deck.duration) {
      drawPlayer();
      if (deck === audio && playingRow) drawWave(playingRow.querySelector('canvas'), current.peaks, progress());
    }
    updatePlayerTime();
  }
  requestPlayerFrame();
}
for (const type of ['loadedmetadata', 'durationchange', 'seeked']) $('#audio').addEventListener(type, () => {
  if (deck === audio && current) { updatePlayerTime(); drawPlayer(); }
});
document.addEventListener('visibilitychange', requestPlayerFrame);
const waveAt = (e) => {
  const r = e.currentTarget.getBoundingClientRect();
  // Un peu avant la toute fin : le son ne doit pas se terminer avant de reboucler.
  return Math.min(0.995, Math.max(0, (e.clientX - r.left) / r.width));
};
$('#big-wave').onpointerdown = (e) => {
  if (e.button !== 0 || !current || !deck.duration) return;
  sweep = { id: e.pointerId, x: e.clientX, from: waveAt(e), moved: false,
    loop: e.shiftKey && deck === audio, preview: null, loopRange: null };
  e.currentTarget.setPointerCapture(e.pointerId);
};
$('#big-wave').onpointermove = (e) => {
  if (!sweep || sweep.id !== e.pointerId || !(e.buttons & 1)) return;
  if (!sweep.moved && Math.abs(e.clientX - sweep.x) < 4) return;
  sweep.moved = true;
  const to = waveAt(e);
  if (sweep.loop) sweep.loopRange = [Math.min(sweep.from, to), Math.max(sweep.from, to)];
  else sweep.preview = to;
  drawPlayer();
};
$('#big-wave').onpointerup = (e) => {
  if (!sweep || sweep.id !== e.pointerId) return;
  const drag = sweep, to = waveAt(e), width = e.currentTarget.getBoundingClientRect().width;
  sweep = null;
  if (drag.loop && drag.moved && Math.abs(to - drag.from) >= Math.max(0.01, 12 / width)) {
    audio.region = [Math.min(drag.from, to), Math.max(drag.from, to)];
    audio.currentTime = audio.region[0] * audio.duration;
    if (audio.paused) audio.play();
  } else {
    if (deck === audio) audio.region = null;
    deck.currentTime = deck === scoreDeck ? scoreDeck.timeAt(to * width, width) : to * audio.duration;
  }
  updatePlayerTime();
  drawPlayer();
  e.preventDefault();
};
$('#big-wave').onpointercancel = () => { sweep = null; drawPlayer(); };
document.addEventListener('keydown', (e) => {
  if (!me || $('#dialog').open || e.ctrlKey || e.metaKey || e.altKey || e.target.closest('input,textarea,select')) return;
  const k = e.key.toLowerCase();
  if (e.repeat && (k === ' ' || k === 'arrowright')) return;
  if (k === ' ') togglePlay();
  else if (k === 'arrowright' && (current || SEARCHING.includes(view))) replayCurrent();
  else if (k === 'arrowdown' && view !== 'artists' && view !== 'packs') step(1);
  else if (k === 'arrowup' && view !== 'artists' && view !== 'packs') step(-1);
  else if (k === 'l') toggleLoop();
  else if (k === 'a') setAutoNext(!PREFS.autoNext);
  else if (k === 'f' && items[cursor] && view !== 'artists' && view !== 'packs') guard(() => toggleFavorite(items[cursor]))();
  else return;
  e.preventDefault();
});

/* ---------- fenêtres ---------- */
function dialog(title, fields, onOk, okLabel = 'Valider', cancelLabel = 'Annuler') {
  const d = $('#dialog'), f = $('#dialog-form');
  f.replaceChildren(h('h3', {}, title), ...fields,
    h('div', { className: 'row' },
      h('button', { type: 'button', onclick: () => d.close() }, cancelLabel),
      onOk && h('button', { className: 'primary', value: 'ok' }, okLabel)));
  f.onsubmit = onOk ? guard(async (e) => { e.preventDefault(); await onOk(new FormData(f)); d.close(); }) : (e) => e.preventDefault();
  d.showModal();
}
const field = (label, el) => h('label', {}, label, el);
const input = (name, value = '', extra = {}) => h('input', { name, value, ...extra });
const choice = (name, options, value) => {
  const s = h('select', { name }, options.map(([v, l]) => new Option(l, v)));
  s.value = value;
  return s;
};

async function details(s) {
  const facts = [
    ['Type', `${FAMILIES[s.family]} .${s.ext}`], ['Taille', fmtSize(s.size)], ['Pack', s.pack], ['Genre', s.genre],
    ['Contenu', s.info], ['Tempo', s.bpm && `${fmtBpm(s.bpm)} BPM`], ['Tonalité', s.key],
    ['Durée', s.duration != null && fmtDur(s.duration)], ['Emplacement', s.rel_path],
  ].filter(([, v]) => v);
  const body = [h('dl', { className: 'facts' }, facts.flatMap(([k, v]) => [h('dt', {}, k), h('dd', {}, v)]))];
  if (s.plugins.length) {
    body.push(h('h4', {}, s.plugins.length > 1 ? `Plugins (${s.plugins.length})` : 'Plugin'),
      h('div', { className: 'plugins' }, s.plugins.map((p) => h('span', { className: 'chip' }, p))));
  }
  if (s.ext === 'zip') {
    const zip = await api(`/api/samples/${s.id}/contents`);
    body.push(h('h4', {}, `Dans l'archive (${zip.total})`),
      h('ul', { className: 'entries' }, zip.entries.map((e) => h('li', {}, h('span', { title: e.name }, e.name), h('small', {}, fmtSize(e.size))))));
  }
  dialog(s.name, body, null, 'Valider', 'Fermer');
}

function editSample(s) {
  const sound = s.family === 'audio';
  const old = {
    bpm: String(s.bpm ?? ''), key: s.key ? s.key.replace(' ', '') : '',
    category: s.category, tags: s.tags.join(', '),
    ...(sound ? { kind: s.kind || 'oneshot' } : { plugins: s.plugins.join(', ') }),
  };
  dialog(s.name, [
    field('BPM', input('bpm', old.bpm)),
    field('Tonalité (ex : Am, F#, Bbmaj)', input('key', old.key)),
    field('Catégorie', input('category', old.category)),
    sound ? field('Type', choice('kind', [['loop', 'Loop'], ['oneshot', 'One-shot']], old.kind))
      : field('VST / plugins (séparés par des virgules)', input('plugins', old.plugins)),
    field('Tags (séparés par des virgules)', input('tags', old.tags)),
  ], async (d) => {
    const body = {};
    for (const k of Object.keys(old)) if (d.get(k) !== old[k]) body[k] = d.get(k);
    if (body.tags !== undefined) body.tags = body.tags.split(',');
    if (body.plugins !== undefined) body.plugins = body.plugins.split(',');
    await api(`/api/samples/${s.id}`, 'PATCH', body);
    await search();
    await loadFacets();
  });
}

async function collectDialog(s) {
  const mine = (await api('/api/collections')).filter((c) => c.mine);
  const list = targets(s);
  dialog(`Ajouter ${list.length > 1 ? `${list.length} fichiers` : s.name}`, [
    field('Collection', choice('id', [...mine.map((c) => [c.id, c.name]), ['', '➕ Nouvelle collection']], mine[0] ? String(mine[0].id) : '')),
    field('Nom (si nouvelle)', input('name')),
  ], async (d) => {
    const id = d.get('id') || (await api('/api/collections', 'POST', { name: d.get('name') })).id;
    for (const x of list) await api(`/api/collections/${id}/samples/${x.id}`, 'PUT');
    await loadCollections();
    toast('Ajouté à la collection');
  }, 'Ajouter');
}

/* ---------- barre latérale ---------- */
// Sélecteur du panneau de gauche : tout, les samples ou les presets.
let treeFamily = localStorage.getItem('tree') || '';
const treeCount = (f) => (treeFamily === 'audio' ? f.samples : treeFamily === 'preset' ? f.presets : f.count);
const treeDetail = (f) => `${f.samples} sample(s) · ${f.presets} preset(s)`;
const thumb = (pack) => h('span', { className: 'thumb' }, pack && coverImage(pack));
function openTreeItem(next) {
  openScope({ ...next, family: treeFamily });
}
$$('[data-tree]').forEach((b) => (b.onclick = guard(async () => {
  treeFamily = b.dataset.tree;
  localStorage.setItem('tree', treeFamily);
  familyInput.value = treeFamily;
  syncColumns();
  await loadTree();
  if ($('#view-search').hidden) return;
  await search();
  // Le dossier ou le pack ouvert n'a rien de ce type : revenir à la racine plutôt qu'à une liste vide.
  if (!total && (scope.folder || $('[data-f=pack]').value)) openScope({});
})));

async function folderNodes(path) {
  const list = await api(`/api/folders?path=${encodeURIComponent(path)}`);
  return list.filter(treeCount).map((f) => {
    const children = h('div', { className: 'children', hidden: true });
    const toggle = h('button', { className: 'mini chev', title: 'Déplier', onclick: guard(async () => {
      if (!children.hasChildNodes()) children.append(...await folderNodes(f.path));
      children.hidden = !children.hidden;
      toggle.classList.toggle('open', !children.hidden);
    }) });
    toggle.innerHTML = '<svg viewBox="0 0 24 24"><path d="m9 6 6 6-6 6"/></svg>';
    return h('div', {},
      h('div', { className: 'item' }, toggle,
        !path && thumb(f.cover),
        h('button', { className: 'label', 'data-folder': f.path, title: f.path, onclick: () => openTreeItem({ folder: f.path }) }, f.name),
        h('small', { title: treeDetail(f) }, String(treeCount(f)))),
      children);
  });
}
// Niveaux de chaque rangement : la valeur d'un pack, et le nom du groupe de ceux qui n'en ont pas.
const BY_GENRE = [(p) => p.genres[0], 'Sans genre'], BY_MAKER = [(p) => p.maker, 'Sans constructeur'];
const PACK_MODES = { genre: [BY_GENRE], maker: [BY_MAKER, BY_GENRE], 'genre-maker': [BY_GENRE, BY_MAKER] };
const packModeInput = $('#pack-mode');
packModeInput.value = localStorage.getItem('pack-mode') || 'genre';
if (!packModeInput.value) packModeInput.value = 'genre';
packModeInput.onchange = guard(async () => {
  localStorage.setItem('pack-mode', packModeInput.value);
  await loadTree();
});
const openGroups = new Set(JSON.parse(localStorage.getItem('pack-open') || '[]'));
const packItem = (p) => h('div', { className: 'item' },
  thumb(p.cover && p.id),
  h('button', { className: 'label', 'data-pack': String(p.id), title: p.name, onclick: () => openTreeItem({ pack: String(p.id) }) }, p.name),
  h('small', { title: treeDetail(p) }, String(treeCount(p))));
function packNodes(packs, levels, path) {
  if (!levels.length) return packs.map(packItem);
  const [[valueOf, none], ...rest] = levels;
  const groups = new Map();
  for (const p of packs) {
    const value = valueOf(p) || '', id = value.toLowerCase();
    if (!groups.has(id)) groups.set(id, { name: value || none, packs: [] });
    groups.get(id).packs.push(p);
  }
  return [...groups].sort(([a, x], [b, y]) => !a - !b || x.name.localeCompare(y.name, 'fr')).map(([id, group]) => {
    const key = `${path}/${id}`;
    return h('details', {
      className: 'group', open: openGroups.has(key),
      ontoggle: (e) => {
        openGroups[e.target.open ? 'add' : 'delete'](key);
        localStorage.setItem('pack-open', JSON.stringify([...openGroups]));
      },
    },
      h('summary', { title: group.name }, h('span', {}, group.name), h('small', {}, String(group.packs.length))),
      h('div', { className: 'children' }, packNodes(group.packs, rest, key)));
  });
}
async function loadTree() {
  $$('[data-tree]').forEach((b) => b.classList.toggle('active', b.dataset.tree === treeFamily));
  const [nodes, packs] = await Promise.all([folderNodes(''), api('/api/packs')]);
  $('#tree').replaceChildren(...(nodes.length ? nodes : [h('span', { className: 'dim' }, 'Vide')]));
  const shown = packNodes(packs.filter(treeCount), PACK_MODES[packModeInput.value], packModeInput.value);
  $('#pack-tree').replaceChildren(...(shown.length ? shown : [h('span', { className: 'dim' }, 'Aucun pack')]));
  markScope();
}
function markScope() {
  const searching = SEARCHING.includes(view);
  $$('[data-folder]').forEach((b) => b.classList.toggle('active', searching && b.dataset.folder === scope.folder));
  $$('#pack-tree [data-pack]').forEach((b) => b.classList.toggle('active', searching && b.dataset.pack === $('[data-f=pack]').value));
  $$('[data-collection]').forEach((b) => b.classList.toggle('active', searching && b.dataset.collection === scope.collection));
}

const collectionNames = new Map();
async function loadCollections() {
  const list = await api('/api/collections');
  collectionNames.clear();
  list.forEach((c) => collectionNames.set(String(c.id), c.name));
  $('#collections').replaceChildren(...list.map((c) => h('div', { className: 'item' },
    h('button', { className: 'label', 'data-collection': String(c.id), onclick: () => openScope({ collection: String(c.id) }) },
      c.mine ? c.name : `${c.name} (${c.owner})`),
    h('small', {}, String(c.count)),
    c.count > 0 && canZip() && h('a', { className: 'mini', href: `/api/collections/${c.id}/zip`, title: 'Télécharger en ZIP', download: '' }, ic('download')),
    c.mine && (c.shared || can('share')) && h('button', { className: 'mini', title: c.shared ? 'Partagée : rendre privée' : 'Privée : partager',
      onclick: guard(async () => { await api(`/api/collections/${c.id}`, 'PATCH', { shared: !c.shared }); await loadCollections(); }) }, ic(c.shared ? 'globe' : 'lock')),
    c.mine && h('button', { className: 'mini', title: 'Supprimer', onclick: guard(async () => {
      if (!confirm(`Supprimer la collection « ${c.name} » ?`)) return;
      await api(`/api/collections/${c.id}`, 'DELETE');
      if (scope.collection === String(c.id)) showView('explore');
      await loadCollections();
    }) }, ic('close')))));
  markScope();
}
$('#new-collection').onclick = () => dialog('Nouvelle collection', [field('Nom', input('name', '', { required: true }))],
  async (d) => { await api('/api/collections', 'POST', { name: d.get('name') }); await loadCollections(); });

async function loadSearches() {
  const list = await api('/api/searches');
  $('#searches').replaceChildren(...list.map((s) => h('div', { className: 'item' },
    h('button', { className: 'label', onclick: () => {
      const params = Object.fromEntries(new URLSearchParams(s.query));
      applyFilters(params);
      showView(params.favorite ? 'favorites' : params.owner ? 'mine' : params.recent ? 'recent' : 'explore', true);
    } }, s.name),
    h('button', { className: 'mini', title: 'Supprimer', onclick: guard(async () => { await api(`/api/searches/${s.id}`, 'DELETE'); await loadSearches(); }) }, ic('close')))));
}
$('#save-search').onclick = () => {
  const query = queryString();
  if (!query) return toast('Aucun filtre à enregistrer');
  dialog('Enregistrer la recherche', [field('Nom', input('name', $('#q').value, { required: true }))],
    async (d) => { await api('/api/searches', 'POST', { name: d.get('name'), query }); await loadSearches(); }, 'Enregistrer');
};

let lastFacets = null;
function renderFacet(name, options) {
  const s = $(`select[data-f=${name}]`), keep = s.value;
  const previous = s.selectedOptions[0]?.dataset.label || s.selectedOptions[0]?.text || keep;
  const equal = v => sameFilterValue(name, v, keep);
  s.length = 1;
  for (const [value, label, count] of options) {
    const option = new Option(`${label} (${Number(count).toLocaleString('fr-FR')})`, equal(value) ? keep : value);
    option.dataset.label = label;
    s.add(option);
  }
  if (keep && !options.some(([v]) => equal(v))) {
    const label = previous.replace(/\s*\([\d\s\u202f]+\)$/, '');
    const option = new Option(`${label} (${total.toLocaleString('fr-FR')})`, keep);
    option.dataset.label = label;
    s.add(option);
  }
  s.value = keep;
}
function renderPackFacet(f) {
  const names = new Map(packList.map(p => [String(p.id), p.name]));
  const options = f.packs.map(x => [x.value, names.get(String(x.value)) || `Pack ${x.value}`, x.count]);
  options.sort((a,b) => a[1].localeCompare(b[1], 'fr'));
  renderFacet('pack', options);
}
function renderFacets(f) {
  lastFacets = f;
  const families = Object.fromEntries(f.families.map((x) => [x.value, x.count]));
  const all = f.families.reduce((a, x) => a + x.count, 0);
  $$('[data-family]').forEach((b) => {
    const n = b.dataset.family ? families[b.dataset.family] || 0 : all;
    b.querySelector('small').textContent = n.toLocaleString('fr-FR');
    b.classList.toggle('void', !n);
  });
  renderFacet('genre', f.genres.map(x => [x.value, x.value, x.count]));
  renderFacet('category', f.categories.map(x => [x.value, x.value, x.count]));
  renderFacet('plugin', f.plugins.map(x => [x.value, x.value, x.count]));
  renderFacet('tag', f.tags.map(x => [x.value, x.value, x.count]));
  facetTags = [...f.tags].sort((a, b) => b.count - a.count).slice(0, 24);
  renderTags();
  renderFacet('ext', f.formats.map(x => [x.value, x.value.toUpperCase(), x.count]));
  renderPackFacet(f);
}
async function loadFacets() {
  // Les options et leurs effectifs viennent de /api/samples avec les filtres actifs.
  // Seuls les noms des packs sont nécessaires ici à la palette et aux libellés.
  packList = await api('/api/packs');
  if (lastFacets && !awaited && SEARCHING.includes(view)) {
    renderPackFacet(lastFacets);
    updateSearchScope();
  }
}

/* ---------- packs ---------- */
const fmtSize = (n) => (n > 1e9 ? `${(n / 1e9).toFixed(1)} Go` : `${(n / 1e6).toFixed(1)} Mo`);
const packCover = (p) => h('div', { className: p.cover ? 'cover pic' : 'cover', style: `--hue:${hash(p.name) % 360}` },
  h('span', {}, p.name.split(/[\s_-]+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join('').toUpperCase()),
  p.cover && coverImage(p.id));
const packsByName = (a, b) => collator.compare(a.name, b.name);
const PACK_SORTS = {
  name: packsByName,
  new: (a, b) => b.created_at - a.created_at || packsByName(a, b),
  count: (a, b) => b.count - a.count || packsByName(a, b),
  size: (a, b) => b.size - a.size || packsByName(a, b),
  maker: (a, b) => !a.maker - !b.maker || collator.compare(a.maker || '', b.maker || '') || packsByName(a, b),
};
async function loadPacks(force = true) {
  // Un retour rapide à la vue Packs réutilise la liste déjà affichée.
  if (!force && packsPage.userId === me.id && Date.now() - packsPage.loadedAt < FRESH) return;
  const packs = await api('/api/packs');
  packsPage.loadedAt = Date.now();
  packsPage.userId = me.id;
  // Rien de neuf : la page affichée et sa position restent telles quelles.
  const stamp = JSON.stringify([me.username, canZip(), packs]);
  if (stamp === packsPage.stamp) return;
  packsPage.stamp = stamp;
  packsPage.all = packs;
  const genres = new Map();
  for (const p of packs) for (const g of p.genres) {
    const known = genres.get(g.toLowerCase()) || genres.set(g.toLowerCase(), { name: g, count: 0 }).get(g.toLowerCase());
    known.count++;
  }
  const select = $('#packs-genre'), keep = select.value;
  select.length = 1;
  [...genres].sort((a, b) => packsByName(a[1], b[1])).forEach(([v, g]) => select.add(new Option(`${g.name} (${g.count})`, v)));
  select.value = genres.has(keep) ? keep : '';
  drawPacks();
}
function packCard(p) {
  const open = () => openPack(p.id);
  return h('div', { className: 'card', onclick: (e) => { if (!e.target.closest('button,a')) open(); } },
    packCover(p),
    h('div', { className: 'pack-id' },
      h('h3', {}, h('button', { type: 'button', className: 'pack-name', title: `Ouvrir « ${p.name} »`, onclick: open }, p.name)),
      h('div', { className: 'dim pack-by' }, [p.maker, p.owner ? `par ${p.owner}` : p.source === 'lib' ? 'dossier principal' : 'importé', p.visibility === 'private' && 'privé'].filter(Boolean).join(' · '))),
    h('div', { className: 'genres' }, p.genres.map((g) => h('button', { type: 'button', className: 'chip genre', onclick: () => { applyFilters({ genre: g }); showView('explore', true); } }, g))),
    h('div', { className: 'about', title: p.description }, p.description),
    h('div', { className: 'dim pack-stats' },
      h('span', { className: 'pack-count' }, plural(p.count, 'fichier')),
      h('span', { className: 'pack-size' }, fmtSize(p.size)),
      h('span', { className: 'pack-date' }, new Date(p.created_at * 1000).toLocaleDateString('fr-FR'))),
    h('div', { className: 'row' },
      canZip() && h('a', { className: 'button icon', href: `/api/packs/${p.id}/zip`, download: '', title: 'Télécharger en ZIP' }, ic('download')),
      p.editable && h('button', { className: 'icon', title: 'Modifier le pack', onclick: () => editPack(p) }, ic('edit')),
      p.deletable && p.source === 'up' && h('button', { className: 'icon', title: 'Supprimer le pack', onclick: guard(async () => {
        if (!confirm(`Supprimer définitivement le pack « ${p.name} » et ses ${p.count} fichiers ?`)) return;
        await api(`/api/packs/${p.id}`, 'DELETE');
        await Promise.all([loadPacks(), loadFacets(), loadTree()]);
      }) }, ic('trash'))));
}
function packRows() {
  const words = fold($('#packs-q').value).split(/\s+/).filter(Boolean), genre = $('#packs-genre').value;
  return packsPage.all.filter((p) => {
    if (genre && !p.genres.some((g) => g.toLowerCase() === genre)) return false;
    const text = fold([p.name, p.maker, p.vendor, p.owner, p.description, ...p.genres].filter(Boolean).join(' '));
    return words.every((w) => text.includes(w));
  }).sort(PACK_SORTS[packsPage.sort] || packsByName);
}
const packHead = () => h('div', { className: 'pack-head' }, h('span'),
  ...[['name', 'Nom', 'h-name'], [null, 'Genres', 'h-genres'], ['count', 'Fichiers', 'h-count'], ['size', 'Taille', 'h-size'], ['new', 'Ajouté', 'h-date']]
    .map(([sort, label, className]) => (sort
      ? h('button', { type: 'button', className: packsPage.sort === sort ? `${className} active` : className, onclick: () => sortPacks(sort) }, label)
      : h('span', { className }, label))),
  h('span'));
function drawPacks() {
  const box = $('#packs'), rows = (packsPage.rows = packRows()), list = packsPage.layout === 'list';
  const filtered = rows.length !== packsPage.all.length;
  $$('[data-layout]').forEach((b) => {
    b.classList.toggle('active', b.dataset.layout === packsPage.layout);
    b.setAttribute('aria-pressed', b.dataset.layout === packsPage.layout);
  });
  $('#packs-sort').value = packsPage.sort;
  $('#packs-count').textContent = filtered ? `${rows.length} sur ${plural(packsPage.all.length, 'pack')}`
    : [plural(rows.length, 'pack'), plural(rows.reduce((n, p) => n + p.count, 0), 'fichier'), fmtSize(rows.reduce((n, p) => n + p.size, 0))].join(' · ');
  box.className = list ? 'pack-list' : 'cards';
  box.replaceChildren(...(list && rows.length ? [packHead()] : []));
  if (!rows.length) {
    box.append(h('div', { className: 'empty' }, filtered ? 'Aucun pack ne correspond.' : 'Aucun pack pour le moment.',
      filtered && h('div', {}, h('button', { type: 'button', onclick: () => { $('#packs-q').value = ''; $('#packs-genre').value = ''; redrawPacks(); } }, 'Effacer le filtre'))));
  }
  const count = packsPage.shown;
  packsPage.shown = 0;
  morePacks(count);
}
// Les cartes arrivent par paquets : des centaines de packs ne ralentissent pas l'ouverture.
function morePacks(count = PACK_BATCH) {
  const from = packsPage.shown, more = $('#packs-more');
  packsPage.shown = from + count;
  $('#packs').append(...packsPage.rows.slice(from, packsPage.shown).map(packCard));
  more.hidden = packsPage.shown >= packsPage.rows.length;
  packSight.unobserve(more);
  packSight.observe(more);
}
const packSight = new IntersectionObserver((seen) => { if (seen.some((s) => s.isIntersecting) && !$('#packs-more').hidden) morePacks(); },
  { root: $('#app>main'), rootMargin: '600px' });
$('#packs-more').onclick = () => morePacks();
function redrawPacks() {
  packsPage.shown = PACK_BATCH;
  $('#app>main').scrollTop = 0;
  drawPacks();
}
function sortPacks(sort) {
  packsPage.sort = sort;
  localStorage.setItem('packs-sort', sort);
  redrawPacks();
}
$('#packs-q').oninput = redrawPacks;
$('#packs-genre').onchange = redrawPacks;
$('#packs-sort').onchange = (e) => sortPacks(e.target.value);
$$('[data-layout]').forEach((b) => {
  b.prepend(ic(b.dataset.layout));
  b.onclick = () => {
    packsPage.layout = b.dataset.layout;
    localStorage.setItem('packs-layout', packsPage.layout);
    redrawPacks();
  };
});
$('#packs-q').addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && packsPage.rows[0]) openPack(packsPage.rows[0].id);
  else if (e.key === 'ArrowDown') $('#packs .pack-name')?.focus();
  else if (e.key === 'Escape' && e.target.value) { e.target.value = ''; redrawPacks(); }
  else return;
  e.preventDefault();
});
document.addEventListener('keydown', (e) => {
  if (!me || view !== 'packs' || $('#dialog').open || e.ctrlKey || e.metaKey || e.altKey) return;
  const card = e.target.closest?.('#packs .card');
  if (!card) return;
  const cards = $$('#packs .card'), columns = cards.filter((c) => c.offsetTop === cards[0].offsetTop).length;
  const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
  if (!by) return;
  e.preventDefault();
  cards[cards.indexOf(card) + by]?.querySelector('.pack-name').focus();
});
function editPack(p, after) {
  dialog('Modifier le pack', [
    p.source === 'up' && field('Nom', input('name', p.name)),
    field('Constructeur', input('vendor', p.vendor, { placeholder: p.maker })),
    field('Genre', input('genre', p.genre)),
    field('Description', h('textarea', { name: 'description', value: p.description })),
    // La visibilité appartient au propriétaire ; sans droit de partage, on ne peut que laisser en l'état.
    (me.is_admin || p.mine) && field('Visibilité', choice('visibility', [['shared', 'Partagé'], ['private', 'Privé']]
      .filter(([v]) => v === 'private' || v === p.visibility || can('share')), p.visibility)),
  ].filter(Boolean), async (d) => {
    await api(`/api/packs/${p.id}`, 'PATCH', Object.fromEntries(d));
    await Promise.all([loadPacks(), loadFacets(), loadTree(), after?.()]);
  });
}

/* ---------- import ---------- */
// Même liste que `server/src/formats.rs` ; le serveur reste juge.
const IMPORTABLE = new RegExp(`\\.(${[
  'wav|mp3|flac|ogg|aif[fc]?|m4a|aac|opus|wma|caf|w64',
  'fxp|fxb|vstpreset|fst|aupreset|vital|vitalbank|vitaltable|serumpreset|nmsv|nksfx?|nk[imb]|ens|ism|nrkt|ksd|nfm8|h2p|h4p',
  'syx|sf[23z]|dspreset|dslibrary|exs|ad[gv]|ffp|vpreset|spf2?|sbf|phaseplant|phasebank|multipass|pgtx|prt_omn|mlt_omn',
  'bwpreset|mx(snd|grp|fx|prj)|repatch|pst|helm|nxp|preset',
  'wt|gig|xp[mn]|xtd|akp|pgm|kmp|amxd|rx2|rex|mxp|tfx|prst|vitallfo',
  'midi?|rmi|kar|fsc|musicxml|mxl|msc[zx]|gp[345x]?|sib|dorico|abc',
  'flp|al[scp]|cpr|rpp|ptx|song|bwproject|rns|reason',
  'zip|rar|7z',
  // Couvertures de pack.
  'jpe?g|png|webp|gif|bmp',
].join('|')})$`, 'i');
const ARCHIVE = /\.(zip|rar|7z)$/i;
const IMAGE = /\.(jpe?g|png|webp|gif|bmp)$/i;
// Notes jointes aux téléchargements : elles ne font pas d'un dossier d'archives un pack à lui seul.
const NOTICE = /\.(txt|nfo|url|pdf|diz|sfv)$/i;
const JUNK = /(^|\/)(\.|_{1,2}MACOSX(\/|$))|(^|\/)(thumbs\.db|ehthumbs\.db|desktop\.ini)$/i;
// Jamais envoyés : programmes, installeurs, scripts et raccourcis (mêmes listes que `formats.rs`).
const REFUSED = new RegExp(`\\.(${['exe|msi|msix|msp|dll|com|scr|pif|bat|cmd|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|hta|cpl|jar|lnk|reg|inf',
  'sys|drv|ocx|apk|app|dmg|pkg|mpkg|deb|rpm|sh|command|so|dylib|vst|vst3|component|aaxplugin|clap|iso|img|msc|scf|url',
  'library-ms|search-ms|chm'].join('|')})$|\\.(app|vst3?|component|aaxplugin|clap|m?pkg)\\/`, 'i');
const musical = (path) => IMPORTABLE.test(path) && !IMAGE.test(path);
const SENDING = 3, CHECKING = 4;
const queue = { items: [], running: 0, checking: 0, next: '' };

// Le serveur tire le constructeur et le genre de ce nom : « Constructeur_-_Pack.part1.rar » doit rester lisible.
function packName(raw) {
  const name = raw.replace(ARCHIVE, '').replace(/\.part\d+$/i, '').replace(/[_+]+/g, ' ')
    .replace(/\s*\(\d{1,2}\)\s*$/, '').replace(/\s+/g, ' ').trim();
  return (name || raw).slice(0, 100);
}
const stemOf = (path) => path.slice(path.lastIndexOf('/') + 1).replace(/\.[^.]+$/, '');

function byArchive(files) {
  const groups = new Map();
  for (const [file, path] of files) {
    const key = path.toLowerCase().replace(/\.part\d+(?=\.rar$)/, '');
    if (!groups.has(key)) groups.set(key, { name: packName(path.slice(path.lastIndexOf('/') + 1)), files: [] });
    groups.get(key).files.push([file, path.slice(path.lastIndexOf('/') + 1)]);
  }
  return [...groups.values()];
}

function looseName(files) {
  const stems = files.filter(([, path]) => musical(path)).map(([, path]) => stemOf(path));
  if (stems.length === 1) return packName(stems[0]);
  let common = stems[0] || '';
  for (const stem of stems) while (!stem.startsWith(common)) common = common.slice(0, -1);
  common = packName(common.replace(/[\s_\-.\d]+$/, ''));
  return common.length >= 4 ? common : `Fichiers du ${new Date().toLocaleDateString('fr-FR').replaceAll('/', '-')}`;
}

// Un pack par archive et par dossier ; les fichiers lâchés ensemble en forment un seul. `boxes` : ce
// que le serveur dit de chaque dossier ; `at` : son chemin ; `group` : le dossier de genre traversé.
// Rien n'est découpé sans un oui. NON, Entrée et Échap gardent le dossier entier.
function askSplit(name, parts) {
  const d = $('#dialog');
  let yes = false;
  $('#dialog-form').replaceChildren(h('h3', {}, `Séparer « ${name} » en ${parts.length} packs ?`),
    h('p', {}, `${parts.slice(0, 15).join(' · ')}${parts.length > 15 ? ` · et ${parts.length - 15} autres` : ''}`),
    h('div', { className: 'row' },
      h('button', { type: 'button', onclick: () => { yes = true; d.close(); } }, 'Oui, séparer'),
      h('button', { type: 'button', className: 'primary', autofocus: true, onclick: () => d.close() }, 'NON, garder un seul pack')));
  $('#dialog-form').onsubmit = (e) => e.preventDefault();
  d.showModal();
  return new Promise((resolve) => d.addEventListener('close', () => resolve(yes), { once: true }));
}

async function planPacks(list, boxes, at = '', group = '', nested = false) {
  const folders = new Map(), loose = [], out = [], spare = [];
  const from = (packs, name) => packs.map((pack) => ({ ...pack, group: name }));
  for (const [file, path] of list.filter(([, p]) => !JUNK.test(p))) {
    const cut = path.indexOf('/');
    if (cut < 0) loose.push([file, path]);
    else {
      const top = path.slice(0, cut);
      if (!folders.has(top)) folders.set(top, []);
      folders.get(top).push([file, path.slice(cut + 1)]);
    }
  }
  for (const [top, files] of folders) {
    // Un dossier sans musique (notes, images, manuels) ne fait pas un pack : il suit le premier.
    if (nested && !files.some(([, p]) => musical(p))) {
      for (const [f, p] of files) spare.push([f, `${top}/${p}`]);
      continue;
    }
    const path = at + top, box = boxes.get(path);
    const inside = box?.genre ? top : group;
    const onlyArchives = files.every(([, p]) => ARCHIVE.test(p) || IMAGE.test(p) || NOTICE.test(p));
    const split = onlyArchives ? byArchive(files.filter(([, p]) => ARCHIVE.test(p))) : [];
    const several = split.length > 1;
    let open = several || Boolean(box?.split);
    if (open) {
      // Un seul dossier à traverser ne sépare rien : pas de question.
      const parts = [...new Set(files.filter(([, p]) => IMPORTABLE.test(p) && !IMAGE.test(p))
        .map(([, p]) => (p.includes('/') ? p.slice(0, p.indexOf('/')) : ARCHIVE.test(p) ? packName(p) : 'fichiers hors dossier')))];
      if (several || parts.length > 1) open = await askSplit(top, several ? split.map((pack) => pack.name) : parts);
      else open = box.sure;
    }
    // Un dossier de téléchargements : chaque archive devient un pack.
    if (open && several) {
      // Les notes et pochettes suivent l'archive du même nom, sinon la première.
      for (const entry of files.filter(([, p]) => !ARCHIVE.test(p))) {
        (split.find((a) => a.name === packName(stemOf(entry[1]))) || split[0]).files.push(entry);
      }
      out.push(...from(split, inside));
    }
    else if (open) out.push(...await planPacks(files, boxes, `${path}/`, inside, true));
    else out.push({ name: packName(top), files, group });
  }
  const archives = byArchive(loose.filter(([, p]) => ARCHIVE.test(p)));
  const others = loose.filter(([, p]) => !ARCHIVE.test(p) && !IMAGE.test(p));
  for (const image of loose.filter(([, p]) => IMAGE.test(p))) {
    // Une image à côté d'une archive en est la couverture.
    const owner = archives.length === 1 && !others.some(([, p]) => musical(p)) ? archives[0] : archives.find((a) => a.name === packName(stemOf(image[1])));
    (owner ? owner.files : others).push(image);
  }
  out.push(...from(archives, group));
  // Des notes seules suivent une archive ou un autre pack plutôt que d'en faire un.
  if (others.some(([, p]) => musical(p))) out.push({ name: looseName(others), files: others, group });
  else if (archives.length || nested) for (const entry of others) spare.push(entry);
  else if (others.length) out.push({ name: looseName(others), files: others, group });
  if (spare.length && out.length) out[0] = { ...out[0], files: [...out[0].files, ...spare] };
  return out;
}

const optionsForm = $('#upload-options');
function readOptions() {
  const data = new FormData(optionsForm);
  return { visibility: data.get('visibility'), keep_zip: data.has('keep_zip'), split: data.has('split'), projects_of: data.get('projects_of') || '' };
}
function showOptions() {
  const { visibility, keep_zip, split, projects_of } = optionsForm.elements;
  $('#projects-of').hidden = !can('projects');
  $('#import-options summary small').textContent = [visibility.selectedOptions[0].text,
    keep_zip.checked ? 'archives gardées telles quelles' : projects_of.value ? 'ZIP de projet gardés entiers' : 'archives décompressées',
    split.checked ? 'ZIP à plusieurs packs séparés' : 'un pack par archive',
    ...(projects_of.value ? [`projets de ${projects_of.value}`] : [])].join(' · ');
}
// La liste des comptes se lit à l'ouverture des options ; le choix ne survit pas au rechargement.
async function listOwners() {
  const select = optionsForm.elements.projects_of;
  const { artists } = can('projects') ? await api('/api/projects') : { artists: [] };
  const chosen = select.value;
  const offered = artists.filter((a) => can('share') || a === me.username);
  select.replaceChildren(new Option('Détection automatique', ''), ...offered.map((a) => new Option(a, a)));
  select.value = offered.includes(chosen) ? chosen : '';
  showOptions();
}
$('#import-options').ontoggle = guard(async (e) => { if (e.target.open) await listOwners(); });
try {
  const kept = JSON.parse(localStorage.getItem('import-options')) || {};
  if (kept.visibility) optionsForm.elements.visibility.value = kept.visibility;
  optionsForm.elements.keep_zip.checked = Boolean(kept.keep_zip);
  optionsForm.elements.split.checked = Boolean(kept.split);
} catch { /* réglages illisibles : ceux par défaut */ }
showOptions();
optionsForm.onchange = (e) => {
  const { visibility, projects_of } = optionsForm.elements;
  if (projects_of.value && projects_of.value !== me.username && visibility.value === 'private') {
    if (e.target === visibility) projects_of.value = '';
    else { visibility.value = 'shared'; toast(`Envoi partagé, pour que ${projects_of.value} le voie`); }
  }
  const { projects_of: _, ...kept } = readOptions();
  localStorage.setItem('import-options', JSON.stringify(kept));
  showOptions();
};
optionsForm.onsubmit = (e) => e.preventDefault();

function nameNext(name) {
  queue.next = name;
  $('#next-name').hidden = !name;
  $('#next-name span').textContent = name && `Le prochain pack ajouté s’appellera « ${name} »${can('share') ? ' et sera partagé avec tout le monde' : ''}.`;
}
$('#next-name button').onclick = () => nameNext('');

async function addFiles(list, root = '') {
  const options = readOptions();
  const refused = list.filter(([, p]) => !JUNK.test(p) && REFUSED.test(p)).length;
  list = list.filter(([, p]) => !JUNK.test(p) && !REFUSED.test(p));
  if (refused) toast(plural(refused, 'programme ou script laissé de côté', 'programmes ou scripts laissés de côté'));
  // Un son par dossier suffit au serveur pour dire où commence chaque pack.
  const shape = [...new Set(list.filter(([, p]) => musical(p))
    .map(([, p]) => (ARCHIVE.test(p) ? p : `${p.slice(0, p.lastIndexOf('/') + 1)}a.wav`)))];
  const found = await api('/api/packs/groups', 'POST', { root, files: shape }).catch(() => []);
  const boxes = new Map(found.map((box) => [box.path, box]));
  const packs = await planPacks(list, boxes, '', boxes.get('')?.genre ? root : '');
  if (!packs.length) return toast('Aucun fichier à envoyer');
  // Deux packs du même nom venus de dossiers différents ne doivent pas se confondre.
  const named = packs.map((pack) => pack.name.toLowerCase());
  for (const [i, pack] of packs.entries()) {
    if (pack.group && named.indexOf(named[i]) !== named.lastIndexOf(named[i])) pack.name = `${pack.name} (${pack.group})`.slice(0, 100);
  }
  // Un pack importé pour répondre à une demande doit être visible de tous.
  const wished = queue.next && packs[0];
  if (wished) { wished.name = queue.next; nameNext(''); }
  for (const pack of packs) {
    const own = pack === wished && can('share') ? { ...options, visibility: 'shared' } : options;
    const item = { ...pack, auto: pack.name, wished: pack === wished, options: own, state: 'wait', note: '', el: h('li', {}), size: pack.files.reduce((n, [f]) => n + f.size, 0) };
    queue.items.push(item);
    $('#queue').append(item.el);
    paint(item);
  }
  pump();
}

// Où le pack est rangé sur le serveur ; l'application Windows peut en ouvrir le dossier depuis ce PC.
function packPlace(p) {
  if (!p?.path) return null;
  const button = (label, onclick) => h('button', { type: 'button', className: 'mini', onclick }, label);
  return h('div', { className: 'place' },
    h('code', { title: 'Emplacement sur le serveur' }, p.path),
    button('Copier le chemin', () => copyText(p.path)),
    window.LS_OPEN_FOLDER && p.folder != null && button('Ouvrir le dossier', () => window.ipc.postMessage(JSON.stringify({ cmd: 'open_pack', path: p.folder }))));
}

function paint(item) {
  const { state, result, pack } = item;
  const open = state === 'wait' || state === 'error' || state === 'ask';
  const button = (label, onclick, className = 'mini') => h('button', { type: 'button', className, onclick }, label);
  item.el.className = `job is-${state}`;
  item.status = h('div', { className: 'sub' });
  item.bar = state === 'send' || state === 'server' ? h('progress', { max: 1, value: state === 'server' ? 1 : 0 }) : null;
  item.el.replaceChildren(...[
    open
      ? h('input', { value: item.name, maxLength: 100, title: 'Nom du pack, modifiable avant l’envoi', 'aria-label': 'Nom du pack',
        oninput: (e) => { item.name = e.target.value.trim() || item.auto; item.plan = null; }, onblur: () => setTimeout(pump),
        onkeydown: (e) => { if (state === 'ask' && e.key === 'Enter') rename(item); } })
      : h('b', { title: item.name }, state === 'done' ? result.name : item.name),
    item.status,
    h('div', { className: 'row' },
      state === 'done' && !uploadOnly && button('Voir', () => openPack(result.id)),
      state === 'done' && pack?.editable && button('Modifier', () => editPack(pack, () => refreshJob(item))),
      state === 'error' && button('Réessayer', () => again(item)),
      state === 'ask' && item.doubt.pack && button(`Ajouter à « ${item.doubt.pack.name} »`, () => addTo(item), 'mini primary'),
      state === 'ask' && button('Renommer', () => rename(item)),
      state === 'ask' && button('Importer quand même', () => { item.sure = true; resume(item); }),
      state === 'done' && (result.present || result.left > 0) && button('Importer quand même', () => { item.force = true; again(item); }),
      open && button('Retirer', () => dropJob(item)),
      state === 'send' && button('Annuler', () => dropJob(item))),
    state === 'done' && packPlace(pack),
    item.bar,
  ].filter(Boolean));
  tick(item);
}

function tick(item) {
  const { state, files, size, pack } = item;
  const what = `${plural(files.length, 'fichier')} · ${fmtSize(size)}`;
  if (item.bar && state === 'send') item.bar.value = item.progress;
  item.status.textContent = {
    wait: () => `${item.checking ? 'Comparaison avec le serveur…' : 'En attente'} · ${what}`,
    send: () => item.retry || (item.progress ? `Envoi ${Math.round(item.progress * 100)} % · ${fmtSize(size)}` : `Préparation · ${what}`),
    server: () => 'Décompression et rangement sur le serveur…',
    done: () => [pack?.maker, pack?.genres.join(', '), item.note].filter(Boolean).join(' · '),
    error: () => item.note,
    ask: () => `${item.doubt.reason} · ${what}`,
  }[state]();
}

function showQueue() {
  const count = (...states) => queue.items.filter((i) => states.includes(i.state)).length;
  const left = count('wait', 'send', 'server'), failed = count('error'), asking = count('ask');
  const known = queue.items.filter((i) => i.state === 'done' && (i.result.present || i.result.left > 0)).length;
  const sent = count('done') - known;
  $('#queue-badge').hidden = !left && !failed && !asking;
  $('#queue-badge').textContent = left || '!';
  $('#queue-head').hidden = !queue.items.length;
  $('#queue-head b').textContent = [
    left ? `${sent + known} sur ${plural(sent + known + left, 'pack traité', 'packs traités')}` : (sent || !(known || asking)) && plural(sent, 'pack envoyé', 'packs envoyés'),
    known && plural(known, 'déjà importé', 'déjà importés'),
    asking && `${asking} à vérifier`,
    failed && plural(failed, 'échec'),
  ].filter(Boolean).join(' · ');
  $('#queue-head button').hidden = !(sent + known);
}

function dropJob(item) {
  item.state = 'removed';
  item.abort?.abort();
  item.xhr?.abort();
  item.el.remove();
  queue.items.splice(queue.items.indexOf(item), 1);
  showQueue();
}
$('#queue-head button').onclick = () => queue.items.filter((i) => i.state === 'done').forEach(dropJob);

function pump() {
  const ready = (i) => i.state === 'wait' && !i.el.contains(document.activeElement);
  // Les packs sont comparés au serveur sans attendre leur tour : ceux qui y sont déjà sortent aussitôt.
  for (const item of queue.items) {
    if (queue.checking >= CHECKING) break;
    if (ready(item) && !item.plan && !item.checking) checkJob(item);
  }
  while (queue.running < SENDING) {
    // Deux envois du même nom se feraient concurrence sur la reconnaissance des doublons.
    const busy = new Set(queue.items.filter((i) => i.state === 'send' || i.state === 'server').map((i) => i.name.toLowerCase()));
    const item = queue.items.find((i) => ready(i) && i.plan && !busy.has(i.name.toLowerCase()));
    if (!item) break;
    sendJob(item);
  }
  showQueue();
}

function again(item) {
  item.state = 'wait';
  item.plan = null;
  paint(item);
  pump();
}

function resume(item) {
  item.state = 'wait';
  paint(item);
  pump();
}

// Un nouveau nom se recompare au serveur ; sans changement, le champ prend le curseur.
function rename(item) {
  const field = item.el.querySelector('input');
  if (item.plan) {
    field.focus();
    field.select();
  } else resume(item);
}

// Tout rejoint le pack proche : le serveur n'ajoute que ce qui lui manque.
function addTo(item) {
  const files = sendable(item);
  item.name = item.doubt.pack.name;
  item.plan = { status: 'partial', pack: item.doubt.pack, send: files.map((_, i) => i), paths: files.map(([, path]) => path), limit: item.limit };
  resume(item);
}

function sendable(item) {
  // Tout le pack part, notes et échantillons Kontakt compris ; il faut au moins un fichier de musique.
  const { files } = item;
  if (!files.some(([, path]) => musical(path))) throw new Error('Aucun fichier reconnu');
  if (files.length > 100000) throw new Error('Trop de fichiers pour un seul import.');
  return files;
}

function fail(item, e) {
  item.state = 'error';
  item.note = e.message;
  paint(item);
  if (view !== 'import') toast(`« ${item.name} » : ${e.message}`);
}

async function finish(item, result) {
  item.result = result;
  item.note = importSummary(result);
  item.state = 'done';
  // Les autres packs du même nom sont à recomparer à ce qui vient d'arriver.
  if (!result.present) queue.items.filter((i) => i.state === 'wait' && i.name.toLowerCase() === item.name.toLowerCase()).forEach((i) => (i.plan = null));
  paint(item);
  await refreshJob(item).catch(() => {});
  if (view !== 'import') toast(`« ${item.result.name} » : ${item.note}`);
}

// SHA-256 par blocs : fonctionne aussi sur le serveur HTTP du réseau local, où SubtleCrypto
// n'est pas disponible, et ne charge jamais tout un gros sample en mémoire.
async function sha256File(file) {
  const k = [
    0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
    0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
    0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
    0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
    0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
    0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
  ];
  const state = new Uint32Array([0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19]);
  const block = new Uint8Array(64), words = new Uint32Array(64);
  let used = 0;
  const rotate = (x, n) => (x >>> n) | (x << (32 - n));
  const compress = () => {
    for (let i = 0; i < 16; i++) words[i] = (block[i * 4] << 24) | (block[i * 4 + 1] << 16) | (block[i * 4 + 2] << 8) | block[i * 4 + 3];
    for (let i = 16; i < 64; i++) {
      const a = words[i - 15], b = words[i - 2];
      words[i] = (words[i - 16] + (rotate(a, 7) ^ rotate(a, 18) ^ (a >>> 3)) + words[i - 7] + (rotate(b, 17) ^ rotate(b, 19) ^ (b >>> 10))) >>> 0;
    }
    let [a,b,c,d,e,f,g,h] = state;
    for (let i = 0; i < 64; i++) {
      const t1 = (h + (rotate(e, 6) ^ rotate(e, 11) ^ rotate(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + words[i]) >>> 0;
      const t2 = ((rotate(a, 2) ^ rotate(a, 13) ^ rotate(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
      h = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    }
    [a,b,c,d,e,f,g,h].forEach((value, i) => { state[i] = (state[i] + value) >>> 0; });
  };
  const update = (bytes) => {
    for (let i = 0; i < bytes.length; i++) {
      block[used++] = bytes[i];
      if (used === 64) { compress(); used = 0; }
    }
  };
  for (let offset = 0; offset < file.size; offset += 1 << 20) {
    update(new Uint8Array(await file.slice(offset, offset + (1 << 20)).arrayBuffer()));
  }
  const bits = BigInt(file.size) * 8n;
  update(Uint8Array.of(0x80));
  if (used > 56) { block.fill(0, used); compress(); used = 0; }
  block.fill(0, used, 56);
  for (let i = 0; i < 8; i++) block[63 - i] = Number((bits >> BigInt(i * 8)) & 255n);
  compress();
  return [...state].map((value) => value.toString(16).padStart(8, '0')).join('');
}

async function checkJob(item) {
  queue.checking++;
  item.checking = true;
  tick(item);
  const { name } = item;
  try {
    const files = sendable(item).map(([f, path]) => [path, f.size]);
    const probe = { name, visibility: item.options.visibility, group: item.group, files };
    let plan = await api('/api/packs/check', 'POST', probe);
    // Le premier contrôle ne connaît que les chemins et tailles. Vérifier le contenu des
    // candidats avant de retirer un fichier du plan d'envoi.
    if (!item.force && plan.verify?.length) {
      const source = sendable(item);
      const hashes = Array(files.length).fill(null);
      for (const index of plan.verify) {
        if (item.state !== 'wait' || item.name !== name) return;
        hashes[index] = await sha256File(source[index][0]);
      }
      plan = await api('/api/packs/check', 'POST', { ...probe, hashes });
    }
    // Renommé ou retiré entre-temps : la réponse ne vaut plus.
    if (item.state !== 'wait' || item.name !== name) return;
    item.plan = item.force ? { status: 'new', limit: plan.limit } : plan;
    if (item.plan.doubt && !item.sure && !item.wished) {
      Object.assign(item, { state: 'ask', doubt: plan.doubt, limit: plan.limit });
      paint(item);
      if (view !== 'import') toast(`« ${name} » attend ta réponse dans Importer`);
    }
    if (item.plan.status === 'present') {
      await finish(item, { ...plan.pack, count: 0, skipped: 0, existing: true, present: true, left: plan.missing });
      if (item.options.projects_of) toast(`« ${name} » est déjà sur le serveur : change son artiste dans l’onglet Projets`);
      if (view === 'packs') guard(loadPacks)();
    }
  } catch (e) {
    if (item.state === 'wait') fail(item, e);
  } finally {
    queue.checking--;
    item.checking = false;
    if (item.state === 'wait') tick(item);
    pump();
  }
}

async function sendJob(item) {
  queue.running++;
  item.state = 'send';
  item.progress = 0;
  paint(item);
  try {
    const result = await uploadPack(item);
    if (item.state === 'removed') return;
    await finish(item, result);
    if (uploadOnly) return;
    watchScan();
    if (view === 'packs') guard(loadPacks)();
  } catch (e) {
    if (item.state !== 'removed') fail(item, e);
  } finally {
    queue.running--;
    pump();
  }
}

// Constructeur et genres trouvés par le serveur.
async function refreshJob(item) {
  // Plusieurs packs tirés d'une archive : aucun ne résume les autres.
  if (item.result.packs > 1) return;
  item.pack = (await api('/api/packs')).find((p) => p.id === item.result.id);
  if (!item.pack) return;
  item.result.name = item.pack.name;
  if (item.state === 'done') paint(item);
}

async function uploadPack(item) {
  const { visibility, keep_zip } = item.options;
  const { status, pack, send, paths, limit } = item.plan;
  const files = sendable(item);
  // Pack incomplet sur le serveur : seul ce qui manque part, aux emplacements qu'il indique.
  let chosen = status === 'partial' ? send.map((i, n) => [files[i][0], paths[n]]) : files;
  if (!chosen.length) chosen = files;
  const total = chosen.reduce((n, [f]) => n + f.size, 0);
  if (total > limit) throw new Error(`Ce pack fait ${fmtSize(total)} : le serveur accepte ${fmtSize(limit)} au plus (Admin → Réglages → Taille maximale d’un envoi).`);
  let lost = 0;
  for (;;) {
    try { await sendStream(item, chosen); break; }
    catch (e) {
      if (!e.unreadable) throw e;
      // Windows refuse parfois un fichier (chemin trop long, droits, modifié) : le reste part sans lui.
      lost += e.unreadable.size;
      chosen = chosen.filter((f) => !e.unreadable.has(f));
      if (!chosen.length) throw new Error('Impossible de lire ces fichiers sur ce PC');
    }
  }
  const data = new FormData();
  data.append('name', item.name);
  data.append('visibility', visibility);
  if (keep_zip) data.append('keep_zip', '1');
  if (item.options.split) data.append('split', '1');
  if (item.options.projects_of) data.append('projects_of', item.options.projects_of);
  if (item.name === item.auto && !item.wished && status !== 'partial') data.append('auto_name', '1');
  if (status === 'partial') data.append('target', pack.id);
  if (item.force) data.append('force', '1');
  if (item.group) data.append('group', item.group);
  data.append('stream', item.stream.id);
  data.append('manifest', JSON.stringify(chosen.map(([file, path]) => [path, file.size])));
  item.state = 'server';
  paint(item);
  const result = await postPack(item, data);
  if (lost) toast(`« ${result.name} » : ${plural(lost, 'fichier illisible sur ce PC ignoré', 'fichiers illisibles sur ce PC ignorés')}`);
  return result;
}

const CHUNK = 8 << 20, RETRY_AFTER = [1, 2, 4, 8, 15, 30, 30, 30];
const randomHex = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('');

/** Envoie les fichiers bout à bout, par morceaux : une coupure ne fait renvoyer que le morceau en cours. */
async function sendStream(item, files) {
  const blob = new Blob(files.map(([f]) => f));
  const key = JSON.stringify(files.map(([f, path]) => [path, f.size, f.lastModified]));
  if (item.stream?.key !== key) item.stream = { key, id: randomHex() };
  item.abort = new AbortController();
  // Le premier passage, vide, demande au serveur où reprendre.
  let at = 0, failures = 0, probing = true;
  while (probing || at < blob.size) {
    if (item.state === 'removed') throw new Error('Annulé');
    let body = new ArrayBuffer(0);
    if (!probing) {
      try { body = await blob.slice(at, at + CHUNK).arrayBuffer(); }
      catch { throw Object.assign(new Error('Fichier illisible sur ce PC'), { unreadable: await unreadable(files, at, at + CHUNK) }); }
    }
    let response = null, answer = null;
    try {
      response = await fetch(`/api/packs/parts/${item.stream.id}?offset=${at}`, { method: 'PUT', body, signal: item.abort.signal });
      answer = await response.json().catch(() => null);
    } catch (e) {
      if (e.name === 'AbortError') throw new Error('Annulé');
    }
    if (response?.ok && answer) {
      at = answer.size;
      probing = false;
      failures = 0;
      item.retry = '';
      item.progress = blob.size ? at / blob.size : 1;
      tick(item);
      continue;
    }
    // Un refus du serveur est définitif ; une coupure ou un proxy qui flanche se retente.
    if (response && (response.status <= 500 || response.status === 507) && answer?.error) throw new Error(answer.error);
    const wait = RETRY_AFTER[failures++];
    const done = `${Math.round((blob.size ? at / blob.size : 0) * 100)} %`;
    if (wait === undefined) throw new Error(`Connexion au serveur perdue à ${done}${response ? ` (erreur ${response.status})` : ''}. « Réessayer » reprendra là.`);
    item.retry = `Connexion coupée à ${done}, nouvel essai dans ${wait} s…`;
    tick(item);
    // « Annuler » n'attend pas la fin de la pause.
    await new Promise((ok) => { setTimeout(ok, wait * 1000); item.abort.signal.addEventListener('abort', ok, { once: true }); });
  }
}

/** Les fichiers d'un morceau que le navigateur n'arrive pas à lire. */
async function unreadable(files, from, to) {
  const lost = new Set();
  let start = 0;
  for (const entry of files) {
    const end = start + entry[0].size;
    if (end > from && start < to) {
      await entry[0].slice(Math.max(0, from - start), to - start).arrayBuffer().catch(() => lost.add(entry));
    }
    start = end;
  }
  // Rien d'isolé : inutile de recommencer sans fin.
  if (!lost.size) throw new Error('Lecture des fichiers impossible sur ce PC. Copie le dossier ailleurs puis réessaie.');
  return lost;
}

function postPack(item, data) {
  const xhr = new XMLHttpRequest();
  item.xhr = xhr;
  xhr.upload.onprogress = (p) => { if (p.lengthComputable && item.state === 'send') { item.progress = p.loaded / p.total; tick(item); } };
  // Tout est parti : interrompre maintenant n'annulerait plus la publication.
  xhr.upload.onload = () => { if (item.state === 'send') { item.state = 'server'; paint(item); } };
  return new Promise((done, failed) => {
    xhr.onloadend = () => {
      let body = {};
      try { body = JSON.parse(xhr.responseText); } catch { /* réponse vide */ }
      if (xhr.status === 200) done(body);
      else if (body.error) failed(new Error(body.error));
      else failed(new Error(xhr.status ? `Échec de l’envoi (erreur ${xhr.status})` : 'Connexion perdue pendant le rangement : regarde dans « Packs » avant de réessayer.'));
    };
    xhr.open('POST', '/api/packs');
    xhr.send(data);
  });
}

const plural = (n, one, many = `${one}s`) => `${n} ${n > 1 ? many : one}`;
function importSummary({ name, count, skipped, existing, present, left, checked, missing, packs, extras }) {
  if (present || left) {
    const differ = left ? ` · ${plural(left, 'fichier différent non ajouté', 'fichiers différents non ajoutés')}` : '';
    return `Déjà importé : « ${name} » est sur le serveur${differ}`;
  }
  const disk = missing ? ` · ${plural(missing, 'fichier introuvable', 'fichiers introuvables')} sur le serveur !`
    : checked ? ` · ${plural(checked, 'fichier vérifié', 'fichiers vérifiés')} sur le serveur` : '';
  const outcome = existing && !count && extras && packs <= 1 ? `« ${name} » complété` : importOutcome({ name, count, skipped, existing, packs });
  const more = extras ? ` · ${plural(extras, 'autre fichier gardé', 'autres fichiers gardés')}` : '';
  return `${outcome}${more}${disk}`;
}
function importOutcome({ name, count, skipped, existing, packs }) {
  if (packs > 1) return `${packs} packs rangés (${name}) : ${plural(count, 'fichier ajouté', 'fichiers ajoutés')}`;
  if (!existing) return `Pack publié : ${plural(count, 'fichier')}`;
  const added = plural(count, 'fichier ajouté', 'fichiers ajoutés');
  // « skipped » vient du serveur après comparaison des contenus : sans lui, aucun doublon à annoncer.
  if (!skipped) return count ? `${added} à « ${name} »` : `Aucun fichier ajouté à « ${name} »`;
  const present = `${skipped} déjà présent${skipped > 1 ? 's' : ''}`;
  return count ? `« ${name} » existait déjà : ${added}, ${present}`
    : `« ${name} » existe déjà : rien à ajouter (${present})`;
}

// L'application Windows ne se met à jour d'elle-même que si rien n'est en cours.
window.LS_busy = () => beatOn || !audio.paused || !scoreDeck.paused || queue.items.some((i) => ['wait', 'ask', 'send', 'server'].includes(i.state));

window.addEventListener('beforeunload', (e) => {
  if (queue.items.some((i) => ['wait', 'ask', 'send', 'server'].includes(i.state))) e.preventDefault();
});

// Un fichier ou un dossier illisible (chemin trop long, droits) est compté et sauté : le reste part quand même.
async function walkEntry(entry, prefix, report) {
  try {
    if (entry.isFile) {
      const file = await new Promise((ok, ko) => entry.file(ok, ko));
      report.read();
      return [[file, prefix + entry.name]];
    }
    const reader = entry.createReader(), out = [];
    for (;;) {
      const batch = await new Promise((ok, ko) => reader.readEntries(ok, ko));
      if (!batch.length) return out;
      const parts = await Promise.all(batch.map((child) => walkEntry(child, `${prefix}${entry.name}/`, report)));
      for (const part of parts) for (const found of part) out.push(found);
    }
  } catch {
    report.lost++;
    return [];
  }
}
const fromInput = (e) => {
  const list = [...e.target.files].map((f) => [f, f.webkitRelativePath || f.name]);
  e.target.value = '';
  addFiles(list);
};
$('#pick-files').onchange = fromInput;
$('#pick-folder').onchange = fromInput;
// La fenêtre de Windows ne laisse choisir qu'un dossier : ici, chacun de ses sous-dossiers, ZIP et RAR fait un pack.
$('#pick-collection').onchange = (e) => {
  const root = e.target.files[0]?.webkitRelativePath.split('/')[0];
  const list = [...e.target.files].map((f) => [f, (f.webkitRelativePath || f.name).replace(/^[^/]*\//, '')]);
  e.target.value = '';
  addFiles(list, root);
};
// Un fichier lâché à côté de la zone ne doit pas remplacer la page.
for (const type of ['dragover', 'drop']) {
  window.addEventListener(type, (e) => {
    if (e.dataTransfer && e.dataTransfer.types.includes('Files')) e.preventDefault();
  });
}
const importView = $('#view-import'), drop = $('#drop');
importView.addEventListener('dragover', (e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); drop.classList.add('over'); } });
importView.addEventListener('dragleave', (e) => { if (!importView.contains(e.relatedTarget)) drop.classList.remove('over'); });
importView.addEventListener('drop', guard(async (e) => {
  e.preventDefault();
  drop.classList.remove('over');
  const entries = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry && i.webkitGetAsEntry()).filter(Boolean);
  const plain = [...e.dataTransfer.files].map((f) => [f, f.name]);
  if (!entries.length) {
    if (plain.length) return addFiles(plain);
    return toast('Rien de lisible dans ce dépôt : passe par les boutons « Choisir »');
  }
  const note = $('#reading');
  let count = 0, name = '';
  const say = () => (note.textContent = `Lecture de ${name}… ${plural(count, 'fichier')}`);
  const report = { lost: 0, read: () => { if (++count % 50 === 0) say(); } };
  // Les fichiers lâchés partent ensemble ; chaque dossier rejoint la file dès qu'il est lu.
  const files = entries.filter((x) => x.isFile), folders = entries.filter((x) => !x.isFile);
  note.hidden = false;
  try {
    if (files.length) {
      name = plural(files.length, 'fichier déposé', 'fichiers déposés');
      say();
      const list = (await Promise.all(files.map((x) => walkEntry(x, '', report)))).flat();
      if (list.length) addFiles(list);
    }
    for (const folder of folders) {
      name = `« ${folder.name} »`;
      say();
      const list = await walkEntry(folder, '', report);
      if (list.length) addFiles(list);
    }
  } finally {
    note.hidden = true;
  }
  if (report.lost) toast(`${plural(report.lost, 'élément illisible ignoré', 'éléments illisibles ignorés')} (chemin trop long ?)`);
  else if (!count) toast('Dossier vide : aucun fichier à envoyer');
}));

/* ---------- réglages et analyse ---------- */
async function loadSettings() {
  guard(loadAccount)();
  guard(loadAvatars)();
  const s = await api('/api/status');
  $('#native-panel').hidden = !native;
  loadShellPanel();
  if (native) window.ipc.postMessage(JSON.stringify({ cmd: 'config' }));
  $('#library-panel').hidden = !me.is_admin;
  $('#pick-library').hidden = !native;
  if (me.is_admin) $('#library-form').elements.namedItem('path').value = s.library_dir || '';
  $('#library-state').textContent =
    `${s.samples} fichiers indexés${s.errors ? `, ${s.errors} illisibles` : ''}.${s.library_ok ? '' : ' Dossier principal introuvable.'}`;
}
async function setLibrary(path) {
  if (!confirm(`Prendre les samples dans « ${path} » ? Ceux absents de ce dossier sortent de l’index.`)) return;
  await api('/api/settings/library', 'PUT', { path });
  // L'application relie ce même dossier si le serveur tourne sur ce PC.
  if (native) window.ipc.postMessage(JSON.stringify({ cmd: 'library_changed', path }));
  toast('Dossier enregistré, analyse en cours');
  await loadSettings();
  watchScan();
}
$('#library-form').addEventListener('submit', guard(async (e) => {
  e.preventDefault();
  await setLibrary(e.target.elements.namedItem('path').value.trim());
}));
$('#pick-library').onclick = () => window.ipc.postMessage(JSON.stringify({ cmd: 'pick_library' }));
$('#rescan').onclick = guard(async () => { await api('/api/scan', 'POST'); watchScan(); });

let watching = false;
async function watchScan() {
  if (watching) return;
  watching = true;
  let worked = false;
  try {
    for (;;) {
      const s = await api('/api/status');
      $('#scan-status').textContent = s.scanning ? `Analyse ${s.done}/${s.total}…` : '';
      if (!s.scanning) break;
      worked = true;
      await new Promise((r) => setTimeout(r, 800));
    }
    await Promise.all([loadTree(), loadFacets()]);
    if (worked) answers.clear();
    if (worked && SEARCHING.includes(view) && !selected.size) await search();
    if (worked && view === 'artists' && !board.picked.size) await loadArtists();
    if (worked && view === 'home') await loadHome();
    if (worked && view === 'wanted') await loadWanted();
  } catch (e) {
    toast(e.message);
  } finally { watching = false; }
}

// Fenêtre « Envoyer » ouverte depuis le menu Tools de FL Studio.
const uploadOnly = new URLSearchParams(location.search).has('upload');
if (uploadOnly) {
  document.body.classList.add('upload-only');
  $('#view-import h2').textContent = 'Envoyer sur LegaBrowser';
}

/** La page choisie sur cet appareil, sinon celle que propose le service. */
function startPage() {
  const page = PREFS.startChosen || PREFS.start !== 'home' || !service.start_page ? PREFS.start : service.start_page;
  return (service.modules_off || []).includes(page) ? 'home' : page;
}

async function start() {
  if (native) window.ipc.postMessage(JSON.stringify({ cmd: 'config' }));
  const info = await api('/api/auth/me');
  if (!info.user) return showAuth();
  me = info.user;
  service = info.service;
  showVersion(info.server_version);
  $('#auth').hidden = true;
  $('#app').hidden = false;
  applyService();
  $('#who').textContent = me.username + (me.is_admin ? ' (admin)' : '');
  $('#who').dataset.initial = me.username.slice(0, 1).toUpperCase();
  guard(loadAvatars)();
  const note = $('select[data-f=key]');
  if (note.length === 1) NOTES.forEach((n) => note.add(new Option(n, n)));
  if (uploadOnly) return showView('import');
  const initial = Object.fromEntries(new URLSearchParams(location.hash.slice(1)));
  if (!location.hash && treeFamily) initial.family = treeFamily;
  const landing = location.hash ? (initial.favorite ? 'favorites' : initial.owner ? 'mine' : initial.recent ? 'recent' : 'explore') : startPage();
  // L'accueil et les packs n'ont pas besoin des filtres pour apparaître.
  // Les charger après leur affichage évite de retarder le premier écran.
  if (landing !== 'home' && landing !== 'packs') await Promise.all([loadTree(), loadCollections(), loadSearches(), loadFacets()]);
  applyFilters(initial);
  trail.list = [];
  trail.at = -1;
  showView(landing, Boolean(location.hash) || landing === 'explore');
  if (landing === 'home' || landing === 'packs') {
    Promise.all([loadTree(), loadCollections(), loadSearches(), loadFacets()]).catch((e) => toast(e.message));
  }
  watchScan();
}
// L'accueil vient d'un script chargé après celui-ci.
document.addEventListener('DOMContentLoaded', guard(start));
