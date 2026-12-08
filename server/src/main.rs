mod admin;
mod analyze;
mod auth;
mod avatars;
mod collections;
mod db;
mod dedup;
mod error;
mod covers;
mod formats;
mod home;
mod layout;
mod meta;
mod packs;
mod policy;
mod projects;
mod samples;
mod scan;
mod search;
mod storage;
mod tidy;
mod unpack;
mod wanted;
mod web;

use crate::error::{bad, forbidden, Res};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::HeaderMap;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard};

pub struct Config {
    pub library_dir: PathBuf,
    pub data_dir: PathBuf,
    pub allow_registration: bool,
    pub secure_cookie: bool,
    pub max_upload: u64,
    /// Secours si une règle d'adresses enferme tout le monde dehors.
    pub ignore_ip_rules: bool,
}

pub struct App {
    pub cfg: Config,
    pub db: Mutex<Connection>,
    pub scan: scan::ScanState,
    pub tickets: Mutex<HashMap<String, (i64, i64, auth::User)>>,
    pub policy: RwLock<policy::Settings>,
    /// Essais de connexion ratés : nombre et début de la période.
    pub attempts: Mutex<HashMap<String, (u32, i64)>>,
}

pub type Shared = Arc<App>;

impl App {
    pub fn new(cfg: Config, db: Connection) -> App {
        let policy = RwLock::new(policy::Settings::load(&db));
        App { cfg, db: Mutex::new(db), scan: Default::default(), tickets: Default::default(), policy, attempts: Default::default() }
    }

    /// À relâcher avant de verrouiller la base.
    pub fn policy(&self) -> RwLockReadGuard<'_, policy::Settings> {
        self.policy.read().unwrap()
    }

    /// Le dossier principal choisi dans l'interface prime sur la configuration.
    pub fn library_dir(&self) -> PathBuf {
        self.db
            .lock()
            .unwrap()
            .query_row("SELECT value FROM settings WHERE key='library_dir'", [], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.cfg.library_dir.clone())
    }
}

fn env(name: &str, default: &str) -> String {
    std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string())
}

