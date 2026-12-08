//! Ce qui garde LegaBrowser sous la main : raccourci global, zone de notification, mini lecteur,
//! premier plan, démarrage avec Windows et instance unique.

use crate::files;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::monitor::MonitorHandle;
use tao::window::Window;

pub use os::{claim_instance, in_front};

pub const NORMAL_SIZE: (f64, f64) = (1400.0, 880.0);
pub const NORMAL_MIN: (f64, f64) = (760.0, 560.0);
const MINI_SIZE: (f64, f64) = (430.0, 780.0);
const MINI_MIN: (f64, f64) = (360.0, 520.0);

#[derive(Debug, Clone, Copy)]
pub enum Action {
    /// Raccourci global : montre la fenêtre, ou la range si elle est déjà devant.
    Hotkey,
    /// Clic sur l'icône : la fenêtre n'est alors jamais devant, seule sa visibilité compte.
    Click,
    Reveal,
    Mini,
    Pin,
    Quit,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Bounds {
    /// La barre de titre tombe-t-elle sur un écran ? Sinon (écran débranché) la fenêtre serait perdue.
    fn reachable(&self, screens: impl IntoIterator<Item = Bounds>) -> bool {
        let x = i64::from(self.x) + i64::from(self.width / 2);
        let y = i64::from(self.y) + 12;
        let within = |v: i64, start: i32, length: u32| v >= i64::from(start) && v < i64::from(start) + i64::from(length);
        screens.into_iter().any(|s| within(x, s.x, s.width) && within(y, s.y, s.height))
    }

    fn of_screen(m: MonitorHandle) -> Bounds {
        let (p, s) = (m.position(), m.size());
        Bounds { x: p.x, y: p.y, width: s.width, height: s.height }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Prefs {
    /// Vide : aucun raccourci global.
    hotkey: String,
    close_to_tray: bool,
    /// Les anciennes préférences enregistraient la valeur par défaut comme un choix explicite.
    close_to_tray_set: bool,
    always_on_top: bool,
    mini: bool,
    mini_on_top: bool,
    normal: Option<Bounds>,
    compact: Option<Bounds>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hotkey: "Ctrl+Alt+L".into(),
            close_to_tray: false,
            close_to_tray_set: false,
            always_on_top: false,
            mini: false,
            mini_on_top: true,
            normal: None,
            compact: None,
        }
    }
}

impl Prefs {
    // Fichier à part : `config.json` est aussi réécrit par la synchronisation et l'installeur.
    fn path() -> PathBuf {
        files::config_path().with_file_name("shell.json")
    }

    fn load() -> Prefs {
        std::fs::read(Prefs::path()).ok().and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
            .unwrap_or_default().migrate()
    }

    fn migrate(mut self) -> Prefs {
        if !self.close_to_tray_set { self.close_to_tray = false; }
        self
    }

    fn store(&self) -> anyhow::Result<()> {
        let path = Prefs::path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    fn on_top(&self) -> bool {
        if self.mini { self.mini_on_top } else { self.always_on_top }
    }
}

pub struct Shell {
    prefs: Prefs,
    os: os::Handles,
    hotkey_error: String,
}

impl Shell {
    pub fn new(window: &Window, send: impl Fn(Action) + Send + Sync + 'static) -> Shell {
        let prefs = Prefs::load();
        let mut os = os::Handles::new(send);
        let hotkey_error = os.set_hotkey(&prefs.hotkey).err().unwrap_or_default();
        let shell = Shell { prefs, os, hotkey_error };
        shell.restore(window);
        shell.apply(window);
        shell
    }

    pub fn has_tray(&self) -> bool {
        self.os.has_tray()
    }

    pub fn closes_to_tray(&self) -> bool {
        self.prefs.close_to_tray && self.has_tray()
    }

    pub fn pinned(&self) -> bool {
        self.prefs.on_top()
    }

    pub fn mini(&self) -> bool {
        self.prefs.mini
    }

