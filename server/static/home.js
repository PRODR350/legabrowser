'use strict';
/* Accueil : ce qui bouge sur le serveur. Utilise les fonctions de `app.js` et `artists.js`. */
const home = { shown: '', no: 0, activity: [], expanded: false };
const relative = new Intl.RelativeTimeFormat('fr', { numeric: 'auto' });
const PROJECT_STATE = { wip: 'En cours', done: 'Terminé', paused: 'En pause', todo: 'À classer' };
const FEED_ICONS = { added: 'plus', changed: 'edit', classified: 'project', collected: 'star' };

function ago(at) {
  const past = Date.now() / 1000 - at;
  if (past < 60) return 'à l’instant';
  const [unit, size] = [['year', 31557600], ['month', 2629800], ['week', 604800], ['day', 86400], ['hour', 3600], ['minute', 60]]
    .find(([, s]) => past >= s);
  return relative.format(-Math.floor(past / size), unit);
}
const when = (at) => h('time', { 'data-at': at, title: new Date(at * 1000).toLocaleString('fr-FR', { dateStyle: 'medium', timeStyle: 'short' }) }, ago(at));

async function loadHome() {
  const no = ++home.no;
  const [data] = await Promise.all([api('/api/home'), loadAvatars().catch(() => {})]);
  if (no !== home.no) return;
  const seen = JSON.stringify([data, photos, me.username]);
  // Un rafraîchissement sans nouveauté ne doit pas déplacer ce qu'on est en train de lire.
  if (seen === home.shown) return $$('#view-home time').forEach((t) => (t.textContent = ago(Number(t.dataset.at))));
  home.shown = seen;
  renderHome(data);
}

$('#home-find').onclick = () => { applyFilters({ family: 'audio' }); showView('explore', true); $('#q').focus(); };
$('#home-feed-toggle').onclick = () => { home.expanded = !home.expanded; renderFeed(); };

function renderFeed() {
  const entries = home.expanded ? home.activity : home.activity.slice(0, 5);
  fillHome('#home-feed', entries.map(feedLine), 'Aucune activité pour le moment.');
  const toggle = $('#home-feed-toggle');
  toggle.hidden = home.activity.length <= 5;
  toggle.textContent = home.expanded ? 'Réduire ↑' : 'Voir plus ›';
}

function renderHome({ stats, packs, projects, activity }) {
  $('#home-welcome').textContent = `Bonjour ${me.username}`;
  $('#home-import-go').hidden = !can('upload');
  $('#home-sub').textContent = stats.week
    ? `${stats.week} fichier${stats.week > 1 ? 's' : ''} ajouté${stats.week > 1 ? 's' : ''} ces 7 derniers jours`
    : 'Rien de neuf ces 7 derniers jours';
  const explore = (params) => () => { applyFilters(params); showView('explore', true); };
  $('#home-stats').replaceChildren(...[
    [stats.files, 'Fichiers', explore({})],
    [stats.packs, 'Packs', () => showView('packs')],
    [stats.projects, 'Projets', explore({ family: 'project', sort: 'added', dir: 'desc' })],
    ...(stats.wip ? [[stats.wip, 'Projets en cours', () => { board.state = 'wip'; board.artist = null; showView('artists'); }]] : []),
  ].map(([n, label, onclick]) => h('button', { type: 'button', onclick }, h('b', {}, n.toLocaleString('fr-FR')), label)));

  fillHome('#home-packs', packs.map((p) => h('button', { type: 'button', className: 'shelf', title: p.name, onclick: () => openPack(p.id) },
    packCover(p),
    h('b', {}, p.name),
    p.genre && h('span', { className: 'chip genre' }, p.genre),
    h('small', {}, `${p.count} fichier${p.count > 1 ? 's' : ''} · ${p.owner || (p.source === 'lib' ? 'dossier principal' : 'importé')}`),
    h('small', {}, when(p.at)))), 'Aucun pack pour le moment.');
  fillHome('#home-projects', projects.map(recentRow), 'Aucun projet pour le moment.');
  home.activity = activity;
  renderFeed();
}

function fillHome(id, children, empty) {
  $(id).replaceChildren(...(children.length ? children : [h(id === '#home-feed' ? 'li' : 'div', { className: 'empty' }, empty)]));
}

function recentRow(p) {
  const el = h('div', { className: 'recent', draggable: true, title: p.rel_path, onclick: () => guard(details)(p) },
    avatar(p.artist || ''),
    h('div', { style: 'min-width:0' },
      h('div', { className: 'title' }, p.name),
      h('div', { className: 'sub' }, [p.artist || 'Sans artiste', p.pack, p.bpm && `${fmtBpm(p.bpm)} BPM`].filter(Boolean).join(' · '))),
    h('span', { className: `state-pill s-${p.state}` }, PROJECT_STATE[p.state]),
    when(p.added_at));
  draggableFile(el, p, () => [p]);
  return el;
}

function feedLine(e) {
  const many = e.count > 1;
  const what = many ? `${e.count} ${e.kind === 'classified' ? 'projets' : 'fichiers'}` : `« ${e.name} »`;
  const link = (label, onclick) => h('button', { type: 'button', className: 'link', onclick }, label);
  const pack = () => link(e.pack, () => openPack(e.pack_id));
  const who = h('b', {}, e.user || 'Quelqu’un');
  const text = {
    added: () => (e.user ? [who, ` a ajouté ${what} dans `, pack()] : [`${what} ajouté${many ? 's' : ''} dans `, pack()]),
    changed: () => [`${e.project && !many ? 'Projet ' : ''}${what} modifié${many ? 's' : ''} dans `, pack()],
    classified: () => [who, ` a classé ${what} : ${[e.artist, PROJECT_STATE[e.state]].filter(Boolean).join(' · ')}`],
    collected: () => [who, ` a ajouté ${what} à la collection `, link(e.collection, () => { applyFilters({ collection: String(e.collection_id) }); showView('explore', true); })],
  }[e.kind]();
  return h('li', { className: e.kind }, h('i', {}, ic(FEED_ICONS[e.kind])), h('div', {}, h('p', {}, text), h('small', {}, when(e.at))));
}

setInterval(() => { if (me && view === 'home' && !document.hidden) loadHome().catch(() => {}); }, 60000);