async fn status(State(app): State<Shared>, user: auth::User) -> Res<Json<serde_json::Value>> {
    let dir = app.library_dir();
    let (samples, errors): (i64, i64) = app.db.lock().unwrap().query_row(
        "SELECT COUNT(*), IFNULL(SUM(status=2),0) FROM samples",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(Json(serde_json::json!({
        "scanning": app.scan.running.load(SeqCst),
        "done": app.scan.done.load(SeqCst),
        "total": app.scan.total.load(SeqCst),
        "samples": samples,
        "errors": errors,
        "library_ok": dir.is_dir(),
        "library_dir": user.is_admin.then(|| dir.to_string_lossy().into_owned()),
    })))
}

async fn rescan(State(app): State<Shared>, user: auth::User) -> Res<Json<()>> {
    user.need("scan")?;
    scan::request(&app, false);
    Ok(Json(()))
}

#[derive(serde::Deserialize)]
struct Library {
    path: String,
}

async fn set_library(State(app): State<Shared>, user: auth::User, Json(l): Json<Library>) -> Res<Json<()>> {
    if !user.is_admin {
        return Err(forbidden());
    }
    let path = PathBuf::from(l.path.trim().trim_matches('"'));
    if !path.is_absolute() || !path.is_dir() {
        return Err(bad("Dossier introuvable sur le serveur (chemin absolu attendu)"));
    }
    app.db.lock().unwrap().execute(
        "INSERT INTO settings(key,value) VALUES('library_dir',?1) ON CONFLICT(key) DO UPDATE SET value=?1",
        [path.to_string_lossy().into_owned()],
    )?;
    scan::request(&app, true);
    Ok(Json(()))
}

macro_rules! asset {
    ($file:literal, $mime:literal) => {
        get(|headers: HeaderMap| async move {
            static PACKED: std::sync::OnceLock<web::Packed> = std::sync::OnceLock::new();
            web::asset(&headers, $mime, include_str!(concat!("../static/", $file)), &PACKED)
        })
    };
}

fn router(app: Shared) -> Router {
    Router::new()
        .route("/", asset!("index.html", "text/html; charset=utf-8"))
        .route("/app.js", asset!("app.js", "text/javascript; charset=utf-8"))
        .route("/midi.js", asset!("midi.js", "text/javascript; charset=utf-8"))
        .route("/player.js", asset!("player.js", "text/javascript; charset=utf-8"))
        .route("/beat.js", asset!("beat.js", "text/javascript; charset=utf-8"))
        .route("/beat-ui.js", asset!("beat-ui.js", "text/javascript; charset=utf-8"))
        .route("/chords.js", asset!("chords.js", "text/javascript; charset=utf-8"))
        .route("/chords-ui.js", asset!("chords-ui.js", "text/javascript; charset=utf-8"))
        .route("/artists.js", asset!("artists.js", "text/javascript; charset=utf-8"))
        .route("/home.js", asset!("home.js", "text/javascript; charset=utf-8"))
        .route("/wanted.js", asset!("wanted.js", "text/javascript; charset=utf-8"))
        .route("/settings.js", asset!("settings.js", "text/javascript; charset=utf-8"))
        .route("/admin.js", asset!("admin.js", "text/javascript; charset=utf-8"))
        .route("/tools.js", asset!("tools.js", "text/javascript; charset=utf-8"))
        .route("/logo.svg", asset!("logo.svg", "image/svg+xml"))
        .route("/style.css", asset!("style.css", "text/css; charset=utf-8"))
        .route("/health", get(|| async { "ok" }))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/device", post(auth::device))
        .route("/api/auth/password", post(auth::password))
        .route("/api/auth/sessions", get(auth::sessions))
        .route("/api/auth/sessions/{id}", delete(auth::revoke))
        .route("/api/auth/avatar", put(avatars::save).delete(avatars::remove).layer(DefaultBodyLimit::max(avatars::LIMIT)))
        .route("/api/avatars", get(avatars::list))
        .route("/api/avatars/{id}", get(avatars::image))
        .route("/api/vendors", get(admin::vendors).post(admin::add_vendor))
        .route("/api/vendors/{id}", patch(admin::edit_vendor).delete(admin::delete_vendor))
        .route("/api/admin/overview", get(admin::overview))
        .route("/api/admin/settings", get(admin::settings).put(admin::save_settings))
        .route("/api/admin/users", get(admin::users).post(admin::add_user))
        .route("/api/admin/users/{id}", patch(admin::edit_user).delete(admin::delete_user))
        .route("/api/admin/users/{id}/sessions", delete(admin::sign_out))
        .route("/api/admin/invites", get(admin::invites).post(admin::add_invite))
        .route("/api/admin/invites/{id}", delete(admin::delete_invite))
        .route("/api/admin/audit", get(admin::journal))
        .route("/api/admin/maintenance", post(admin::maintenance))
        .route("/api/admin/backup", get(admin::backup))
        .route("/api/admin/packs", get(admin::packs))
        .route("/api/admin/packs/bulk", post(admin::bulk))
        .route("/api/admin/packs/{id}/cover", put(admin::upload_cover).layer(DefaultBodyLimit::max(covers::UPLOAD_LIMIT)))
        .route("/api/admin/tidy", get(tidy::preview).post(tidy::apply))
        .route("/api/admin/doubles", get(tidy::doubles_preview).post(tidy::doubles_apply))
        .route("/api/admin/foreign-projects", get(tidy::foreign_preview).post(tidy::foreign_delete))
        .route("/api/status", get(status))
        .route("/api/scan", post(rescan))
        .route("/api/settings/library", put(set_library))
        .route("/api/samples", get(search::search))
        .route("/api/samples/{id}", get(search::get_one).patch(samples::edit))
        .route("/api/samples/{id}/audio", get(samples::audio))
        .route("/api/samples/{id}/contents", get(samples::contents))
        .route("/api/samples/{id}/notes", get(samples::notes))
        .route("/api/samples/{id}/download", get(samples::download))
        .route("/api/samples/{id}/ticket", post(samples::ticket))
        .route("/api/samples/{id}/favorite", put(samples::favorite).delete(samples::unfavorite))
        .route("/api/tickets/{token}", get(samples::redeem))
        .route("/api/facets", get(search::facets))
        .route("/api/folders", get(search::folders))
        .route("/api/projects", get(projects::list).put(projects::update))
        .route("/api/home", get(home::get))
        .route("/api/packs", get(packs::list).post(packs::upload).layer(DefaultBodyLimit::disable()))
        .route("/api/packs/check", post(packs::check).layer(DefaultBodyLimit::max(16 << 20)))
        .route("/api/packs/groups", post(packs::groups).layer(DefaultBodyLimit::max(16 << 20)))
        .route("/api/packs/parts/{upload}", put(packs::part).layer(DefaultBodyLimit::max(packs::CHUNK + 1024)))
        .route("/api/packs/{id}", patch(packs::edit).delete(packs::delete))
        .route("/api/packs/{id}/zip", get(packs::zip_pack))
        .route("/api/packs/{id}/cover", get(packs::cover))
        .route("/api/collections", get(collections::list).post(collections::create))
        .route("/api/collections/{id}", patch(collections::update).delete(collections::delete))
        .route("/api/collections/{id}/zip", get(collections::zip))
        .route("/api/collections/{id}/samples/{sample}", put(collections::add).delete(collections::remove))
        .route("/api/searches", get(collections::searches).post(collections::save_search))
        .route("/api/searches/{id}", delete(collections::delete_search))
        .route("/api/wanted", get(wanted::list).post(wanted::add))
        .route("/api/wanted/{id}", delete(wanted::delete))
        .route("/api/wanted/{id}/claim", post(wanted::claim).delete(wanted::unclaim))
        .layer(axum::middleware::from_fn(web::compress_json))
        .layer(axum::middleware::from_fn_with_state(app.clone(), policy::guard))
        .with_state(app)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = Config {
        library_dir: std::path::absolute(env("LS_LIBRARY_DIR", "library"))?,
        data_dir: std::path::absolute(env("LS_DATA_DIR", "data"))?,
        allow_registration: env("LS_ALLOW_REGISTRATION", "true") != "false",
        secure_cookie: env("LS_SECURE_COOKIE", "false") == "true",
        max_upload: env("LS_MAX_UPLOAD_MB", "20480").parse::<u64>()?.saturating_mul(1024 * 1024),
        ignore_ip_rules: env("LS_IGNORE_IP_RULES", "") == "1",
    };
    let _ = std::fs::remove_dir_all(cfg.data_dir.join("tmp"));
    for dir in ["uploads", "preview", "tmp"] {
        std::fs::create_dir_all(cfg.data_dir.join(dir))?;
    }
    let db = db::open(&cfg.data_dir.join("legasplice.db"))?;
    db.execute("UPDATE samples SET status=0 WHERE status=2", [])?;
    let app = Arc::new(App::new(cfg, db));
    let _ = std::fs::create_dir_all(&app.cfg.library_dir);
    storage::startup(&app);
    let bind = env("LS_BIND", "127.0.0.1:8787");
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    println!("LegaBrowser : http://{bind}  (dossier principal : {})", app.library_dir().display());
    scan::request(&app, false);
    tokio::spawn(policy::housekeeping(app.clone()));
    let service = router(app).into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(listener, service).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
