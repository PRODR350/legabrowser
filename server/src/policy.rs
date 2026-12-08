//! Politique du service : réglages d'administration, rôles, filtrage des requêtes et journal.

use crate::auth;
use crate::db::now;
use crate::error::{bad, AppError, Res};
use crate::scan;
use crate::Shared;
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::{header, request::Parts, Extensions, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

pub const PERMS: [(&str, &str); 8] = [
    ("upload", "Importer des packs"),
    ("download", "Télécharger les fichiers (l'écoute reste permise)"),
    ("edit", "Modifier ses packs et ses fichiers"),
    ("edit_all", "Étiqueter et modifier les packs partagés des autres"),
    ("delete", "Supprimer ses packs"),
    ("share", "Partager packs et collections avec tout le monde"),
    ("projects", "Classer les projets"),
    ("scan", "Relancer l'analyse du dossier"),
];

/// Rôles attribuables aux comptes non administrateurs.
pub const ROLES: [(&str, &str); 3] = [("editor", "Éditeur"), ("member", "Membre"), ("reader", "Lecteur")];

pub const MODULES: [(&str, &str); 3] = [("beat", "Rythme"), ("artists", "Artistes"), ("wanted", "Packs voulus")];

fn default_perms(role: &str) -> Vec<String> {
    let all = PERMS.iter().map(|p| p.0);
    match role {
        "editor" => all.map(str::to_string).collect(),
        "reader" => vec!["download".into()],
        _ => all.filter(|p| *p != "edit_all").map(str::to_string).collect(),
    }
}

pub fn is_role(role: &str) -> bool {
    ROLES.iter().any(|r| r.0 == role)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Accès
    /// "open", "invite", "approval", "closed" ; vide : selon la configuration du serveur.
    pub registration: String,
    pub default_role: String,
    pub password_min: u32,
    /// Exige au moins une lettre et un chiffre.
    pub password_mixed: bool,
    pub session_days: u32,
    pub device_days: u32,
    /// Sessions simultanées par compte dans le navigateur ; 0 : sans limite.
    pub max_sessions: u32,
    pub lockout_tries: u32,
    pub lockout_minutes: u32,
    /// Adresses ou réseaux autorisés, un par ligne ; vide : tous.
    pub ip_allow: String,
    /// Lire l'adresse du visiteur dans X-Forwarded-For quand la requête vient d'un proxy local.
    pub trust_proxy: bool,
    pub audit_days: u32,
    pub audit_downloads: bool,
    /// Permissions par rôle ; un rôle absent garde ses permissions d'origine.
    pub roles: BTreeMap<String, Vec<String>>,
    // Expérience
    pub site_name: String,
    pub welcome: String,
    pub announcement: String,
    /// "info" ou "warn".
    pub announcement_level: String,
    pub accent: String,
    pub start_page: String,
    pub modules_off: Vec<String>,
    // Imports et téléchargements
    /// 0 : la limite du serveur.
    pub max_upload_mb: u64,
    /// Place par compte pour ses imports ; 0 : sans limite.
    pub quota_mb: u64,
    pub default_visibility: String,
    /// Extensions écartées à l'import, séparées par des espaces ou des virgules.
    pub blocked_ext: String,
    /// Un import peut compléter le pack partagé d'un autre compte.
    pub merge_others: bool,
    pub zip_downloads: bool,
    pub max_zip_mb: u64,
    /// Chemin du dossier principal sur la machine du serveur (source du volume avec Docker).
    pub library_host_path: String,
    // Service
    pub maintenance: bool,
    pub maintenance_message: String,
    /// Nouvelle analyse périodique du dossier ; 0 : jamais.
    pub rescan_minutes: u32,
    /// Durée de conservation des écoutes converties ; 0 : sans limite de durée.
    pub preview_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            registration: String::new(),
            default_role: "member".into(),
            password_min: 8,
            password_mixed: false,
            session_days: 30,
            device_days: 365,
            max_sessions: 0,
            lockout_tries: 10,
            lockout_minutes: 15,
            ip_allow: String::new(),
            trust_proxy: false,
            audit_days: 90,
            audit_downloads: false,
            roles: BTreeMap::new(),
            site_name: String::new(),
            welcome: String::new(),
            announcement: String::new(),
            announcement_level: "info".into(),
            accent: String::new(),
            start_page: String::new(),
            modules_off: Vec::new(),
            max_upload_mb: 0,
            quota_mb: 0,
            default_visibility: "shared".into(),
            blocked_ext: String::new(),
            merge_others: true,
            zip_downloads: true,
            max_zip_mb: 0,
            library_host_path: String::new(),
            maintenance: false,
            maintenance_message: String::new(),
            rescan_minutes: 0,
            preview_days: 1,
        }
    }
}

