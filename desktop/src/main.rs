//! Fenêtre Windows autour de l'interface web, avec glisser-déposer natif vers FL Studio.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod files;
mod drive;
mod native_drag;
mod fl;
mod shell;
mod update;

use files::{Config, RemoteFile};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, ResizeDirection, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

#[derive(Deserialize)]
struct Message {
    cmd: String,
    #[serde(default)]
    files: Vec<RemoteFile>,
    #[serde(default)]
    url: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    value: serde_json::Value,
}

enum UserEvent {
    Ipc(Message),
    Drag(Vec<std::path::PathBuf>),
    Toast(String),
    Mounted(std::path::PathBuf),
    Show,
    Shell(shell::Action),
    /// Le serveur injoignable au lancement (démarrage avec Windows) répond désormais.
    Reconnect,
    UpdateChecking,
    UpdateChecked(Result<update::Checked, String>),
    /// Réponse de la page : `true` si rien n'est en cours.
    Idle(bool),
}

/// Fond de l'interface (--bg), peint avant que la page soit là.
const BACKGROUND: (u8, u8, u8, u8) = (10, 11, 15, 255);

const SETUP: &str = r#"<!doctype html><meta charset="utf-8"><title>LegaBrowser</title>
<body style="background:#0d0e12;color:#e8e9ee;font:15px Segoe UI,sans-serif;display:grid;place-items:center;height:90vh">
<form style="display:flex;flex-direction:column;gap:12px;width:420px">
<h2>Serveur LegaBrowser injoignable</h2>
<p>Démarre le serveur (<code>docker compose up -d</code>) puis valide son adresse.</p>
<input id="u" value="__URL__" style="padding:9px;font:inherit">
<button style="padding:9px;font:inherit">Se connecter</button></form>
<script>document.querySelector('form').onsubmit=e=>{e.preventDefault();
window.ipc.postMessage(JSON.stringify({cmd:'set_server',url:document.getElementById('u').value}))}</script>"#;

fn setup_page(url: &str) -> String {
    let safe = url.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
    SETUP.replace("__URL__", &safe)
}

#[cfg(windows)]
fn left_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    // SAFETY : lectures d'état sans pointeur.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(key)) < 0
    }
}
#[cfg(not(windows))]
fn left_button_down() -> bool {
    true
}

/// Ouvre un lien vérifié ou un fichier local avec son association Windows.
#[cfg(windows)]
fn shell_open(link: &str) -> bool {
    shell_execute("open", link)
}
#[cfg(not(windows))]
fn shell_open(_: &str) -> bool {
    false
}

/// Ouvre un dossier dans l'Explorateur. Le verbe « explore » et la barre finale ne visent qu'un
/// dossier : rien n'est lancé.
#[cfg(windows)]
fn open_folder(dir: &std::path::Path) -> bool {
    shell_execute("explore", &format!("{}\\", dir.display().to_string().trim_end_matches('\\')))
}
#[cfg(not(windows))]
fn open_folder(_: &std::path::Path) -> bool {
    false
}

#[cfg(windows)]
fn shell_execute(verb: &str, target: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, target) = (wide(verb), wide(target));
    let none = std::ptr::null();
    // SAFETY : chaînes UTF-16 terminées par zéro, vivantes pendant l'appel ; le reste est facultatif.
    let result = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), none, none, SW_SHOWNORMAL) };
    result as usize > 32
}

/// Bord et coins de la fenêtre sans barre système (Windows 11 ; ignoré ailleurs).
#[cfg(windows)]
fn dark_frame(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    };
    let hwnd = window.hwnd() as _;
    // COLORREF : 0x00BBGGRR.
    for (attr, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, 1u32), (DWMWA_BORDER_COLOR, 0x0035_272a), (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32)] {
        // SAFETY : hwnd valide tant que la fenêtre vit ; pointeur vers un u32 local de 4 octets.
        unsafe { DwmSetWindowAttribute(hwnd, attr as _, (&value as *const u32).cast(), 4) };
    }
}
#[cfg(not(windows))]
fn dark_frame(_: &Window) {}

