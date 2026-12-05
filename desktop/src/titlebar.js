// Barre de titre intégrée. Injectée par la fenêtre : elle reste là quelle que soit la version du serveur.
(() => {
  const send = cmd => window.ipc.postMessage(JSON.stringify({ cmd }));
  let maximized = false;
  window.LS_frame = value => { maximized = value; document.documentElement.classList.toggle('ls-max', value); };
  let pinned = false, mini = false;
  window.LS_shell_state = (onTop, compact) => {
    pinned = onTop;
    mini = compact;
    const root = document.documentElement.classList;
    root.toggle('ls-pinned', onTop);
    root.toggle('ls-mini', compact);
  };

  let offered = '';
  // Posé par l'application quand une version plus récente est prête.
  window.LS_update = version => {
    offered = version;
    if (!document.body || document.getElementById('ls-update')) return;
    const box = document.createElement('div');
    box.id = 'ls-update';
    box.innerHTML = '<span></span><button type="button">Redémarrer</button><button type="button" title="Plus tard : elle s’installera à la fermeture">×</button>';
    box.firstChild.textContent = `LegaBrowser ${version} est prête`;
    box.children[1].onclick = () => send('win:update');
    box.children[2].onclick = () => (box.hidden = true);
    document.body.append(box);
  };

  const css = `
#ls-update{position:fixed;left:50%;top:44px;transform:translateX(-50%);z-index:2147483000;display:flex;align-items:center;gap:10px;padding:8px 10px 8px 14px;border:1px solid #34d9ae66;border-radius:12px;background:#171922;color:#e8e9ee;font:13px Segoe UI,sans-serif;box-shadow:0 8px 30px #0009;white-space:nowrap}
#ls-update[hidden]{display:none}
#ls-update button{margin:0;min-width:0;padding:5px 11px;border:0;border-radius:8px;background:#34d9ae;color:#06251c;font:600 12px Segoe UI,sans-serif}
#ls-update button:last-child{background:transparent;color:#a6aabb;padding:5px 8px}
.ls-zone{position:fixed;top:0;z-index:2147483000;user-select:none;app-region:drag;-webkit-app-region:drag}
#ls-cap{left:0;right:0;height:12px}
#ls-drag{left:0;right:0;height:40px}
body:not(.upload-only):has(#app:not([hidden])) #ls-drag{left:268px}
body:not(.upload-only) #app>aside>h1{app-region:drag;-webkit-app-region:drag;user-select:none}
#app>main{margin-top:28px}
#ls-win{position:fixed;top:0;right:0;z-index:2147483001;display:flex;app-region:no-drag;-webkit-app-region:no-drag}
#ls-win button{box-sizing:border-box;display:grid;place-items:center;width:46px;height:34px;min-width:0;margin:0;padding:0;border:0;border-radius:0 0 10px 10px;background:transparent;box-shadow:none;transform:none;color:#a6aabb;cursor:default;transition:background .15s,color .15s}
#ls-win button:hover{background:#ffffff14;color:#fff;transform:none}
#ls-win button.ls-close:hover{background:#e5484d;color:#fff}
#ls-win svg{width:10px;height:10px;fill:none;stroke:currentColor;stroke-width:1}
#ls-win .ls-restore,.ls-max #ls-win .ls-maximize{display:none}
#ls-win .ls-shell{display:none}
.ls-shell-on #ls-win .ls-shell{display:grid}
html.ls-shell-on:not(.ls-mini) body:has(#ls-win) #topbar{padding-right:242px}
@media(max-width:1300px){html.ls-shell-on:not(.ls-mini) body:has(#ls-win) #topbar{grid-template-columns:auto minmax(0,1fr) auto;gap:10px}}
.ls-pinned #ls-win [data-cmd="win:pin"],.ls-mini #ls-win [data-cmd="win:mini"]{color:#34d9ae}
.ls-mini #ls-win button{width:38px}
.ls-mini #ls-win [data-cmd="win:max"]{display:none}
.ls-max #ls-win .ls-restore{display:block}
.ls-edge{position:fixed;top:0;z-index:2147483002;app-region:no-drag;-webkit-app-region:no-drag}
#ls-n{left:8px;right:138px;height:4px;cursor:ns-resize}
.ls-shell-on #ls-n{right:230px}
#ls-nw{left:0;width:8px;height:8px;cursor:nwse-resize}
#ls-ne{right:0;width:5px;height:5px;cursor:nesw-resize}
.ls-max .ls-edge{display:none}`;

  const icon = (paths, name = '') => `<svg class="${name}" viewBox="0 0 10 10" aria-hidden="true">${paths}</svg>`;

  const build = () => {
    const style = document.createElement('style');
    style.textContent = css;
    document.head.append(style);
    const bar = document.createElement('div');
    bar.innerHTML = `<div class="ls-zone" id="ls-cap"></div><div class="ls-zone" id="ls-drag"></div>
<div id="ls-win">
<button type="button" tabindex="-1" class="ls-shell" data-cmd="win:pin" title="Toujours au premier plan">${icon('<path d="M3 .5h4M3.5.5v4L2 6.5h6L6.5 4.5v-4M5 6.5v3"/>')}</button>
<button type="button" tabindex="-1" class="ls-shell" data-cmd="win:mini" title="Mini lecteur">${icon('<rect x=".5" y="1.5" width="9" height="7" rx="1.5"/><path d="M5 5h3v2H5z"/>')}</button>
<button type="button" tabindex="-1" data-cmd="win:min" title="Réduire">${icon('<path d="M0 5.5h10"/>')}</button>
<button type="button" tabindex="-1" data-cmd="win:max" title="Agrandir ou restaurer">${icon('<rect x=".5" y=".5" width="9" height="9" rx="1.5"/>', 'ls-maximize')}${icon('<rect x=".5" y="2.5" width="7" height="7" rx="1.5"/><path d="M2.5 2.5v-1a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1"/>', 'ls-restore')}</button>
<button type="button" tabindex="-1" data-cmd="win:close" class="ls-close" title="Fermer">${icon('<path d="m.5.5 9 9m0-9-9 9"/>')}</button>
</div>
<div class="ls-edge" id="ls-n" data-cmd="win:n"></div><div class="ls-edge" id="ls-nw" data-cmd="win:nw"></div><div class="ls-edge" id="ls-ne" data-cmd="win:ne"></div>`;
    document.body.append(...bar.children);
    for (const b of document.querySelectorAll('#ls-win button')) b.onclick = e => { e.stopPropagation(); send(b.dataset.cmd); };
    for (const edge of document.querySelectorAll('.ls-edge')) edge.onmousedown = e => { if (e.button === 0) { e.preventDefault(); send(edge.dataset.cmd); } };
    // Secours si la webview ignore app-region : quand elle le gère, ces événements n'arrivent jamais.
    for (const zone of document.querySelectorAll('.ls-zone')) {
      zone.onmousedown = e => { if (e.button === 0) { e.preventDefault(); send(e.detail > 1 ? 'win:max' : 'win:drag'); } };
    }
    document.documentElement.classList.toggle('ls-shell-on', Boolean(window.LS_SHELL));
    window.LS_frame(maximized);
    window.LS_shell_state(pinned, mini);
    if (offered) window.LS_update(offered);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', build);
  else build();
})();