    pub fn describe(&self) -> Value {
        json!({
            "type": "shell",
            "hotkey": self.prefs.hotkey,
            "hotkey_error": self.hotkey_error,
            "close_to_tray": self.prefs.close_to_tray,
            "always_on_top": self.prefs.always_on_top,
            "mini": self.prefs.mini,
            "mini_on_top": self.prefs.mini_on_top,
            "autostart": os::autostart(),
            "tray": self.has_tray(),
        })
    }

    pub fn set(&mut self, window: &Window, key: &str, value: &Value) -> Result<(), String> {
        let flag = || value.as_bool().ok_or("Valeur attendue : oui ou non");
        match key {
            "hotkey" => {
                let text = value.as_str().ok_or("Raccourci attendu")?;
                self.os.set_hotkey(text)?;
                self.prefs.hotkey = text.into();
                self.hotkey_error.clear();
            }
            "close_to_tray" => {
                self.prefs.close_to_tray = flag()?;
                self.prefs.close_to_tray_set = true;
            }
            "always_on_top" => self.prefs.always_on_top = flag()?,
            "mini_on_top" => self.prefs.mini_on_top = flag()?,
            "mini" => self.set_mini(window, flag()?),
            "autostart" => os::set_autostart(flag()?).map_err(|e| format!("Démarrage avec Windows : {e}"))?,
            _ => return Err("Réglage inconnu".into()),
        }
        self.apply(window);
        self.save()
    }

    pub fn toggle_pin(&mut self, window: &Window) -> Result<(), String> {
        let flag = if self.prefs.mini { &mut self.prefs.mini_on_top } else { &mut self.prefs.always_on_top };
        *flag = !*flag;
        self.apply(window);
        self.save()
    }

    pub fn toggle_mini(&mut self, window: &Window) -> Result<(), String> {
        self.set_mini(window, !self.prefs.mini);
        self.apply(window);
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        self.prefs.store().map_err(|e| format!("Réglage non enregistré : {e}"))
    }

    fn apply(&self, window: &Window) {
        window.set_always_on_top(self.prefs.on_top());
        self.os.reflect(&self.prefs);
    }

    fn set_mini(&mut self, window: &Window, on: bool) {
        if self.prefs.mini == on {
            return;
        }
        self.remember(window);
        if window.is_maximized() {
            window.set_maximized(false);
        }
        self.prefs.mini = on;
        self.restore(window);
    }

    /// Retient la place de la fenêtre, séparément pour le mode normal et le mini lecteur.
    fn remember(&mut self, window: &Window) {
        if window.is_maximized() || window.is_minimized() {
            return;
        }
        let Ok(position) = window.outer_position() else { return };
        let size = window.inner_size();
        let bounds = Some(Bounds { x: position.x, y: position.y, width: size.width, height: size.height });
        if self.prefs.mini {
            self.prefs.compact = bounds;
        } else {
            self.prefs.normal = bounds;
        }
    }

    pub fn persist(&mut self, window: &Window) {
        self.remember(window);
        let _ = self.prefs.store();
    }

    fn restore(&self, window: &Window) {
        let (size, min, saved) = if self.prefs.mini {
            (MINI_SIZE, MINI_MIN, self.prefs.compact)
        } else {
            (NORMAL_SIZE, NORMAL_MIN, self.prefs.normal)
        };
        window.set_min_inner_size(Some(LogicalSize::new(min.0, min.1)));
        match saved.filter(|b| b.reachable(window.available_monitors().map(Bounds::of_screen))) {
            Some(b) => {
                window.set_outer_position(PhysicalPosition::new(b.x, b.y));
                window.set_inner_size(PhysicalSize::new(b.width, b.height));
            }
            None => {
                window.set_inner_size(LogicalSize::new(size.0, size.1));
                if self.prefs.mini {
                    dock(window);
                }
            }
        }
    }