/// Boutons et bords de la barre de titre dessinée dans la page. Rend `true` quand il faut quitter.
fn window_command(window: &Window, command: &str) -> bool {
    match command {
        "min" => window.set_minimized(true),
        "max" => window.set_maximized(!window.is_maximized()),
        "close" => return true,
        "drag" => drop(window.drag_window()),
        "n" => drop(window.drag_resize_window(ResizeDirection::North)),
        "nw" => drop(window.drag_resize_window(ResizeDirection::NorthWest)),
        "ne" => drop(window.drag_resize_window(ResizeDirection::NorthEast)),
        _ => {}
    }
    false
}

fn in_background(
    proxy: &EventLoopProxy<UserEvent>,
    job: impl FnOnce() -> anyhow::Result<Option<UserEvent>> + Send + 'static,
) {
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        let event = job().unwrap_or_else(|e| Some(UserEvent::Toast(format!("Erreur : {e}"))));
        if let Some(event) = event {
            let _ = proxy.send_event(event);
        }
    });
}

fn config_message(config: &Config) -> serde_json::Value {
    let mut message = config.describe();
    message["fl_installed"] = fl::installed().into();
    message["fl_folder"] = serde_json::json!(fl::mirror_dir(config));
    message["fl_status"] = "Mode cloud : aucune synchronisation locale".into();
    message
}

fn reveal(window: &Window, webview: &wry::WebView) {
    if window.is_minimized() {
        window.set_minimized(false);
    }
    window.set_visible(true);
    window.set_focus();
    let _ = webview.focus();
    let _ = webview.evaluate_script("window.LS_summoned && window.LS_summoned()");
}

/// Range la fenêtre dans la zone de notification, ou la réduit faute d'icône.
fn hide(window: &Window, webview: &wry::WebView, shell: &mut Option<shell::Shell>) {
    let _ = webview.evaluate_script("window.LS_hidden && window.LS_hidden()");
    match shell {
        Some(shell) if shell.has_tray() => {
            shell.persist(window);
            window.set_visible(false);
        }
        _ => window.set_minimized(true),
    }
}

/// Demande à la page si un envoi, une lecture ou un rythme est en cours.
fn ask_idle(webview: &wry::WebView, proxy: &EventLoopProxy<UserEvent>) {
    let proxy = proxy.clone();
    let _ = webview.evaluate_script_with_callback("Boolean(window.LS_busy && window.LS_busy())", move |busy| {
        let _ = proxy.send_event(UserEvent::Idle(busy == "false"));
    });
}

fn offer_update(webview: &wry::WebView, ready: &update::Ready) {
    let _ = webview.evaluate_script(&format!("window.LS_update && window.LS_update({})", serde_json::json!(ready.version)));
}