fn words(list: &str) -> impl Iterator<Item = &str> {
    list.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|w| !w.is_empty())
}

fn clip(s: &mut String, max: usize) {
    *s = s.trim().chars().take(max).collect();
}

/// "10.0.0.0/8", "192.168.1.20", "fd00::/8".
fn parse_net(rule: &str) -> Option<(IpAddr, u32)> {
    let (ip, bits) = rule.split_once('/').map_or((rule, None), |(a, b)| (a, Some(b)));
    let ip: IpAddr = ip.parse().ok()?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let bits = match bits {
        Some(b) => b.parse().ok().filter(|b| *b <= max)?,
        None => max,
    };
    Some((ip, bits))
}

fn in_net(ip: IpAddr, net: IpAddr, bits: u32) -> bool {
    let same = |a: u128, b: u128, width: u32| bits == 0 || (a ^ b) >> (width - bits) == 0;
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => same(u32::from(a).into(), u32::from(b).into(), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => same(a.into(), b.into(), 128),
        _ => false,
    }
}

impl Settings {
    pub fn load(c: &Connection) -> Settings {
        c.query_row("SELECT value FROM settings WHERE key='service'", [], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, c: &Connection) -> Res<()> {
        let value = serde_json::to_string(self).map_err(anyhow::Error::from)?;
        c.execute(
            "INSERT INTO settings(key,value) VALUES('service',?1) ON CONFLICT(key) DO UPDATE SET value=?1",
            [value],
        )?;
        Ok(())
    }

    /// Ramène chaque valeur dans ses bornes et refuse ce qui ne se comprend pas.
    pub fn check(&mut self) -> Res<()> {
        if !["", "open", "invite", "approval", "closed"].contains(&self.registration.as_str()) {
            return Err(bad("Mode d'inscription inconnu"));
        }
        if !is_role(&self.default_role) {
            return Err(bad("Rôle par défaut inconnu"));
        }
        self.password_min = self.password_min.clamp(8, 64);
        self.session_days = self.session_days.clamp(1, 365);
        self.device_days = self.device_days.clamp(1, 1095);
        self.max_sessions = self.max_sessions.min(100);
        self.lockout_tries = self.lockout_tries.min(100);
        self.lockout_minutes = self.lockout_minutes.clamp(1, 1440);
        self.audit_days = self.audit_days.clamp(1, 3650);
        let rules: Vec<&str> = words(&self.ip_allow).collect();
        if let Some(wrong) = rules.iter().find(|r| parse_net(r).is_none()) {
            return Err(bad(format!("Adresse ou réseau illisible : {wrong}")));
        }
        self.ip_allow = rules.join("\n");
        self.roles.retain(|role, _| is_role(role));
        for perms in self.roles.values_mut() {
            perms.retain(|p| PERMS.iter().any(|k| k.0 == p));
        }
        clip(&mut self.site_name, 40);
        clip(&mut self.welcome, 500);
        clip(&mut self.announcement, 500);
        clip(&mut self.maintenance_message, 300);
        clip(&mut self.library_host_path, 300);
        if self.announcement_level != "warn" {
            self.announcement_level = "info".into();
        }
        let colour = self.accent.len() == 7 && self.accent.starts_with('#') && self.accent[1..].bytes().all(|b| b.is_ascii_hexdigit());
        if !self.accent.is_empty() && !colour {
            return Err(bad("Couleur attendue sous la forme #rrggbb"));
        }
        self.modules_off.retain(|m| MODULES.iter().any(|k| k.0 == m));
        let pages = ["", "home", "explore", "packs", "beat", "artists", "favorites", "recent", "mine", "wanted"];
        if !pages.contains(&self.start_page.as_str()) {
            return Err(bad("Page d'accueil inconnue"));
        }
        if self.default_visibility != "private" {
            self.default_visibility = "shared".into();
        }
        self.blocked_ext = words(&self.blocked_ext)
            .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty() && e.len() <= 12 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
            .collect::<Vec<_>>()
            .join(" ");
        self.max_upload_mb = self.max_upload_mb.min(1 << 20);
        self.quota_mb = self.quota_mb.min(1 << 30);
        self.max_zip_mb = self.max_zip_mb.min(1 << 20);
        self.rescan_minutes = self.rescan_minutes.min(10_080);
        self.preview_days = self.preview_days.min(3650);
        Ok(())
    }

    pub fn role_perms(&self, role: &str) -> Vec<String> {
        self.roles.get(role).cloned().unwrap_or_else(|| default_perms(role))
    }

    /// Permissions d'un compte : celles de son rôle, ajustées par ses exceptions.
    pub fn perms_of(&self, admin: bool, role: &str, grants: &str, denies: &str) -> Vec<String> {
        if admin {
            return PERMS.iter().map(|p| p.0.to_string()).collect();
        }
        let mut out = self.role_perms(role);
        out.extend(words(grants).map(str::to_string));
        out.retain(|p| !words(denies).any(|d| d == p));
        out.sort();
        out.dedup();
        out
    }

    pub fn registration_mode(&self, open_by_config: bool) -> &str {
        match self.registration.as_str() {
            "" if open_by_config => "open",
            "" => "closed",
            mode => mode,
        }
    }

    pub fn off(&self, module: &str) -> bool {
        self.modules_off.iter().any(|m| m == module)
    }

    /// La machine du serveur reste toujours admise.
    pub fn allows(&self, ip: Option<IpAddr>) -> bool {
        if self.ip_allow.is_empty() {
            return true;
        }
        ip.is_some_and(|ip| ip.is_loopback() || words(&self.ip_allow).filter_map(parse_net).any(|(n, b)| in_net(ip, n, b)))
    }

    pub fn blocks(&self, ext: &str) -> bool {
        words(&self.blocked_ext).any(|e| e.eq_ignore_ascii_case(ext))
    }

    pub fn password_problem(&self, password: &str) -> Option<String> {
        let min = self.password_min as usize;
        if password.chars().count() < min || password.len() > 128 {
            return Some(format!("Mot de passe : {min} caractères minimum"));
        }
        let mixed = password.chars().any(char::is_alphabetic) && password.chars().any(|c| c.is_ascii_digit());
        (self.password_mixed && !mixed).then(|| "Mot de passe : au moins une lettre et un chiffre".into())
    }
}

fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}

