'use strict';
/* Packs voulus : une liste commune tenue à la main. Les liens s'ouvrent chez l'utilisateur, qui
   télécharge lui-même puis importe. Utilise les fonctions de `app.js`. */
const wishes = { no: 0, shown: '' };

/** `quiet` : rafraîchissement de fond, qui ne redessine que si la liste a changé. */
async function loadWanted(quiet = false) {
  const no = ++wishes.no;
  const list = await api('/api/wanted');
  if (no !== wishes.no) return;
  const state = JSON.stringify(list);
  if (quiet === true && state === wishes.shown) return;
  wishes.shown = state;
  const missing = list.filter((w) => !w.pack).length;
  $('#wanted-count').textContent = list.length ? `${plural(missing, 'manquant')} · ${list.length - missing} sur le serveur` : '';
  $('#wanted').replaceChildren(...(list.length ? list.map(wantedRow) : [h('div', { className: 'empty' }, 'Aucun pack dans la liste.')]));
}

// Les demandes et les prises en charge des autres comptes apparaissent sans recharger la page.
setInterval(() => {
  if (me && view === 'wanted' && !document.hidden && !$('#dialog').open) loadWanted(true).catch(() => {});
}, 10000);

// Les versions de l'application Windows sans `open_link` n'ouvrent rien hors du serveur : le lien y est copié.
async function copyLink(link) {
  try {
    await navigator.clipboard.writeText(link);
    toast('Lien copié : colle-le dans ton navigateur');
  } catch {
    const box = input('link', link, { readOnly: true });
    dialog('Lien du pack', [field('À copier dans ton navigateur', box)], () => {}, 'Fermer', 'Annuler');
    box.select();
  }
}

function wantedLink(link) {
  if (!link) return null;
  if (!native) return h('a', { className: 'button mini', href: link, target: '_blank', rel: 'noopener noreferrer' }, 'Ouvrir le lien');
  const open = window.LS_OPEN_LINK;
  const onclick = open ? () => window.ipc.postMessage(JSON.stringify({ cmd: 'open_link', url: link })) : guard(() => copyLink(link));
  return h('button', { type: 'button', className: 'mini', onclick }, open ? 'Ouvrir le lien' : 'Copier le lien');
}

function importWanted(name) {
  showView('import');
  nameNext(name);
}

function wantedRow(w) {
  const who = w.mine ? 'Demandé par toi' : `Demandé par ${w.by}`;
  const detail = [who, w.pack && w.pack.name !== w.name && `Pack « ${w.pack.name} »`, w.link || 'Sans lien'].filter(Boolean).join(' · ');
  const taken = w.claimed && (w.claimed_by_me ? 'Tu t’en occupes' : `${w.claimed} s’en occupe`);
  // Seul un import partagé répond à la demande : il faut pouvoir importer et partager.
  const helps = can('upload') && can('share');
  const act = (label, method, path, title) => h('button', { type: 'button', className: 'mini', title, onclick: guard(async () => {
    try { await api(path, method); } finally { await loadWanted(); }
  }) }, label);
  const claim = `/api/wanted/${w.id}/claim`;
  return h('div', { className: 'wanted' },
    h('div', { style: 'min-width:0' },
      h('div', { className: 'title', title: w.name }, w.name),
      h('div', { className: 'sub', title: w.link }, detail)),
    h('span', { className: `state-pill s-${w.pack ? 'done' : 'wip'}` }, w.pack ? 'Sur le serveur' : taken || 'Manquant'),
    h('div', { className: 'row' },
      wantedLink(w.link),
      !w.pack && !w.claimed && helps && act('Je m’en occupe', 'POST', claim, 'Les autres verront que tu le télécharges'),
      !w.pack && w.claimed && (w.claimed_by_me || w.removable)
        && act(w.claimed_by_me ? 'Laisser' : 'Libérer', 'DELETE', claim, 'La demande redevient disponible'),
      w.pack
        ? h('button', { type: 'button', className: 'mini', onclick: () => openPack(w.pack.id) }, 'Voir')
        : helps && h('button', { type: 'button', className: 'mini', onclick: () => importWanted(w.name) }, 'Importer'),
      w.removable && h('button', { type: 'button', className: 'mini', title: 'Retirer de la liste', onclick: guard(async () => {
        await api(`/api/wanted/${w.id}`, 'DELETE');
        await loadWanted();
      }) }, ic('trash'))));
}

$('#wanted-form').addEventListener('submit', guard(async (e) => {
  e.preventDefault();
  const form = e.target, button = form.querySelector('button.primary');
  button.disabled = true;
  try {
    await api('/api/wanted', 'POST', Object.fromEntries(new FormData(form)));
    form.reset();
    await loadWanted();
  } finally { button.disabled = false; }
}));