    pub fn quit(&mut self, window: &Window) {
        self.persist(window);
        // La boucle d'événements termine le processus sans détruire : l'icône resterait en fantôme.
        self.os.release();
    }
}

/// Mini lecteur posé contre le bord droit de l'écran courant, à côté du DAW.
fn dock(window: &Window) {
    let Some(monitor) = window.current_monitor() else { return };
    let (scale, position, screen) = (monitor.scale_factor(), monitor.position(), monitor.size());
    let px = |v: f64| (v * scale) as i32;
    let width = px(MINI_SIZE.0);
    let height = px(MINI_SIZE.1).min(screen.height as i32 - px(110.0));
    window.set_inner_size(PhysicalSize::new(width, height));
    window.set_outer_position(PhysicalPosition::new(position.x + screen.width as i32 - width - px(16.0), position.y + px(48.0)));
}

#[cfg(windows)]
mod os {
    use super::{Action, Prefs};
    use global_hotkey::hotkey::{HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::sync::Arc;
    use tao::platform::windows::WindowExtWindows;
    use tao::window::Window;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "LegaBrowser";

    struct Tray {
        icon: TrayIcon,
        mini: CheckMenuItem,
        pin: CheckMenuItem,
    }

    pub struct Handles {
        manager: Option<GlobalHotKeyManager>,
        hotkey: Option<HotKey>,
        tray: Option<Tray>,
    }

    fn tray() -> anyhow::Result<Tray> {
        let menu = Menu::new();
        let toggle = MenuItem::with_id("toggle", "Afficher / masquer", true, None);
        let mini = CheckMenuItem::with_id("mini", "Mini lecteur", true, false, None);
        let pin = CheckMenuItem::with_id("pin", "Toujours au premier plan", true, false, None);
        let quit = MenuItem::with_id("quit", "Quitter", true, None);
        menu.append_items(&[&toggle, &mini, &pin, &PredefinedMenuItem::separator(), &quit])?;
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(include_bytes!("../assets/lega64.rgba").to_vec(), 64, 64)?)
            .with_tooltip("LegaBrowser")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Tray { icon, mini, pin })
    }