pub fn client_ip(app: &Shared, headers: &HeaderMap, extensions: &Extensions) -> Option<IpAddr> {
    let trust = app.policy().trust_proxy;
    resolve_ip(trust, headers, extensions)
}

pub fn resolve_ip(trust_proxy: bool, headers: &HeaderMap, extensions: &Extensions) -> Option<IpAddr> {
    let peer = extensions.get::<ConnectInfo<SocketAddr>>()?.0.ip().to_canonical();
    if !trust_proxy || !local(peer) {
        return Some(peer);
    }
    // La dernière adresse est celle que le proxy a ajoutée : les précédentes sont déclaratives.
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .last()
        .and_then(|v| v.trim().parse::<IpAddr>().ok());
    Some(forwarded.map_or(peer, |ip| ip.to_canonical()))
}

/// Adresse et navigateur de l'auteur d'une requête.
pub struct Origin {
    pub ip: Option<IpAddr>,
    pub agent: String,
}

impl Origin {
    pub fn address(&self) -> String {
        self.ip.map(|ip| ip.to_string()).unwrap_or_default()
    }
}

impl FromRequestParts<Shared> for Origin {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Self::Rejection> {
        let agent = parts.headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
        Ok(Origin { ip: client_ip(app, &parts.headers, &parts.extensions), agent: agent.chars().take(200).collect() })
    }
}