/// État des boutons de la barre de titre et du panneau de réglages.
fn shell_state(webview: &wry::WebView, shell: &Option<shell::Shell>) {
    let Some(shell) = shell else { return };
    let _ = webview.evaluate_script(&format!(
        "window.LS_shell_state && window.LS_shell_state({},{});window.LS_native && window.LS_native({})",
        shell.pinned(),
        shell.mini(),
        shell.describe()
    ));
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let mut config = Config::load();
    if flag("--install-fl") {
        config.store()?;
        return fl::install(&config);
    }
    if flag("--uninstall-fl") {
        return fl::uninstall();
    }
    if flag("--sync") {
        // Compatibilité avec l'ancienne tâche de démarrage : aucune copie locale.
        return Ok(());
    }
    // Lancé depuis le menu Tools de FL, qui ne passe pas d'argument : le nom de l'exécutable décide.
    let upload = flag("--upload")
        || std::env::current_exe().ok().is_some_and(|p| p.file_stem().is_some_and(|n| n.to_string_lossy().ends_with("Upload")));
    let given = args.iter().find_map(|u| files::origin(u));
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    if !upload && given.is_none() {
        let wake = proxy.clone();
        if !shell::claim_instance(move || drop(wake.send_event(UserEvent::Shell(shell::Action::Reveal)))) {
            return Ok(());
        }
    }
    let current = update::current().filter(|_| !upload);
    if let Some(ready) = current.and_then(update::pending) {
        let then = if flag("--hidden") { update::Then::Hide } else { update::Then::Show };
        if update::install(&ready, then).is_ok() {
            return Ok(());
        }
    }
    if let Some(url) = given {
        config.server_url = url;
    }
    let start_url = move |url: &str| if upload { format!("{url}/?upload") } else { url.to_string() };
    let (title, size) = if upload {
        ("LegaBrowser – Envoyer", LogicalSize::new(760.0, 820.0))
    } else {
        ("LegaBrowser", LogicalSize::new(shell::NORMAL_SIZE.0, shell::NORMAL_SIZE.1))
    };
    let builder = WindowBuilder::new()
        .with_title(title)
        .with_decorations(false)
        .with_window_icon(Icon::from_rgba(include_bytes!("../assets/lega64.rgba").to_vec(), 64, 64).ok())
        .with_inner_size(size)
        .with_min_inner_size(LogicalSize::new(shell::NORMAL_MIN.0, shell::NORMAL_MIN.1))
        .with_background_color(BACKGROUND)
        // Montrée une fois la page chargée : la webview est blanche tant qu'elle démarre.
        .with_visible(false);
    // Ombre et bords redimensionnables natifs malgré l'absence de barre système.
    #[cfg(windows)]
    let builder = tao::platform::windows::WindowBuilderExtWindows::with_undecorated_shadow(builder, true);
    // La fenêtre ne prend pas les fichiers déposés : ils doivent arriver à la page.
    #[cfg(windows)]
    let builder = tao::platform::windows::WindowBuilderExtWindows::with_drag_and_drop(builder, false);
    let window = builder.build(&event_loop)?;
    dark_frame(&window);
    let mut shell = (!upload).then(|| {
        let actions = std::sync::Mutex::new(proxy.clone());
        shell::Shell::new(&window, move |action| {
            let _ = actions.lock().unwrap().send_event(UserEvent::Shell(action));
        })
    });
    // Au démarrage de Windows, la fenêtre attend dans la zone de notification.
    let mut pending_show = !(flag("--hidden") && shell.as_ref().is_some_and(shell::Shell::has_tray));

    // Partagés avec les gestionnaires de la webview : origine autorisée et page d'attente affichée.
    let allowed = Arc::new(std::sync::Mutex::new(config.server_url.clone()));
    let in_setup = Arc::new(AtomicBool::new(!files::reachable(&config.server_url)));
    let mut unreachable = in_setup.load(SeqCst);
    let flags = if shell.is_some() { " window.LS_SHELL = true;" } else { "" };

    let mut context = WebContext::new(Some(files::app_cache().join("webview")));
    let app_version = serde_json::json!(update::display_version());
    let auto_update = current.is_some();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_initialization_script(&format!("window.LS_DESKTOP = true; window.LS_OPEN_LINK = true; window.LS_OPEN_FOLDER = true; window.LS_SHARED_FILE_DRAG = true; window.LS_APP_VERSION = {app_version}; window.LS_UPDATE_CHECK = true; window.LS_UPDATE_AUTOMATIC = {auto_update};{flags}"))
        .with_initialization_script(include_str!("titlebar.js"))
        .with_ipc_handler({
            let (allowed, in_setup, proxy) = (allowed.clone(), in_setup.clone(), proxy.clone());
            move |req: wry::http::Request<String>| {
                let Ok(msg) = serde_json::from_str::<Message>(req.body()) else { return };
                let from_server =
                    files::origin(&req.uri().to_string()).as_ref() == Some(&*allowed.lock().unwrap());
                let from_setup = in_setup.load(SeqCst) && (msg.cmd == "set_server" || msg.cmd.starts_with("win:"));
                if from_server || from_setup {
                    let _ = proxy.send_event(UserEvent::Ipc(msg));
                }
            }
        })
        .with_navigation_handler({
            let (allowed, in_setup) = (allowed.clone(), in_setup.clone());
            move |url: String| {
                files::origin(&url).as_ref() == Some(&*allowed.lock().unwrap())
                    || in_setup.load(SeqCst) && (url.starts_with("data:") || url.starts_with("about:"))
            }
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_background_color(BACKGROUND)
        .with_on_page_load_handler({
            let proxy = proxy.clone();
            move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = proxy.send_event(UserEvent::Show);
                }
            }
        });
    let builder = if in_setup.load(SeqCst) {
        builder.with_html(setup_page(&config.server_url))
    } else {
        builder.with_url(start_url(&config.server_url))
    };
    let webview = builder.build(&window)?;
    // Filet de sécurité : la fenêtre apparaît même si la page ne finit jamais de charger.
    in_background(&proxy, || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        Ok(Some(UserEvent::Show))
    });

    // Un seul travailleur traite les vérifications manuelles et automatiques.
    let (check_update, checks) = std::sync::mpsc::channel::<()>();
    let check_proxy = proxy.clone();
    std::thread::spawn(move || {
        use std::sync::mpsc::RecvTimeoutError;
        if current.is_none() && checks.recv().is_err() { return; }
        loop {
            if check_proxy.send_event(UserEvent::UpdateChecking).is_err() { break; }
            let result = update::check(current).map_err(|e| format!("{e:#}"));
            if check_proxy.send_event(UserEvent::UpdateChecked(result)).is_err() { break; }
            if current.is_some() {
                if matches!(checks.recv_timeout(update::PERIOD), Err(RecvTimeoutError::Disconnected)) { break; }
            } else if checks.recv().is_err() { break; }
        }
    });
    let mut ready: Option<update::Ready> = None;
    let mut checking = current.is_some();
    let mut manual_check = false;
    let mut update_status = serde_json::json!({"type":"update", "state": if checking { "checking" } else { "idle" }});
    let started = std::time::Instant::now();

    let notify = move |webview: &wry::WebView, value: serde_json::Value| {
        let _ = webview.evaluate_script(&format!("window.LS_native && window.LS_native({value})"));
    };

    let frame = |webview: &wry::WebView, maximized: bool| {
        let _ = webview.evaluate_script(&format!("window.LS_frame && window.LS_frame({maximized})"));
    };
    let mut maximized = false;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if shell.as_ref().is_some_and(shell::Shell::closes_to_tray) {
                    hide(&window, &webview, &mut shell);
                    if ready.is_some() {
                        ask_idle(&webview, &proxy);
                    }
                } else {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::LoopDestroyed => {
                if let Some(shell) = &mut shell {
                    shell.quit(&window);
                }
                if let Some(ready) = ready.take().filter(|r| !update::tried(r)) {
                    let _ = update::install(&ready, update::Then::Quit);
                }
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } if window.is_maximized() != maximized => {
                maximized = !maximized;
                frame(&webview, maximized);
            }
            // Envoyé à chaque page chargée : la nouvelle page ne connaît pas encore l'état de la fenêtre.
            Event::UserEvent(UserEvent::Show) => {
                if std::mem::take(&mut pending_show) {
                    window.set_visible(true);
                    window.set_focus();
                }
                frame(&webview, maximized);
                shell_state(&webview, &shell);
                notify(&webview, update_status.clone());
                if let Some(ready) = &ready {
                    offer_update(&webview, ready);
                }
            }
            Event::UserEvent(UserEvent::UpdateChecking) => {
                checking = true;
                update_status = serde_json::json!({"type":"update", "state":"checking"});
                notify(&webview, update_status.clone());
            }
            Event::UserEvent(UserEvent::UpdateChecked(result)) => {
                checking = false;
                let manual = std::mem::take(&mut manual_check);
                update_status = match result {
                    Ok(update::Checked::Current) => {
                        ready = None;
                        serde_json::json!({"type":"update", "state":"current"})
                    }
                    Ok(update::Checked::Published(version)) => serde_json::json!({"type":"update", "state":"published", "version":version}),
                    Ok(update::Checked::Ready(found)) => {
                        let version = found.version.clone();
                        ready = Some(found);
                        if !manual { ask_idle(&webview, &proxy); }
                        serde_json::json!({"type":"update", "state":"ready", "version":version})
                    }
                    Err(error) => serde_json::json!({"type":"update", "state":"error", "message":error}),
                };
                notify(&webview, update_status.clone());
            }
            Event::UserEvent(UserEvent::Ipc(msg)) if msg.cmd == "win:check_update" => {
                manual_check = true;
                if !checking {
                    checking = check_update.send(()).is_ok();
                }
                update_status = serde_json::json!({"type":"update", "state": if checking { "checking" } else { "error" }, "message":"Service de mise à jour indisponible"});
                notify(&webview, update_status.clone());
            }
            // Installée d'office si personne ne s'en sert : fenêtre rangée ou tout juste ouverte.
            Event::UserEvent(UserEvent::Idle(idle)) => {
                let Some(found) = &ready else { return };
                let hidden = !window.is_visible() || window.is_minimized();
                let fresh = started.elapsed() < std::time::Duration::from_secs(90);
                let then = if hidden { update::Then::Hide } else { update::Then::Show };
                if idle && (hidden || fresh) && !update::tried(found) && update::install(found, then).is_ok() {
                    ready = None;
                    *flow = ControlFlow::Exit;
                } else {
                    offer_update(&webview, found);
                }
            }
            Event::UserEvent(UserEvent::Ipc(msg)) if msg.cmd == "win:update" => {
                let Some(found) = &ready else { return };
                match update::install(found, update::Then::Show) {
                    Ok(()) => {
                        ready = None;
                        *flow = ControlFlow::Exit;
                    }
                    Err(e) => drop(proxy.send_event(UserEvent::Toast(format!("Mise à jour : {e:#}")))),
                }
            }
            Event::UserEvent(UserEvent::Ipc(msg)) if msg.cmd == "win:pin" || msg.cmd == "win:mini" => {
                let action = if msg.cmd == "win:pin" { shell::Action::Pin } else { shell::Action::Mini };
                let _ = proxy.send_event(UserEvent::Shell(action));
            }
            Event::UserEvent(UserEvent::Ipc(msg)) if msg.cmd == "win:quit" => {
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Ipc(msg)) if msg.cmd.starts_with("win:") => {
                if window_command(&window, &msg.cmd["win:".len()..]) {
                    if shell.as_ref().is_some_and(shell::Shell::closes_to_tray) {
                        hide(&window, &webview, &mut shell);
                        if ready.is_some() {
                            ask_idle(&webview, &proxy);
                        }
                    } else {
                        *flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(UserEvent::Shell(action)) => {
                use shell::Action;
                let shown = window.is_visible() && !window.is_minimized();
                let summon = match action {
                    Action::Hotkey => !(shown && shell::in_front(&window)),
                    Action::Click => !shown,
                    Action::Reveal => true,
                    Action::Mini | Action::Pin => {
                        let Some(current) = &mut shell else { return };
                        let done = if matches!(action, Action::Mini) {
                            current.toggle_mini(&window)
                        } else {
                            current.toggle_pin(&window)
                        };
                        if let Err(e) = done {
                            let _ = proxy.send_event(UserEvent::Toast(e));
                        }
                        if matches!(action, Action::Mini) {
                            pending_show = false;
                            reveal(&window, &webview);
                        }
                        shell_state(&webview, &shell);
                        return;
                    }
                    Action::Quit => {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                };
                if !summon {
                    hide(&window, &webview, &mut shell);
                    if ready.is_some() {
                        ask_idle(&webview, &proxy);
                    }
                    return;
                }
                pending_show = false;
                reveal(&window, &webview);
                if unreachable && in_setup.load(SeqCst) {
                    let url = config.server_url.clone();
                    in_background(&proxy, move || Ok(files::reachable(&url).then_some(UserEvent::Reconnect)));
                }
            }
            Event::UserEvent(UserEvent::Reconnect) => {
                if std::mem::take(&mut unreachable) && in_setup.swap(false, SeqCst) {
                    let _ = webview.load_url(&start_url(&config.server_url));
                }
            }
            Event::UserEvent(UserEvent::Toast(message)) => {
                notify(&webview, serde_json::json!({ "type": "toast", "message": message }));
            }
            Event::UserEvent(UserEvent::Mounted(root)) => {
                config.library_dir = Some(root.clone());
                if let Err(e) = config.store().and_then(|()| fl::refresh(&config)) {
                    notify(&webview, serde_json::json!({ "type": "toast", "message": format!("Dossier trouvé, réglage non enregistré : {e}") }));
                } else {
                    notify(&webview, serde_json::json!({ "type": "toast", "message": format!("Dossier des samples prêt : {}", root.display()) }));
                }
                notify(&webview, config_message(&config));
                let _ = std::process::Command::new("explorer").arg(root).spawn();
            }
            Event::UserEvent(UserEvent::Drag(paths)) => {
                // Lancer un glisser bouton relâché déposerait le fichier sous le curseur.
                if !left_button_down() {
                    notify(&webview, serde_json::json!({ "type": "toast", "message": "Fichier prêt : glisse-le de nouveau" }));
                } else if let Err(e) = native_drag::start(&paths) {
                    notify(&webview, serde_json::json!({ "type": "toast", "message": format!("Glisser impossible : {e}") }));
                }
            }
            Event::UserEvent(UserEvent::Ipc(msg)) => match msg.cmd.as_str() {
                "use_library" => {
                    match drive::existing_path(&msg.path) {
                        Ok(path) => {
                            let description = format!(
                                "Utiliser {} comme dossier des samples du serveur ?\n\nLegaBrowser ne copie aucun sample sur ce PC.",
                                path.display()
                            );
                            if rfd::MessageDialog::new()
                                .set_parent(&window)
                                .set_title("Utiliser un disque existant")
                                .set_description(&description)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show() == rfd::MessageDialogResult::Yes
                            {
                                let path = path.to_string_lossy().into_owned();
                                in_background(&proxy, move || drive::existing(&path).map(|p| Some(UserEvent::Mounted(p))));
                            }
                        }
                        Err(e) => { let _ = proxy.send_event(UserEvent::Toast(e.to_string())); }
                    }
                }
                "mount_drive" => {
                    let (server, share, letter) = (config.server_url.clone(), msg.path, msg.key);
                    match drive::validate(&server, &share, &letter) {
                        Ok((remote, drive, library)) => {
                            let description = format!(
                                "Monter {remote} sur {drive} et utiliser {library_display} comme bibliothèque ?\n\nWindows utilisera les identifiants du partage indiqué.",
                                library_display = library.display()
                            );
                            if rfd::MessageDialog::new()
                                .set_parent(&window)
                                .set_title("Installer le disque du serveur")
                                .set_description(&description)
                                .set_level(rfd::MessageLevel::Warning)
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show() == rfd::MessageDialogResult::Yes
                            {
                                in_background(&proxy, move || drive::mount(&server, &share, &letter).map(|p| Some(UserEvent::Mounted(p))));
                            }
                        }
                        Err(e) => { let _ = proxy.send_event(UserEvent::Toast(e.to_string())); }
                    }
                }
                "prepare" => {}
                "drag" if !msg.files.is_empty() => {
                    let mut paths = Vec::with_capacity(msg.files.len());
                    let mut missing = None;
                    for file in &msg.files {
                        if let Some(path) = config.original(file) { paths.push(path); }
                        else { missing = Some(file.rel_path.as_str()); break; }
                    }
                    if let Some(rel) = missing {
                        let folder = config.library_dir.as_ref().map_or_else(|| "aucun dossier lié".into(), |p| p.display().to_string());
                        let _ = proxy.send_event(UserEvent::Toast(format!(
                            "Sample introuvable sur {folder} : {rel}. Vérifie que ce dossier correspond à celui du serveur."
                        )));
                    } else {
                        let _ = proxy.send_event(UserEvent::Drag(paths));
                    }
                }
                "save" => {
                    let _ = proxy.send_event(UserEvent::Toast("Copie locale désactivée en mode cloud".into()));
                }
                "link_library" => {
                    if let Some(dir) = rfd::FileDialog::new().set_parent(&window).pick_folder() {
                        config.library_dir = Some(dir);
                        if let Err(e) = config.store().and_then(|()| fl::refresh(&config)) {
                            let _ = proxy.send_event(UserEvent::Toast(format!("Réglage non enregistré : {e}")));
                        }
                    }
                    notify(&webview, config_message(&config));
                }
                "pick_library" => {
                    if let Some(dir) = rfd::FileDialog::new().set_parent(&window).pick_folder() {
                        notify(&webview, serde_json::json!({ "type": "library_picked", "path": dir }));
                    }
                }
                // Le serveur vient d'adopter ce dossier : s'il tourne sur ce PC, c'est aussi le dossier local.
                "library_changed" if files::is_local(&config.server_url) && std::path::Path::new(&msg.path).is_dir() => {
                    config.library_dir = Some(std::path::PathBuf::from(&msg.path));
                    if let Err(e) = config.store().and_then(|()| fl::refresh(&config)) {
                        let _ = proxy.send_event(UserEvent::Toast(format!("Réglage non enregistré : {e}")));
                    }
                    notify(&webview, config_message(&config));
                }
                "config" => notify(&webview, config_message(&config)),
                "install_fl" | "remove_fl" => {
                    let (result, done) = if msg.cmd == "install_fl" {
                        (config.store().and_then(|()| fl::install(&config)), "Onglet LegaBrowser installé : redémarre FL Studio")
                    } else {
                        (fl::uninstall(), "Onglet retiré ; les anciennes copies locales sont conservées")
                    };
                    let message = result.map_or_else(|e| format!("Erreur : {e:#}"), |()| done.to_string());
                    let _ = proxy.send_event(UserEvent::Toast(message));
                    notify(&webview, config_message(&config));
                }
                "open_pack" => {
                    let mut library = config.library_dir.clone();
                    if library.is_none() {
                        library = rfd::FileDialog::new()
                            .set_parent(&window)
                            .set_title("Choisis le dossier des samples du serveur, vu depuis ce PC (partage réseau)")
                            .pick_folder();
                    }
                    let Some(library) = library else { return };
                    let Some(dir) = files::pack_folder(&library, &msg.path) else {
                        let message = format!("Pack introuvable dans {} : vérifie « Lier le dossier principal » dans Réglages", library.display());
                        let _ = proxy.send_event(UserEvent::Toast(message));
                        return;
                    };
                    // Le dossier choisi n'est retenu qu'une fois le pack trouvé dedans.
                    if config.library_dir.is_none() {
                        config.library_dir = Some(library);
                        if let Err(e) = config.store().and_then(|()| fl::refresh(&config)) {
                            let _ = proxy.send_event(UserEvent::Toast(format!("Réglage non enregistré : {e}")));
                        }
                        notify(&webview, config_message(&config));
                    }
                    if !open_folder(&dir) {
                        let _ = proxy.send_event(UserEvent::Toast("Impossible d’ouvrir ce dossier".into()));
                    }
                }
                "open_link" => {
                    if !files::web_link(&msg.url).is_some_and(shell_open) {
                        let _ = proxy.send_event(UserEvent::Toast("Impossible d’ouvrir ce lien".into()));
                    }
                }
                "shell" => shell_state(&webview, &shell),
                "shell_set" => {
                    let Some(current) = &mut shell else { return };
                    if let Err(e) = current.set(&window, &msg.key, &msg.value) {
                        let _ = proxy.send_event(UserEvent::Toast(e));
                    }
                    shell_state(&webview, &shell);
                }
                "change_server" => {
                    unreachable = false;
                    in_setup.store(true, SeqCst);
                    let _ = webview.load_html(&setup_page(&config.server_url));
                }
                "set_server" => {
                    let Some(url) = files::origin(&msg.url).filter(|u| files::reachable(u)) else {
                        let _ = webview.evaluate_script("alert('Aucun serveur LegaBrowser à cette adresse')");
                        return;
                    };
                    config.server_url = url.clone();
                    let _ = config.store();
                    *allowed.lock().unwrap() = url.clone();
                    in_setup.store(false, SeqCst);
                    let _ = webview.load_url(&start_url(&url));
                }
                _ => {}
            },
            _ => {}
        }
    })
}
