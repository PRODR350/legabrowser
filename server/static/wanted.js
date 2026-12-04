'use strict';
/* Packs voulus : une liste tenue à la main. Les liens s'ouvrent chez l'utilisateur, qui télécharge
   lui-même puis importe. Utilise les fonctions de `app.js`. */
const wishes = { no: 0 };

async function loadWanted() {
  const no = ++wishes.no;
  const list = await api('/api/wanted');
  if (no !== wishes.no) return;
  const missing = list.filter((w) => !w.pack).length;
  $('#wanted-count').textContent = list.length ? `${plural(missing, 'manquant')} · ${list.length - missing} sur le serveur` : '';
  $('#wanted').replaceChildren(...(list.length ? list.map(wantedRow) : [h('div', { className: 'empty' }, 'Aucun pack dans ta liste.')]));
}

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
  $('#upload-form').elements.namedItem('name').value = name;
}

function wantedRow(w) {
  const detail = [w.pack && w.pack.name !== w.name && `Pack « ${w.pack.name} »`, w.link || 'Sans lien'].filter(Boolean).join(' · ');
  return h('div', { className: 'wanted' },
    h('div', { style: 'min-width:0' },
      h('div', { className: 'title', title: w.name }, w.name),
      h('div', { className: 'sub', title: w.link }, detail)),
    h('span', { className: `state-pill s-${w.pack ? 'done' : 'wip'}` }, w.pack ? 'Sur le serveur' : 'Manquant'),
    h('div', { className: 'row' },
      wantedLink(w.link),
      w.pack
        ? h('button', { type: 'button', className: 'mini', onclick: () => openPack(w.pack.id) }, 'Voir')
        : h('button', { type: 'button', className: 'mini', onclick: () => importWanted(w.name) }, 'Importer'),
      h('button', { type: 'button', className: 'mini', title: 'Retirer de la liste', onclick: guard(async () => {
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