/// Journal ; à appeler quand la base n'est pas déjà verrouillée.
pub fn audit(app: &Shared, user: Option<(i64, &str)>, action: &str, detail: &str, ip: &str) {
    let detail: String = detail.chars().take(300).collect();
    let written = app.db.lock().unwrap().execute(
        "INSERT INTO audit(at,user_id,username,action,detail,ip) VALUES(?1,?2,?3,?4,?5,?6)",
        params![now(), user.map(|u| u.0), user.map_or("", |u| u.1), action, detail, ip],
    );
    if let Err(e) = written {
        eprintln!("journal: {e}");
    }
}

/// Filtre commun à toutes les requêtes : adresses autorisées, modules coupés, maintenance.
pub async fn guard(State(app): State<Shared>, req: Request, next: Next) -> Response {
    let ip = client_ip(&app, req.headers(), req.extensions());
    let path = req.uri().path();
    let refused = {
        let p = app.policy();
        if !app.cfg.ignore_ip_rules && !p.allows(ip) {
            Some((StatusCode::FORBIDDEN, "Adresse non autorisée par l'administrateur".to_string()))
        } else if (p.off("wanted") && path.starts_with("/api/wanted")) || (p.off("artists") && path.starts_with("/api/projects")) {
            Some((StatusCode::NOT_FOUND, "Fonction désactivée par l'administrateur".to_string()))
        } else {
            None
        }
    };
    if let Some((status, message)) = refused {
        return AppError(status, message).into_response();
    }
    // En maintenance, on peut toujours se connecter, écouter et glisser un son vers FL Studio.
    let reading = matches!(*req.method(), Method::GET | Method::HEAD)
        || ["/api/auth/login", "/api/auth/logout", "/api/auth/device"].contains(&path)
        || path.ends_with("/ticket");
    let message = {
        let p = app.policy();
        (p.maintenance && !reading && path.starts_with("/api/")).then(|| p.maintenance_message.clone())
    };
    if let Some(message) = message {
        if !auth::lookup(&app, req.headers()).ok().flatten().is_some_and(|u| u.is_admin) {
            let message = if message.is_empty() { "Maintenance en cours : modifications suspendues".into() } else { message };
            return AppError(StatusCode::SERVICE_UNAVAILABLE, message).into_response();
        }
    }
    let mut response = next.run(req).await;
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}

const MAX_PREVIEW_BYTES: u64 = 512 << 20;

/// Conserve les copies récentes pour une seconde écoute, avec une limite de taille.
fn purge_previews(dir: &Path, days: u32, max_bytes: u64) -> std::io::Result<()> {
    let mut files = Vec::new();
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir)?.filter_map(Result::ok) {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() { continue; }
        let Ok(modified) = meta.modified() else { continue };
        let age = modified.elapsed().unwrap_or_default();
        let expired = days > 0 && age > Duration::from_secs(u64::from(days) * 86_400);
        let abandoned = entry.path().extension().is_some_and(|ext| ext == "part")
            && age > Duration::from_secs(15 * 60);
        if expired || abandoned {
            if std::fs::remove_file(entry.path()).is_ok() { continue; }
        }
        total = total.saturating_add(meta.len());
        files.push((modified, age, meta.len(), entry.path()));
    }
    files.sort_unstable_by_key(|file| file.0);
    for (_, age, size, path) in files {
        if total <= max_bytes { break; }
        // Une conversion ou une réponse en cours peut encore utiliser le fichier.
        if age < Duration::from_secs(15 * 60) { continue; }
        if std::fs::remove_file(path).is_ok() { total = total.saturating_sub(size); }
    }
    Ok(())
}