    impl Handles {
        /// À créer sur le fil de la boucle d'événements : Windows y envoie raccourcis et clics.
        pub fn new(send: impl Fn(Action) + Send + Sync + 'static) -> Handles {
            let send = Arc::new(send);
            let to = send.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    to(Action::Hotkey);
                }
            }));
            let to = send.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    to(Action::Click);
                }
            }));
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                send(match e.id.0.as_str() {
                    "mini" => Action::Mini,
                    "pin" => Action::Pin,
                    "quit" => Action::Quit,
                    _ => Action::Click,
                })
            }));
            Handles { manager: GlobalHotKeyManager::new().ok(), hotkey: None, tray: tray().ok() }
        }

        pub fn has_tray(&self) -> bool {
            self.tray.is_some()
        }

        pub fn set_hotkey(&mut self, text: &str) -> Result<(), String> {
            let wanted = parse_hotkey(text)?;
            if wanted == self.hotkey {
                return Ok(());
            }
            let manager = self.manager.as_ref().ok_or("Raccourcis globaux indisponibles sur ce PC")?;
            // Le nouveau d'abord : s'il est refusé, l'ancien reste actif.
            if let Some(new) = wanted {
                manager.register(new).map_err(|_| format!("{text} est déjà pris par Windows ou un autre programme"))?;
            }
            if let Some(old) = self.hotkey.take() {
                let _ = manager.unregister(old);
            }
            self.hotkey = wanted;
            Ok(())
        }

        pub fn reflect(&self, prefs: &Prefs) {
            let Some(tray) = &self.tray else { return };
            tray.mini.set_checked(prefs.mini);
            tray.pin.set_checked(prefs.on_top());
            let tip = match self.hotkey {
                Some(_) => format!("LegaBrowser · {}", prefs.hotkey),
                None => "LegaBrowser".into(),
            };
            let _ = tray.icon.set_tooltip(Some(tip));
        }

        pub fn release(&mut self) {
            let _ = self.set_hotkey("");
            self.tray = None;
        }
    }

    /// Une touche seule, ou avec Maj, serait confisquée à tous les autres programmes pendant la frappe.
    pub fn parse_hotkey(text: &str) -> Result<Option<HotKey>, String> {
        if text.is_empty() {
            return Ok(None);
        }
        let hotkey: HotKey = text.parse().map_err(|_| format!("Raccourci non reconnu : {text}"))?;
        let last = text.rsplit('+').next().unwrap_or_default();
        let function = last.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
        if !function && !hotkey.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
            return Err("Ajoute Ctrl, Alt ou Windows au raccourci".into());
        }
        Ok(Some(hotkey))
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Un second lancement réveille la fenêtre déjà ouverte et rend `false`.
    pub fn claim_instance(wake: impl Fn() + Send + 'static) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE};
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        let name = wide("Local\\LegaBrowser.Show");
        // SAFETY : nom UTF-16 terminé par zéro, vivant pendant l'appel ; attributs par défaut.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if event.is_null() {
            return true;
        }
        // SAFETY : lecture immédiate de l'erreur de l'appel précédent.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY : descripteur valide, fermé une seule fois.
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
                CloseHandle(event);
            }
            return false;
        }
        let event = event as usize;
        std::thread::spawn(move || {
            // SAFETY : le descripteur n'est jamais fermé tant que le processus vit.
            while unsafe { WaitForSingleObject(event as _, INFINITE) } == WAIT_OBJECT_0 {
                wake();
            }
        });
        true
    }

    pub fn in_front(window: &Window) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        // SAFETY : lecture sans pointeur.
        unsafe { GetForegroundWindow() as isize == window.hwnd() as isize }
    }

    pub fn autostart() -> bool {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(RUN_VALUE)).is_ok()
    }

    pub fn set_autostart(on: bool) -> std::io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        if on {
            return key.set_value(RUN_VALUE, &format!("\"{}\" --hidden", std::env::current_exe()?.display()));
        }
        match key.delete_value(RUN_VALUE) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Action, Prefs};
    use tao::window::Window;

    pub struct Handles;

    impl Handles {
        pub fn new(_: impl Fn(Action) + Send + Sync + 'static) -> Handles {
            Handles
        }
        pub fn has_tray(&self) -> bool {
            false
        }
        pub fn set_hotkey(&mut self, _: &str) -> Result<(), String> {
            Ok(())
        }
        pub fn reflect(&self, _: &Prefs) {}
        pub fn release(&mut self) {}
    }

    pub fn claim_instance(_: impl Fn() + Send + 'static) -> bool {
        true
    }
    pub fn in_front(window: &Window) -> bool {
        window.is_focused()
    }
    pub fn autostart() -> bool {
        false
    }
    pub fn set_autostart(_: bool) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: i32, y: i32) -> Bounds {
        Bounds { x, y, width: 400, height: 700 }
    }

    #[test]
    fn lost_windows_are_not_restored() {
        let screen = || [Bounds { x: 0, y: 0, width: 1920, height: 1080 }];
        assert!(bounds(100, 100).reachable(screen()));
        assert!(bounds(-150, 0).reachable(screen()));
        assert!(!bounds(2500, 100).reachable(screen()));
        assert!(!bounds(100, -300).reachable(screen()));
    }

    #[test]
    fn older_preference_files_keep_defaults() {
        let prefs: Prefs = serde_json::from_str(r#"{"always_on_top":true}"#).unwrap();
        assert_eq!(prefs.hotkey, "Ctrl+Alt+L");
        assert!(!prefs.close_to_tray && prefs.on_top());
        let old: Prefs = serde_json::from_str(r#"{"close_to_tray":true}"#).unwrap();
        assert!(!old.migrate().close_to_tray);
        let chosen: Prefs = serde_json::from_str(r#"{"close_to_tray":true,"close_to_tray_set":true}"#).unwrap();
        assert!(chosen.migrate().close_to_tray);
    }

    #[cfg(windows)]
    #[test]
    fn hotkeys_never_capture_plain_typing() {
        use super::os::parse_hotkey;
        for ok in ["Ctrl+Alt+L", "Ctrl+Shift+Space", "F9", "Shift+F9", "Super+Alt+4"] {
            assert!(matches!(parse_hotkey(ok), Ok(Some(_))), "{ok}");
        }
        assert_eq!(parse_hotkey(""), Ok(None));
        for refused in ["L", "Shift+L", "Space", "Ctrl+Alt", "Ctrl+Bogus"] {
            assert!(parse_hotkey(refused).is_err(), "{refused}");
        }
    }
}
