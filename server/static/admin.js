'use strict';
/* ---------- personnalisation du service, compte et administration ---------- */
(() => {
  const when = (t) => (t ? new Date(t * 1000).toLocaleString('fr-FR', { dateStyle: 'short', timeStyle: 'short' }) : 'jamais');
  const ROLE_NAMES = { admin: 'Administrateur', editor: 'Éditeur', member: 'Membre', reader: 'Lecteur' };
  const ROLE_OPTIONS = Object.entries(ROLE_NAMES);
  const button = (label, onclick, props) => h('button', { type: 'button', onclick: guard(onclick), ...props }, label);
  const panel = (title, ...children) => h('div', { className: 'panel wide' }, title && h('h3', {}, title), ...children);
  const badge = (text, kind = '') => h('span', { className: `chip ${kind}` }, text);
  const table = (heads, rows, empty = 'Rien à afficher.') => (rows.length
    ? h('div', { className: 'scroll' }, h('table', { className: 'grid' },
      h('thead', {}, h('tr', {}, heads.map((x) => h('th', {}, x)))),
      h('tbody', {}, rows.map((cells) => h('tr', {}, cells.map((c) => h('td', {}, c)))))))
    : h('p', { className: 'dim' }, empty));
  const checkbox = (label, checked, props) => h('label', { className: 'check' }, h('input', { type: 'checkbox', checked, ...props }), label);
  // Une fenêtre ouverte depuis la validation d'une autre attend que celle-ci soit refermée.
  const later = (fn) => setTimeout(fn, 0);

  /* ---------- identité, annonces et droits ---------- */
  function setTitle(el) {
    el.replaceChildren(...(service.site_name ? [service.site_name] : ['Lega', h('span', {}, 'Browser')]));
  }

  function announce() {
    let seen = localStorage.getItem('lb-seen-announce');
    const box = $('#announce');
    const lines = [];
    if (me && service.maintenance) {
      lines.push(h('div', { className: 'notice warn' }, service.maintenance_message || 'Maintenance en cours : les modifications sont suspendues.'));
    }
    if (me && service.announcement && seen !== service.announcement) {
      const line = h('div', { className: `notice ${service.announcement_level}` }, h('span', {}, service.announcement),
        h('button', { type: 'button', className: 'mini', title: 'Masquer', onclick: () => {
          localStorage.setItem('lb-seen-announce', service.announcement);
          line.remove();
        } }, '×'));
      lines.push(line);
    }
    box.replaceChildren(...lines);
  }

  window.applyService = () => {
    document.title = service.site_name || 'LegaBrowser';
    setTitle($('#brand b'));
    setTitle($('#auth-title'));
    houseAccent = service.accent || '';
    applyLook();
    announce();
    if (!me) return;
    const off = service.modules_off || [];
    for (const m of ['beat', 'artists', 'wanted']) $(`#nav [data-view=${m}]`).hidden = off.includes(m);
    $$('[data-go]').forEach((b) => (b.hidden = off.includes(b.dataset.go)));
    $('#nav [data-view=import]').hidden = !can('upload');
    const manage = $('#nav [data-view=admin]');
    manage.hidden = !(me.is_admin || can('edit_all'));
    manage.lastChild.textContent = me.is_admin ? 'Admin' : 'Étiquetage';
    manage.title = me.is_admin ? 'Administration' : 'Étiquetage';
    $('#rescan').hidden = !can('scan');
    const visibility = $('#upload-options').elements.namedItem('visibility');
    if (!localStorage.getItem('import-options')) visibility.value = service.default_visibility;
    visibility.options[0].disabled = !can('share');
    if (!can('share')) visibility.value = 'private';
    showOptions();
  };

  async function refreshService() {
    const info = await api('/api/auth/me');
    if (!info.user) return showAuth();
    me = info.user;
    service = info.service;
    applyService();
  }

  /* ---------- mon compte ---------- */
  window.loadAccount = async () => {
    $('#account-role').textContent = `Connecté en tant que ${me.username} (${ROLE_NAMES[me.role] || me.role}).`;
    const list = await api('/api/auth/sessions');
    $('#sessions').replaceChildren(...list.map((s) => h('li', {},
      h('div', {}, h('b', {}, s.kind === 'device' ? 'Application Windows' : 'Navigateur'), s.current && badge('cet appareil'),
        h('small', { className: 'dim', title: s.agent }, [s.ip, `actif ${when(s.last_seen || s.created_at)}`, `expire ${when(s.expires)}`].filter(Boolean).join(' · '))),
      !s.current && button('Déconnecter', async () => { await api(`/api/auth/sessions/${s.id}`, 'DELETE'); await loadAccount(); }))));
  };

  $('#password-form').addEventListener('submit', guard(async (e) => {
    e.preventDefault();
    const f = e.target;
    await api('/api/auth/password', 'POST', { current: f.elements.namedItem('current').value, password: f.elements.namedItem('password').value });
    f.reset();
    toast('Mot de passe changé, les autres appareils sont déconnectés');
    if (native) await linkDevice();
    await loadAccount();
  }));

  /* ---------- réglages du service ---------- */
  function control(spec, value) {
    if (spec.type === 'check') {
      const box = h('input', { type: 'checkbox', checked: value });
      return { el: h('label', { className: 'check' }, box, spec.label), read: () => box.checked };
    }
    if (spec.type === 'modules') {
      const boxes = spec.options.map(([key, label]) => [key, h('input', { type: 'checkbox', checked: !value.includes(key) }), label]);
      return {
        el: h('div', { className: 'setting' }, h('span', {}, spec.label), boxes.map(([, box, label]) => h('label', { className: 'check' }, box, label))),
        read: () => boxes.filter((b) => !b[1].checked).map((b) => b[0]),
      };
    }
    if (spec.type === 'color') {
      let chosen = value;
      const picker = h('input', { type: 'color', value: value || '#8b6cff', oninput: () => { chosen = picker.value; state.textContent = chosen; } });
      const state = h('code', {}, value || 'd’origine');
      const clear = h('button', { type: 'button', onclick: () => { chosen = ''; state.textContent = 'd’origine'; } }, 'D’origine');
      return { el: h('div', { className: 'setting' }, h('span', {}, spec.label), h('div', { className: 'row' }, picker, state, clear)), read: () => chosen };
    }
    const el = spec.type === 'choice' ? choice(spec.key, spec.options, value)
      : spec.type === 'area' ? h('textarea', { value, rows: spec.rows || 3, placeholder: spec.placeholder || '' })
      : h('input', { value: String(value), type: spec.type || 'text', min: spec.type === 'number' ? spec.min ?? 0 : undefined, placeholder: spec.placeholder || '' });
    return {
      el: h('label', { className: 'setting' }, h('span', {}, spec.label), el, spec.hint && h('small', { className: 'dim' }, spec.hint)),
      read: () => (spec.type === 'number' ? Math.max(0, Math.round(Number(el.value) || 0)) : el.value),
    };
  }

  function settingsForm(title, help, current, specs) {
    const controls = specs.map((s) => [s.key, control(s, current[s.key])]);
    return h('form', { className: 'panel wide', onsubmit: guard(async (e) => {
      e.preventDefault();
      await api('/api/admin/settings', 'PUT', Object.fromEntries(controls.map(([key, c]) => [key, c.read()])));
      await refreshService();
      toast('Réglages enregistrés');
      await loadAdmin();
    }) }, h('h3', {}, title), help && h('p', {}, help), controls.map((c) => c[1].el),
    h('div', { className: 'row' }, h('button', { type: 'submit', className: 'primary' }, 'Enregistrer')));
  }

  async function security() {
    const data = await api('/api/admin/settings');
    const s = data.settings;
    const server = data.server.registration ? 'ouvertes' : 'fermées';
    return [
      settingsForm('Inscriptions', 'Qui peut créer un compte, et avec quels droits.', s, [
        { key: 'registration', label: 'Inscriptions', type: 'choice', options: [['', `Selon le serveur (${server})`], ['open', 'Ouvertes'], ['invite', 'Sur invitation seulement'], ['approval', 'À valider par un administrateur'], ['closed', 'Fermées']] },
        { key: 'default_role', label: 'Rôle des nouveaux comptes', type: 'choice', options: ROLE_OPTIONS.slice(1) },
        { key: 'password_min', label: 'Longueur minimale des mots de passe', type: 'number', min: 8 },
        { key: 'password_mixed', label: 'Exiger au moins une lettre et un chiffre', type: 'check' },
      ]),
      settingsForm('Connexions', 'Durées de session et protection contre les essais répétés.', s, [
        { key: 'session_days', label: 'Durée d’une session dans le navigateur (jours)', type: 'number', min: 1 },
        { key: 'device_days', label: 'Durée d’une session de l’application Windows (jours)', type: 'number', min: 1 },
        { key: 'max_sessions', label: 'Navigateurs connectés en même temps par compte', type: 'number', hint: '0 : sans limite' },
        { key: 'lockout_tries', label: 'Essais ratés avant blocage', type: 'number', hint: '0 : jamais de blocage' },
        { key: 'lockout_minutes', label: 'Durée du blocage (minutes)', type: 'number', min: 1 },
      ]),
      settingsForm('Réseau', `Ton adresse actuelle : ${data.your_ip || 'inconnue'}. La machine du serveur reste toujours admise ; en secours, la variable LS_IGNORE_IP_RULES=1 ignore la liste.${data.ip_rules_ignored ? ' Elle est active : la liste n’est pas appliquée.' : ''}`, s, [
        { key: 'ip_allow', label: 'Adresses et réseaux autorisés', type: 'area', rows: 4, placeholder: '192.168.1.0/24\n10.242.0.0/16', hint: 'Un par ligne ; vide : tout le monde' },
        { key: 'trust_proxy', label: 'Le serveur est derrière un proxy local (lire X-Forwarded-For)', type: 'check' },
      ]),
      settingsForm('Journal', 'Connexions, imports et actions d’administration.', s, [
        { key: 'audit_days', label: 'Conservation (jours)', type: 'number', min: 1 },
        { key: 'audit_downloads', label: 'Noter aussi chaque téléchargement', type: 'check' },
      ]),
    ];
  }

  async function look() {
    const data = await api('/api/admin/settings');
    return [settingsForm('Personnalisation', 'Ce que voient tous les comptes. Chacun garde la main sur ses propres préférences.', data.settings, [
      { key: 'site_name', label: 'Nom du service', placeholder: 'LegaBrowser' },
      { key: 'welcome', label: 'Message sur la page de connexion', type: 'area' },
      { key: 'announcement', label: 'Annonce affichée à tous les comptes', type: 'area' },
      { key: 'announcement_level', label: 'Ton de l’annonce', type: 'choice', options: [['info', 'Information'], ['warn', 'Avertissement']] },
      { key: 'accent', label: 'Couleur proposée', type: 'color' },
      { key: 'start_page', label: 'Page d’ouverture proposée', type: 'choice', options: [['', 'Accueil'], ['explore', 'Explorer'], ['packs', 'Packs'], ['favorites', 'Favoris'], ['recent', 'Récents'], ['mine', 'Mes imports'], ['artists', 'Artistes'], ['wanted', 'Packs voulus'], ['beat', 'Rythme']] },
      { key: 'modules_off', label: 'Pages activées', type: 'modules', options: data.modules },
    ])];
  }

  async function imports() {
    const data = await api('/api/admin/settings');
    return [
      settingsForm('Imports', '', data.settings, [
        { key: 'max_upload_mb', label: 'Taille maximale d’un envoi (Mo)', type: 'number', hint: `0 : la limite du serveur (${data.server.max_upload_mb} Mo)` },
        { key: 'quota_mb', label: 'Place par compte pour ses imports (Mo)', type: 'number', hint: '0 : sans limite ; réglable compte par compte' },
        { key: 'default_visibility', label: 'Visibilité proposée', type: 'choice', options: [['shared', 'Partagé'], ['private', 'Privé']] },
        { key: 'blocked_ext', label: 'Extensions écartées', placeholder: 'mid fxp zip' },
        { key: 'merge_others', label: 'Un import peut compléter le pack partagé d’un autre compte', type: 'check' },
        { key: 'library_host_path', label: 'Chemin du dossier principal sur la machine du serveur', placeholder: '/DATA/Media/Samples', hint: 'Avec Docker : la source du volume /library. Sert à montrer où chaque pack est rangé ; vide : le chemin vu par le serveur.' },
      ]),
      settingsForm('Téléchargements', 'Les administrateurs ne sont pas limités.', data.settings, [
        { key: 'zip_downloads', label: 'Autoriser les exports ZIP de packs et de collections', type: 'check' },
        { key: 'max_zip_mb', label: 'Taille maximale d’un export ZIP (Mo)', type: 'number', hint: '0 : sans limite' },
      ]),
    ];
  }

  async function upkeep() {
    const data = await api('/api/admin/settings');
    const run = (label, action, warning) => button(label, async () => {
      if (warning && !confirm(warning)) return;
      const done = await api('/api/admin/maintenance', 'POST', { action });
      toast(done.message);
      watchScan();
    });
    return [
      settingsForm('Service', '', data.settings, [
        { key: 'maintenance', label: 'Mode maintenance : lecture seule pour les comptes non administrateurs', type: 'check' },
        { key: 'maintenance_message', label: 'Message de maintenance', type: 'area' },
        { key: 'rescan_minutes', label: 'Analyser le dossier principal toutes les… (minutes)', type: 'number', hint: '0 : seulement à la demande' },
        { key: 'preview_days', label: 'Garder les écoutes converties (jours)', type: 'number', hint: '0 : sans limite de durée ; cache limité à 512 Mo' },
      ]),
      panel('Entretien', h('div', { className: 'row' },
        run('Analyser le dossier', 'rescan'),
        run('Retirer les fichiers disparus', 'prune', 'Retirer de l’index tous les fichiers absents du dossier, même s’il paraît vide ?'),
        run('Réessayer les fichiers en erreur', 'retry'),
        run('Recalculer les genres détectés', 'genres'),
        run('Compacter la base', 'vacuum'),
        run('Vider les écoutes converties', 'previews', 'Effacer les écoutes converties ? Elles seront refaites à la demande.'),
        run('Effacer sessions échues et vieux journal', 'purge'),
        run('Lever les blocages de connexion', 'unlock'),
        run('Déconnecter tous les autres appareils', 'logout_all', 'Déconnecter tous les appareils sauf celui-ci ?'))),
      foreignProjects(),
      panel('Sauvegarde', h('p', {}, 'Copie de la base : comptes, classement, favoris, collections et réglages, sans les fichiers audio. Elle contient les empreintes des mots de passe : garde-la en lieu sûr.'),
        h('div', { className: 'row' }, h('a', { className: 'button', href: '/api/admin/backup', download: '' }, 'Télécharger la base'))),
    ];
  }

  // La liste exacte d'abord ; l'effacement ne suit que la confirmation.
  function foreignProjects() {
    const list = h('div', { style: 'margin-top:8px' });
    let mode = '';
    const search = async (software = mode) => {
      mode = software;
      list.replaceChildren(h('p', { className: 'dim' }, 'Recherche…'));
      const found = await api(`/api/admin/foreign-projects${mode ? `?software=${mode}` : ''}`).catch((e) => { list.replaceChildren(); throw e; });
      if (!found.length) return list.replaceChildren(h('p', {}, mode ? 'Aucun projet Ableton .als.' : 'Aucun projet d’un autre logiciel.'));
      const chosen = new Set(found.map((f) => f.id));
      const weight = () => found.filter((f) => chosen.has(f.id)).reduce((n, f) => n + f.size, 0);
      const remove = button('', async () => {
        if (!confirm(`Supprimer définitivement ${plural(chosen.size, 'fichier')} (${fmtSize(weight())}) du serveur ? Il n’y a ni corbeille ni retour en arrière.`)) return;
        const done = await api('/api/admin/foreign-projects', 'POST', { ids: [...chosen] });
        toast(plural(done.removed, 'projet supprimé', 'projets supprimés'));
        await libraryChanged();
        await search();
        if (done.failed.length) list.prepend(h('p', { className: 'notice warn' }, `Impossible à supprimer : ${done.failed.join(' ; ')}`));
      }, { className: 'danger' });
      const count = () => {
        remove.textContent = `Supprimer ${plural(chosen.size, 'fichier coché', 'fichiers cochés')} · ${fmtSize(weight())}`;
        remove.disabled = !chosen.size;
      };
      const boxes = found.map((f) => {
        const box = h('input', { type: 'checkbox', checked: true, onchange: () => { box.checked ? chosen.add(f.id) : chosen.delete(f.id); count(); } });
        return [box, f.id, h('label', { className: 'check' }, box, h('span', {}, h('b', {}, f.path.split('/').pop()),
          h('small', { className: 'dim block' }, [f.pack, f.owner, fmtSize(f.size), f.inside && `contient ${f.inside}`, f.path].filter(Boolean).join(' · '))))];
      });
      const all = (checked) => () => {
        for (const [box, id] of boxes) { box.checked = checked; checked ? chosen.add(id) : chosen.delete(id); }
        count();
      };
      count();
      list.replaceChildren(h('div', { className: 'row' }, button('Tout cocher', all(true)), button('Tout décocher', all(false))),
        h('div', { className: 'pick-list' }, ...boxes.map((b) => b[2])), h('div', { className: 'row' }, remove));
    };
    return panel('Projets d’autres logiciels',
      h('p', {}, 'Cherche les projets Ableton, Cubase, Reaper, Pro Tools, Studio One, Bitwig, Reason ou Maschine, et les ZIP ou RAR qui n’emballent qu’un tel projet. Les projets FL Studio, leurs ZIP et les sons rangés à côté restent. Rien n’est effacé avant ta confirmation.'),
      h('div', { className: 'row' }, button('Chercher tous les projets', () => search('')),
        button('Chercher les projets Ableton .als', () => search('ableton'))), list);
  }

  async function overview() {
    const [o, tagging] = await Promise.all([api('/api/admin/overview'), api('/api/admin/packs')]);
    const tile = (value, label, kind = '') => h('div', { className: `tile ${kind}` }, h('b', {}, String(value)), h('small', {}, label));
    const jump = (key, label) => {
      const n = tagging.packs.filter(MISSING[key][1]).length;
      return button(`${label} : ${n}`, async () => { filter.missing = key; tab = 'packs'; await loadAdmin(); }, { disabled: !n });
    };
    return [
      h('div', { className: 'tiles' },
        tile(o.users, 'comptes'), tile(o.pending, 'à valider', o.pending ? 'warn' : ''), tile(o.sessions, 'sessions ouvertes'),
        tile(o.packs, 'packs'), tile(o.samples, 'fichiers'), tile(fmtSize(o.uploads), 'packs importés'),
        tile(fmtSize(o.library), 'dossier principal'), tile(fmtSize(o.preview), 'écoutes converties'), tile(fmtSize(o.database), 'base'),
        tile(o.failed_logins, 'connexions ratées (24 h)', o.failed_logins > 20 ? 'warn' : ''), tile(o.errors, 'fichiers illisibles')),
      panel('À ranger', h('div', { className: 'row' }, jump('genre', 'Packs sans genre'), jump('maker', 'Sans constructeur'), jump('tags', 'Sans mots-clés'))),
    ];
  }

  /* ---------- comptes ---------- */
  function newUser() {
    dialog('Nouveau compte', [
      field('Pseudo', input('username', '', { required: true })),
      field('Mot de passe', input('password', '', { type: 'password', required: true, autocomplete: 'new-password' })),
      field('Rôle', choice('role', ROLE_OPTIONS, 'member')),
    ], async (d) => {
      await api('/api/admin/users', 'POST', Object.fromEntries(d));
      await loadAdmin();
    }, 'Créer');
  }

  function copy(el) {
    el.select();
    // Le presse-papiers moderne manque hors HTTPS.
    if (navigator.clipboard) return navigator.clipboard.writeText(el.value);
    document.execCommand('copy');
  }

  function newInvite() {
    dialog('Créer une invitation', [
      field('Rôle donné', choice('role', ROLE_OPTIONS.slice(1), 'member')),
      field('Nombre d’utilisations', input('uses', '1', { type: 'number', min: 1 })),
      field('Valable (jours, 0 : sans limite)', input('days', '7', { type: 'number', min: 0 })),
      field('Pour mémoire', input('note', '')),
    ], async (d) => {
      const made = await api('/api/admin/invites', 'POST', { role: d.get('role'), uses: Number(d.get('uses')), days: Number(d.get('days')), note: d.get('note') });
      await loadAdmin();
      later(() => {
        const code = input('code', made.code, { readOnly: true });
        dialog('Code d’invitation', [h('p', {}, 'Il n’est montré qu’une fois. À saisir sur la page de connexion avec « Créer un compte ».'), code],
          async () => { await copy(code); toast('Code copié'); }, 'Copier', 'Fermer');
      });
    }, 'Créer');
  }

  function rights(u, data) {
    const state = (p) => (u.grants.includes(p) ? 'yes' : u.denies.includes(p) ? 'no' : '');
    dialog(`Droits de ${u.username}`, [
      field('Place pour ses imports (Mo ; 0 : réglage général, -1 : sans limite)', input('quota', String(u.quota_mb), { type: 'number', min: -1 })),
      field('Note', input('note', u.note)),
      ...(u.role === 'admin' ? [h('p', { className: 'dim' }, 'Un administrateur a toutes les permissions.')]
        : data.perms.map(([p, label]) => field(label, choice(`perm:${p}`, [['', 'Selon le rôle'], ['yes', 'Toujours autorisé'], ['no', 'Toujours refusé']], state(p))))),
    ], async (d) => {
      const picked = (v) => data.perms.map((p) => p[0]).filter((p) => d.get(`perm:${p}`) === v);
      const change = { quota_mb: Number(d.get('quota')) || 0, note: d.get('note') };
      if (u.role !== 'admin') Object.assign(change, { grants: picked('yes'), denies: picked('no') });
      await api(`/api/admin/users/${u.id}`, 'PATCH', change);
      await loadAdmin();
    });
  }

  function resetPassword(u) {
    dialog(`Nouveau mot de passe pour ${u.username}`, [field('Mot de passe', input('password', '', { type: 'password', required: true, autocomplete: 'new-password' }))], async (d) => {
      await api(`/api/admin/users/${u.id}`, 'PATCH', { password: d.get('password') });
      toast('Mot de passe changé, ses appareils sont déconnectés');
      await loadAdmin();
    });
  }

  async function users() {
    const [{ users: list, me: mine }, invites, data] = await Promise.all([api('/api/admin/users'), api('/api/admin/invites'), api('/api/admin/settings')]);
    const change = async (u, body) => { await api(`/api/admin/users/${u.id}`, 'PATCH', body); await loadAdmin(); };
    const rows = list.map((u) => {
      const self = u.id === mine;
      const role = choice('role', ROLE_OPTIONS, u.role);
      role.disabled = self;
      role.onchange = guard(async () => { try { await change(u, { role: role.value }); } catch (e) { role.value = u.role; throw e; } });
      return [
        h('div', { title: u.note }, h('b', {}, u.username), ' ', self && badge('toi'), u.pending && badge('à valider', 'warn'), u.disabled && badge('désactivé', 'bad'),
          (u.grants.length > 0 || u.denies.length > 0) && badge('droits ajustés'), h('small', { className: 'dim block' }, `créé le ${when(u.created_at)}`)),
        role,
        h('span', { className: 'dim' }, when(u.last_seen)),
        h('span', { className: 'dim' }, `${plural(u.packs, 'pack')} · ${fmtSize(u.used)}`),
        h('div', { className: 'row' },
          u.pending && button('Valider', () => change(u, { approve: true }), { className: 'primary' }),
          button('Droits', () => rights(u, data)),
          button('Mot de passe', () => resetPassword(u)),
          !self && u.sessions > 0 && button('Déconnecter', async () => { await api(`/api/admin/users/${u.id}/sessions`, 'DELETE'); await loadAdmin(); }),
          !self && button(u.disabled ? 'Réactiver' : 'Désactiver', () => change(u, { disabled: !u.disabled })),
          !self && button('Supprimer', async () => {
            if (!confirm(`Supprimer le compte « ${u.username} » ? Ses favoris et collections sont effacés ; ses packs te reviennent.`)) return;
            await api(`/api/admin/users/${u.id}`, 'DELETE');
            await loadAdmin();
          }, { className: 'danger' })),
      ];
    });
    return [
      h('div', { className: 'row bar' }, button('Nouveau compte', newUser, { className: 'primary' }), button('Créer une invitation', newInvite)),
      panel('Comptes', table(['Compte', 'Rôle', 'Dernière activité', 'Imports', ''], rows)),
      panel('Invitations', table(['Rôle', 'Restant', 'Expire', 'Note', ''], invites.map((i) => [
        ROLE_NAMES[i.role], String(i.uses), i.expires ? when(i.expires) : 'jamais', i.note,
        button('Retirer', async () => { await api(`/api/admin/invites/${i.id}`, 'DELETE'); await loadAdmin(); }),
      ]), 'Aucune invitation.')),
    ];
  }

  async function roles() {
    const data = await api('/api/admin/settings');
    const boxes = Object.fromEntries(data.roles.map((r) => [r.key, data.perms.map(([p]) => [p, h('input', { type: 'checkbox', checked: r.perms.includes(p), 'aria-label': `${r.label} : ${p}` })])]));
    const rows = data.perms.map(([, label], i) => [label, h('input', { type: 'checkbox', checked: true, disabled: true }), ...data.roles.map((r) => boxes[r.key][i][1])]);
    const save = async (next) => { await api('/api/admin/settings', 'PUT', { roles: next }); await refreshService(); toast('Rôles enregistrés'); await loadAdmin(); };
    return [panel('Permissions par rôle', h('p', {}, 'Les exceptions d’un compte précis se règlent dans « Comptes », bouton « Droits ».'),
      table(['Permission', 'Administrateur', ...data.roles.map((r) => r.label)], rows),
      h('div', { className: 'row' },
        button('Enregistrer', () => save(Object.fromEntries(data.roles.map((r) => [r.key, boxes[r.key].filter((b) => b[1].checked).map((b) => b[0])]))), { className: 'primary' }),
        button('Rétablir les rôles d’origine', () => save({}))))];
  }

  /* ---------- étiquetage des packs ---------- */
  const MISSING = {
    all: ['Tous les packs', () => true],
    todo: ['À compléter', (p) => (!p.genre && !p.genres.length) || !p.maker || !p.tagged],
    genre: ['Sans genre', (p) => !p.genre && !p.genres.length],
    typed: ['Genre non saisi', (p) => !p.genre],
    maker: ['Sans constructeur', (p) => !p.maker],
    vendor: ['Constructeur non enregistré', (p) => !p.vendor],
    tags: ['Sans mots-clés', (p) => !p.tagged],
  };
  const filter = { q: '', missing: 'todo' };
  const picked = new Set();

  const libraryChanged = () => Promise.all([loadPacks(), loadFacets(), loadTree()]);

  /* ---------- écoute d'un pack, pour reconnaître son genre ---------- */
  const EARS = [
    ['loop', 'Boucles', { family: 'audio', kind: 'loop' }],
    ['all', 'Tous les sons', { family: 'audio' }],
    ['oneshot', 'One-shots', { family: 'audio', kind: 'oneshot' }],
    ['midi', 'MIDI', { family: 'midi' }],
  ];
  let ear = null; // le pack écouté

  function listener(pack, after) {
    let list = [], mode = 'loop', asked = 0;
    const found = h('div', { className: 'ear-list' });
    const info = h('small', { className: 'dim' });
    const modes = EARS.map(([id, label]) => h('button', { type: 'button', className: 'mini', onclick: guard(() => load([id])) }, label));
    const query = (params) => api(`/api/samples?${new URLSearchParams({ pack: pack.id, sort: 'random', seed: String(Math.floor(Math.random() * 1e5)), limit: '30', ...params })}`);
    const place = (s) => s.rel_path.split('/').slice(0, -1).slice(-2).join(' / ');
    const mark = () => found.querySelectorAll('[data-id]').forEach((b) => b.classList.toggle('on', Number(b.dataset.id) === current?.id));
    // Essaie les familles dans l'ordre donné et garde la première qui contient quelque chose.
    async function load(wanted) {
      const turn = ++asked;
      let answer = { total: 0, items: [] };
      for (const id of wanted) {
        mode = id;
        answer = await query(EARS.find((e) => e[0] === id)[2]);
        if (turn !== asked) return;
        if (answer.total) break;
      }
      modes.forEach((b, i) => b.classList.toggle('on', EARS[i][0] === mode && (answer.total > 0 || wanted.length === 1)));
      list = answer.items.filter(playableFile);
      if (list.length) {
        info.textContent = `${list.length} au hasard sur ${answer.total} · ↑ ↓ pour passer de l’un à l’autre, Espace pour la pause`;
        found.replaceChildren(...list.map((s) => h('button', { type: 'button', 'data-id': s.id, title: s.rel_path, onclick: () => playSample(s, list) },
          h('b', {}, s.name), h('small', { className: 'dim' }, [place(s), s.bpm && `${fmtBpm(s.bpm)} BPM`, s.key].filter(Boolean).join(' · ')))));
        playSample(list[0], list);
        return mark();
      }
      if (wanted.length === 1) {
        info.textContent = 'Rien de ce type dans ce pack.';
        return found.replaceChildren();
      }
      const others = await query({ sort: 'pack' });
      if (turn !== asked) return;
      info.textContent = `Rien à écouter : ${plural(others.total, 'fichier')} (presets, projets…). Leurs noms aident à reconnaître le genre.`;
      found.replaceChildren(...others.items.map((s) => h('div', { title: s.rel_path }, h('b', {}, s.name), h('small', { className: 'dim' }, [place(s), `.${s.ext}`].filter(Boolean).join(' · ')))));
    }
    const stop = () => { if (list.some((s) => s.id === current?.id)) deck.pause(); };
    const genre = h('input', { placeholder: 'Genre (ex : Trap, Drill)', list: 'genre-list', value: pack.genre || pack.genres.join(', '), 'aria-label': 'Genre du pack' });
    const words = h('input', { placeholder: 'Mots-clés à ajouter (virgules)', 'aria-label': 'Mots-clés à ajouter' });
    async function keep(next) {
      const change = {};
      const value = genre.value.trim();
      if (value && value !== pack.genre) change.genre = value;
      const add = words.value.split(',').map((x) => x.trim()).filter(Boolean);
      if (add.length) change.add_tags = add;
      if (Object.keys(change).length) {
        await api('/api/admin/packs/bulk', 'POST', { ids: [pack.id], ...change });
        if (change.genre) pack.genre = change.genre;
        if (add.length) {
          pack.tags = [...new Set([...add.map((x) => x.toLowerCase()), ...pack.tags])].slice(0, 8);
          pack.tagged = pack.count;
          words.value = '';
        }
        toast(`${pack.name} : étiqueté`);
        guard(libraryChanged)();
      } else if (!next) return toast('Rien à enregistrer');
      await after(next);
    }
    for (const field of [genre, words]) field.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); guard(keep)(true); } };
    const el = h('div', { className: 'ear' },
      h('div', { className: 'row' }, ...modes, button('Autres au hasard', () => load([mode]), { className: 'mini' })),
      info, found,
      h('div', { className: 'ear-tag' }, genre, words,
        button('Enregistrer et pack suivant', () => keep(true), { className: 'primary' }),
        button('Enregistrer', () => keep(false))));
    return {
      pack, el, mark, stop,
      start: () => load(['loop', 'all', 'midi']),
      move(d) {
        const at = list.findIndex((s) => s.id === current?.id);
        const next = list[at < 0 ? 0 : at + d];
        if (next) playSample(next, list);
      },
    };
  }

  new MutationObserver(() => ear?.mark()).observe($('#now'), { childList: true });
  // Les flèches parcourent le pack écouté plutôt que la liste cachée de l'explorateur.
  window.addEventListener('keydown', (e) => {
    if (view !== 'admin' || !ear?.el.isConnected || $('#dialog').open || e.ctrlKey || e.metaKey || e.altKey || e.target.closest?.('input,textarea,select')) return;
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    e.stopImmediatePropagation();
    ear.move(e.key === 'ArrowDown' ? 1 : -1);
  }, true);

  async function tagging() {
    ear = null;
    const [data, listed] = await Promise.all([api('/api/admin/packs'), api('/api/packs')]);
    const places = new Map(listed.map((p) => [p.id, p]));
    const owners = me.is_admin ? (await api('/api/admin/users')).users : [];
    const known = new Set(data.packs.map((p) => p.id));
    for (const id of picked) if (!known.has(id)) picked.delete(id);
    const count = h('b', {});
    const body = h('div', {});
    const fields = {
      genre: h('input', { placeholder: 'Genre (ex : Trap, Drill)', list: 'genre-list' }),
      vendor: h('input', { placeholder: 'Constructeur / vendeur', list: 'vendor-list' }),
      add: h('input', { placeholder: 'Mots-clés à ajouter (virgules)' }),
      remove: h('input', { placeholder: 'Mots-clés à retirer' }),
      visibility: me.is_admin && choice('visibility', [['', 'Visibilité inchangée'], ['shared', 'Partagé'], ['private', 'Privé']], ''),
      owner: me.is_admin && choice('owner', [['', 'Propriétaire inchangé'], ...owners.map((u) => [String(u.id), u.username])], ''),
    };
    const split = (s) => s.split(',').map((t) => t.trim()).filter(Boolean);
    async function send(change) {
      if (!picked.size) return toast('Coche au moins un pack');
      const done = await api('/api/admin/packs/bulk', 'POST', { ids: [...picked], ...change });
      toast(`${plural(done.updated, 'pack mis à jour', 'packs mis à jour')}${done.files ? `, ${plural(done.files, 'fichier étiqueté', 'fichiers étiquetés')}` : ''}${change.infer_samples ? `, ${plural(done.classified, 'sample reclassé', 'samples reclassés')}` : ''}`);
      await libraryChanged();
      await loadAdmin();
    }
    async function uploadCover(pack, file) {
      if (!file) return;
      const response = await fetch(`/api/admin/packs/${pack.id}/cover`, { method: 'PUT', body: file, headers: { 'Content-Type': file.type || 'application/octet-stream' } });
      const result = await response.json().catch(() => null);
      if (!response.ok) {
        if (response.status === 401 && me) showAuth();
        throw new Error(result?.error || `Erreur ${response.status}`);
      }
      answers.clear();
      coverRevision.set(pack.id, Date.now());
      toast(`${pack.name} : cover enregistrée à la racine du pack`);
      await libraryChanged();
      await loadAdmin();
    }
    const apply = async () => {
      const change = {};
      if (fields.genre.value.trim()) change.genre = fields.genre.value.trim();
      if (fields.vendor.value.trim()) change.vendor = fields.vendor.value.trim();
      if (split(fields.add.value).length) change.add_tags = split(fields.add.value);
      if (split(fields.remove.value).length) change.remove_tags = split(fields.remove.value);
      if (fields.visibility && fields.visibility.value) change.visibility = fields.visibility.value;
      if (fields.owner && fields.owner.value) change.owner = Number(fields.owner.value);
      if (!Object.keys(change).length) return toast('Rien à appliquer : remplis un champ');
      await send(change);
    };
    const edit = async (id) => {
      const full = (await api('/api/packs')).find((p) => p.id === id);
      editPack(full, () => loadAdmin());
    };
    let shown = [];
    function listen(p) {
      ear?.stop();
      if (ear?.pack.id === p.id) {
        ear = null;
        return draw();
      }
      ear = listener(p, (next) => {
        const following = next && shown[shown.findIndex((x) => x.id === p.id) + 1];
        if (following) return listen(following);
        if (next) toast('C’était le dernier pack de la liste');
        draw();
      });
      draw();
      ear.el.scrollIntoView({ block: 'nearest' });
      return ear.start();
    }
    function draw() {
      const q = filter.q.trim().toLowerCase();
      shown = data.packs.filter((p) => MISSING[filter.missing][1](p)
        && (!q || [p.name, p.genre, p.maker, p.owner || '', ...p.tags].join(' ').toLowerCase().includes(q)));
      const total = () => (count.textContent = `${plural(shown.length, 'pack affiché', 'packs affichés')} · ${plural(picked.size, 'coché')}`);
      const boxes = [];
      const all = h('input', { type: 'checkbox', 'aria-label': 'Tout cocher', checked: shown.length > 0 && shown.every((p) => picked.has(p.id)), onchange: () => {
        for (const p of shown) all.checked ? picked.add(p.id) : picked.delete(p.id);
        boxes.forEach((b) => (b.checked = all.checked));
        total();
      } });
      const rows = shown.map((p) => {
        const box = h('input', { type: 'checkbox', checked: picked.has(p.id), 'aria-label': p.name, onchange: () => { box.checked ? picked.add(p.id) : picked.delete(p.id); total(); } });
        const image = h('input', { type: 'file', accept: 'image/jpeg,image/png,image/webp,image/gif,image/bmp', hidden: true, 'aria-label': `Cover de ${p.name}`, onchange: guard(() => uploadCover(p, image.files?.[0])) });
        boxes.push(box);
        return [
          box,
          h('div', { className: 'row nowrap' }, h('span', { className: 'thumb' }, p.cover && coverImage(p.id)), h('span', {}, h('b', {}, p.name), h('small', { className: 'dim block' }, [p.owner || (p.source === 'lib' ? 'dossier principal' : ''), p.visibility === 'private' && 'privé'].filter(Boolean).join(' · ')), packPlace(places.get(p.id)))),
          p.genre ? p.genre : p.genres.length ? h('i', { className: 'dim', title: 'Détecté dans les noms' }, p.genres.join(', ')) : badge('manquant', 'warn'),
          p.vendor ? p.vendor : p.maker ? h('i', { className: 'dim', title: 'Reconnu dans le nom' }, p.maker) : badge('manquant', 'warn'),
          p.tags.length ? h('div', { className: 'tags' }, p.tags.map((t) => badge(t)), h('small', { className: 'dim' }, `${p.tagged}/${p.count}`)) : badge('aucun', 'warn'),
          String(p.count),
          h('div', { className: 'row nowrap' },
            button(ear?.pack.id === p.id ? 'Fermer' : '▶ Écouter', () => listen(p), { className: ear?.pack.id === p.id ? 'primary' : '' }),
            button('Modifier', () => edit(p.id)),
            image, button(p.cover ? 'Changer la cover' : 'Ajouter une cover', () => image.click())),
        ];
      });
      body.replaceChildren(table([all, 'Pack', 'Genre', 'Constructeur', 'Mots-clés', 'Fichiers', ''], rows, 'Aucun pack ne correspond.'));
      const at = shown.findIndex((p) => p.id === ear?.pack.id);
      if (at >= 0) body.querySelectorAll('tbody tr')[at].after(h('tr', {}, h('td', { colSpan: 7 }, ear.el)));
      total();
    }
    const search = h('input', { type: 'search', placeholder: 'Filtrer par nom, genre, constructeur, mot-clé…', value: filter.q, oninput: () => { filter.q = search.value; draw(); } });
    const missing = choice('missing', Object.entries(MISSING).map(([k, v]) => [k, `${v[0]} (${data.packs.filter(v[1]).length})`]), filter.missing);
    missing.onchange = () => { filter.missing = missing.value; draw(); };
    draw();
    return [
      h('datalist', { id: 'genre-list' }, data.genres.map((g) => new Option(g))),
      h('datalist', { id: 'vendor-list' }, data.vendors.map((v) => new Option(v))),
      // Avant le tableau : sous des centaines de packs, ces boutons ne se voient plus.
      me.is_admin && doubleFolders(),
      me.is_admin && compilations(),
      panel('Étiqueter la sélection', h('p', {}, 'Seuls les champs remplis changent. Les mots-clés sont posés sur tous les fichiers des packs cochés.'),
        h('div', { className: 'fields' }, Object.values(fields).filter(Boolean)),
        h('div', { className: 'row' },
          button('Appliquer à la sélection', apply, { className: 'primary' }),
          button('Enregistrer les genres détectés', () => send({ adopt_genre: true })),
          button('Enregistrer les constructeurs reconnus', () => send({ adopt_vendor: true })),
          button('Reclasser les samples depuis noms et dossiers', () => send({ infer_samples: true })))),
      panel('', h('div', { className: 'row bar' }, search, missing), count, body),
    ].filter(Boolean);
  }

  // Dossiers de la racine déjà rangés ailleurs sous le même nom.
  function doubleFolders() {
    const list = h('div', { style: 'margin-top:8px' });
    const search = async () => {
      list.replaceChildren(h('p', { className: 'dim' }, 'Recherche…'));
      const found = await api('/api/admin/doubles').catch((e) => { list.replaceChildren(); throw e; });
      if (!found.length) return list.replaceChildren(h('p', {}, 'Aucun dossier en double à la racine.'));
      const chosen = new Set(found.filter((f) => !f.extra).map((f) => f.name));
      const clean = button('', async () => {
        const picked = found.filter((f) => chosen.has(f.name));
        const moved = picked.reduce((n, f) => n + f.extra, 0);
        if (!confirm(`Nettoyer ${plural(picked.length, 'dossier')} de la racine du serveur ? Les fichiers identiques à ceux de l’autre dossier sont effacés${moved ? `, ${plural(moved, 'autre fichier y est déplacé', 'autres fichiers y sont déplacés')}` : ''}, puis le dossier disparaît. Pas de retour en arrière.`)) return;
        const done = await api('/api/admin/doubles', 'POST', { names: [...chosen] });
        toast(`${plural(done.removed, 'dossier nettoyé', 'dossiers nettoyés')} · ${plural(done.erased, 'doublon effacé', 'doublons effacés')}`);
        await libraryChanged();
        watchScan();
        await search();
        if (done.failed.length) list.prepend(h('p', { className: 'notice warn' }, `Nettoyage interrompu : ${done.failed.join(' ; ')}`));
      }, { className: 'danger' });
      const count = () => {
        const size = found.filter((f) => chosen.has(f.name)).reduce((n, f) => n + f.size, 0);
        clean.textContent = `Nettoyer ${plural(chosen.size, 'dossier coché', 'dossiers cochés')} · ${fmtSize(size)} en double`;
        clean.disabled = !chosen.size;
      };
      const boxes = found.map((f) => {
        const box = h('input', { type: 'checkbox', checked: !f.extra, onchange: () => { box.checked ? chosen.add(f.name) : chosen.delete(f.name); count(); } });
        return [box, f, h('label', { className: 'check' }, box, h('span', {}, h('b', {}, f.name),
          h('small', { className: 'dim block' }, [`gardé dans ${f.into}`, plural(f.same, 'fichier identique', 'fichiers identiques'),
            f.extra ? `${plural(f.extra, 'fichier', 'fichiers')} seulement ici, à déplacer` : 'rien d’autre dedans', f.owner && `importé par ${f.owner}`, fmtSize(f.size)].filter(Boolean).join(' · '))))];
      });
      const all = (checked) => () => {
        for (const [box, f] of boxes) { box.checked = checked; checked ? chosen.add(f.name) : chosen.delete(f.name); }
        count();
      };
      count();
      list.replaceChildren(h('div', { className: 'row' }, button('Tout cocher', all(true)), button('Tout décocher', all(false))),
        h('div', { className: 'pick-list' }, ...boxes.map((b) => b[2])), h('div', { className: 'row' }, clean));
    };
    return panel('Dossiers en double à la racine',
      h('p', {}, 'Cherche les dossiers de la racine du dossier principal déjà présents sous le même nom dans un autre dossier. L’exemplaire de l’autre dossier est gardé. Un fichier n’est effacé que s’il y existe à l’identique ; les autres y sont déplacés. Rien ne bouge avant ta confirmation.'),
      h('div', { className: 'row' }, button('Chercher', search)), list);
  }

  // Dossiers du dossier principal qui contiennent d'autres packs.
  function compilations() {
    const list = h('div', {});
    const search = async () => {
      const found = await api('/api/admin/tidy');
      if (!found.length) return list.replaceChildren(h('p', {}, 'Aucune compilation : chaque pack est à la racine du dossier principal.'));
      const chosen = new Set(found.filter((p) => p.sure).map((p) => p.id));
      const rows = found.map((p) => {
        const box = h('input', { type: 'checkbox', checked: p.sure, onchange: () => { box.checked ? chosen.add(p.id) : chosen.delete(p.id); } });
        const subs = p.subs.map((s) => (s.taken ? `${s.name} (déjà à la racine)` : s.name)).join(', ');
        return h('label', { className: 'check' }, box, h('span', {}, h('b', {}, p.name), h('small', { className: 'dim block' }, [p.genre && `Genre ${p.genre}`, subs].filter(Boolean).join(' · '))));
      });
      list.replaceChildren(...rows, h('div', { className: 'row' }, button('Sortir les packs cochés', async () => {
        if (!chosen.size) return toast('Coche au moins un dossier');
        if (!confirm('Les packs des dossiers cochés remontent à la racine du dossier principal, sur le serveur. Un pack déjà présent à la racine est complété et les fichiers identiques en double sont effacés. Continuer ?')) return;
        const done = await api('/api/admin/tidy', 'POST', { ids: [...chosen] });
        toast(plural(done.moved, 'pack rangé', 'packs rangés'));
        await libraryChanged();
        watchScan();
        await loadAdmin();
      }, { className: 'primary' })));
    };
    return panel('Compilations dans le dossier principal',
      h('p', {}, 'Cherche les dossiers qui contiennent plusieurs packs. Rien ne bouge avant ta confirmation ; vérifie les dossiers cochés.'),
      h('div', { className: 'row' }, button('Chercher', search)), list);
  }

  /* ---------- constructeurs ---------- */
  function vendorDialog(v) {
    dialog(v.id ? 'Modifier le constructeur' : 'Nouveau constructeur', [
      field('Nom', input('name', v.name || '', { required: true })),
      field('Autres noms (virgules) : les packs saisis ainsi sont rattachés', input('aliases', v.aliases || '')),
      field('Site', input('website', v.website || '', { placeholder: 'https://' })),
      field('Note', input('note', v.note || '')),
    ], async (d) => {
      await api(v.id ? `/api/vendors/${v.id}` : '/api/vendors', v.id ? 'PATCH' : 'POST', Object.fromEntries(d));
      await libraryChanged();
      await loadAdmin();
    });
  }

  async function makers() {
    const data = await api('/api/vendors');
    return [
      h('div', { className: 'row bar' }, button('Nouveau constructeur', () => vendorDialog({}), { className: 'primary' })),
      panel('Répertoire', h('p', {}, 'Un constructeur répertorié est reconnu dans le nom des packs, même sans « Constructeur - Pack ».'),
        table(['Nom', 'Autres noms', 'Site', 'Packs', ''], data.vendors.map((v) => [
          h('div', { title: v.note }, h('b', {}, v.name)), v.aliases,
          v.website ? h('a', { href: v.website, target: '_blank', rel: 'noreferrer noopener' }, v.website.replace(/^https?:\/\//, '')) : '',
          String(v.packs),
          h('div', { className: 'row' }, button('Modifier', () => vendorDialog(v)), button('Retirer', async () => {
            if (!confirm(`Retirer la fiche « ${v.name} » ? Les packs gardent le nom saisi.`)) return;
            await api(`/api/vendors/${v.id}`, 'DELETE');
            await loadAdmin();
          })),
        ]), 'Aucun constructeur répertorié.')),
      panel('Trouvés dans les packs, pas encore répertoriés', table(['Nom', 'Packs', ''], data.found.map((f) => [
        f.name, String(f.packs), button('Répertorier', () => vendorDialog({ name: f.name })),
      ]), 'Tout est répertorié.')),
    ];
  }

  /* ---------- journal ---------- */
  const ACTIONS = {
    login: 'Connexion', login_failed: 'Connexion ratée', login_refused: 'Connexion refusée', register: 'Inscription', password: 'Mot de passe',
    upload: 'Import', download: 'Téléchargement', pack_edit: 'Pack modifié', pack_cover: 'Cover modifiée', pack_delete: 'Pack supprimé', pack_bulk: 'Étiquetage', settings: 'Réglages',
    user_add: 'Compte créé', user_edit: 'Compte modifié', user_delete: 'Compte supprimé', user_sign_out: 'Déconnexion forcée', invite_add: 'Invitation créée',
    invite_delete: 'Invitation retirée', maintenance: 'Entretien', backup: 'Sauvegarde', vendor_add: 'Constructeur ajouté', vendor_edit: 'Constructeur modifié', vendor_delete: 'Constructeur retiré',
  };
  let sought = '';
  async function journal() {
    const rows = [];
    const body = h('div', {});
    const more = button('Voir plus', () => load(false));
    async function load(restart) {
      if (restart) rows.length = 0;
      const data = await api(`/api/admin/audit?${new URLSearchParams({ q: sought, offset: rows.length })}`);
      rows.push(...data.items);
      more.hidden = rows.length >= data.total;
      body.replaceChildren(h('p', { className: 'dim' }, plural(data.total, 'entrée')), table(['Quand', 'Compte', 'Action', 'Détail', 'Adresse'],
        rows.map((r) => [when(r.at), r.username, ACTIONS[r.action] || r.action, r.detail, r.ip]), 'Journal vide.'));
    }
    let wait;
    // Le journal filtre sur le code de l'action autant que sur le compte, le détail et l'adresse.
    const search = h('input', { type: 'search', placeholder: 'Filtrer : compte, adresse, détail, login_failed…', value: sought, oninput: () => {
      sought = search.value;
      clearTimeout(wait);
      wait = setTimeout(guard(() => load(true)), 200);
    } });
    await load(true);
    return [panel('Journal', h('div', { className: 'row bar' }, search), body, h('div', { className: 'row' }, more))];
  }

  /* ---------- onglets ---------- */
  // [clé, titre, rendu, réservé aux administrateurs]
  const TABS = [
    ['overview', 'Vue d’ensemble', overview, true], ['users', 'Comptes', users, true], ['roles', 'Rôles', roles, true],
    ['packs', 'Packs', tagging, false], ['vendors', 'Constructeurs', makers, false], ['security', 'Sécurité', security, true],
    ['look', 'Personnalisation', look, true], ['imports', 'Imports', imports, true], ['journal', 'Journal', journal, true],
    ['upkeep', 'Maintenance', upkeep, true],
  ];
  let tab = 'overview', turn = 0;

  window.loadAdmin = async () => {
    const allowed = TABS.filter((t) => me.is_admin || (!t[3] && can('edit_all')));
    const current = allowed.find((t) => t[0] === tab) || allowed[0];
    if (!current) return showView('home');
    tab = current[0];
    $('#view-admin h2').textContent = me.is_admin ? 'Administration' : 'Étiquetage';
    $('#admin-tabs').replaceChildren(...allowed.map(([key, label]) => h('button', {
      type: 'button', className: key === tab ? 'active' : '', onclick: guard(() => { tab = key; return loadAdmin(); }),
    }, label)));
    const no = ++turn;
    const parts = await current[2]();
    if (no === turn) $('#admin-body').replaceChildren(...parts.filter(Boolean));
  };
})();