/// Efface les sessions échues, le journal trop ancien et les écoutes converties périmées.
pub fn purge(app: &Shared) -> Res<()> {
    let (audit_days, preview_days) = {
        let p = app.policy();
        (p.audit_days, p.preview_days)
    };
    {
        let c = app.db.lock().unwrap();
        c.execute("DELETE FROM sessions WHERE expires<=?1", [now()])?;
        c.execute("DELETE FROM audit WHERE at<?1", [now() - i64::from(audit_days) * 86_400])?;
    }
    crate::storage::forget_streams(app);
    purge_previews(&app.cfg.data_dir.join("preview"), preview_days, MAX_PREVIEW_BYTES)?;
    Ok(())
}

pub async fn housekeeping(app: Shared) {
    let (mut scanned, mut purged) = (Instant::now(), None::<Instant>);
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        if purged.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            let _ = purge(&app);
            purged = Some(Instant::now());
        }
        let every = u64::from(app.policy().rescan_minutes) * 60;
        if every > 0 && scanned.elapsed() >= Duration::from_secs(every) && !app.scan.running.load(SeqCst) {
            scan::request(&app, false);
            scanned = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cache_removes_expired_parts_and_oldest_excess() {
        use std::fs::{FileTimes, OpenOptions};
        use std::time::SystemTime;
        let dir = std::env::temp_dir().join(format!("legabrowser-preview-purge-{}", auth::random_token()));
        std::fs::create_dir(&dir).unwrap();
        let write = |name: &str, age: Duration| {
            let path = dir.join(name);
            std::fs::write(&path, [0u8; 8]).unwrap();
            OpenOptions::new().write(true).open(&path).unwrap().set_times(
                FileTimes::new().set_modified(SystemTime::now() - age),
            ).unwrap();
            path
        };
        let expired = write("expired.wav", Duration::from_secs(2 * 86_400));
        let part = write("unfinished.part", Duration::from_secs(3600));
        let old = write("old.wav", Duration::from_secs(3600));
        let recent = write("recent.wav", Duration::from_secs(60));
        purge_previews(&dir, 1, 8).unwrap();
        assert!(!expired.exists());
        assert!(!part.exists());
        assert!(!old.exists());
        assert!(recent.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn address_rules() {
        let mut s = Settings { ip_allow: "10.0.0.0/8, 192.168.1.20 fd00::/8".into(), ..Default::default() };
        assert!(s.check().is_ok());
        for (ip, allowed) in [("10.0.0.9", true), ("192.168.1.20", true), ("192.168.1.21", false), ("fd12::1", true), ("8.8.8.8", false), ("127.0.0.1", true)] {
            assert_eq!(s.allows(Some(ip.parse().unwrap())), allowed, "{ip}");
        }
        assert!(!s.allows(None));
        assert!(Settings::default().allows(None));
        s.ip_allow = "10.0.0.0/40".into();
        assert!(s.check().is_err());
    }

    #[test]
    fn roles_and_exceptions() {
        let s = Settings::default();
        assert!(!s.perms_of(false, "member", "", "").contains(&"edit_all".to_string()));
        assert_eq!(s.perms_of(false, "reader", "", ""), ["download"]);
        assert_eq!(s.perms_of(false, "reader", "upload", "download"), ["upload"]);
        assert_eq!(s.perms_of(true, "", "", "upload").len(), PERMS.len());
    }
}
