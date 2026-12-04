use crate::db::now;
use crate::error::{bad, AppError, Res};
use crate::Shared;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, SaltString};
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use axum::extract::{FromRequestParts, State};
use axum::http::{header, request::Parts, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SESSION_SECONDS: i64 = 30 * 24 * 3600;
const DEVICE_SECONDS: i64 = 365 * 24 * 3600;
const COOKIE: &str = "ls_session";

#[derive(Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
}

pub fn random_token() -> String {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).expect("générateur aléatoire indisponible");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|x| format!("{x:02x}")).collect()
}

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|p| p.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_string))
}

fn lookup(app: &Shared, headers: &HeaderMap) -> Res<Option<User>> {
    let Some(token) = cookie_token(headers) else { return Ok(None) };
    let c = app.db.lock().unwrap();
    Ok(c.query_row(
        "SELECT u.id,u.username,u.is_admin FROM sessions s JOIN users u ON u.id=s.user_id
         WHERE s.token=?1 AND s.expires>?2",
        params![digest(&token), now()],
        |r| Ok(User { id: r.get(0)?, username: r.get(1)?, is_admin: r.get(2)? }),
    )
    .optional()?)
}

impl FromRequestParts<Shared> for User {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Self::Rejection> {
        lookup(app, &parts.headers)?
            .ok_or_else(|| AppError(StatusCode::UNAUTHORIZED, "Connexion requise".into()))
    }
}

#[derive(Deserialize)]
pub struct Credentials {
    username: String,
    password: String,
}

fn user_count(app: &Shared) -> Res<i64> {
    Ok(app.db.lock().unwrap().query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
}

pub async fn me(State(app): State<Shared>, headers: HeaderMap) -> Res<impl IntoResponse> {
    let user = lookup(&app, &headers)?;
    let first = user_count(&app)? == 0;
    Ok(Json(serde_json::json!({
        "user": user,
        "first_user": first,
        "registration_open": first || app.cfg.allow_registration,
    })))
}

fn session(app: &Shared, user: User) -> Res<impl IntoResponse> {
    let token = open_session(app, user.id, SESSION_SECONDS)?;
    let secure = if app.cfg.secure_cookie { "; Secure" } else { "" };
    let cookie = format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_SECONDS}{secure}"
    );
    Ok(([(header::SET_COOKIE, cookie)], Json(user)))
}

fn open_session(app: &Shared, user: i64, seconds: i64) -> Res<String> {
    let token = random_token();
    let c = app.db.lock().unwrap();
    c.execute("DELETE FROM sessions WHERE expires<=?1", [now()])?;
    c.execute(
        "INSERT INTO sessions(token,user_id,expires) VALUES(?1,?2,?3)",
        params![digest(&token), user, now() + seconds],
    )?;
    Ok(token)
}

/// Session de l'application Windows : la synchronisation de l'onglet FL tourne sans navigateur.
pub async fn device(State(app): State<Shared>, user: User) -> Res<Json<serde_json::Value>> {
    let token = open_session(&app, user.id, DEVICE_SECONDS)?;
    Ok(Json(serde_json::json!({ "token": token })))
}

pub async fn register(State(app): State<Shared>, Json(c): Json<Credentials>) -> Res<impl IntoResponse> {
    let name = c.username.trim().to_string();
    if !(2..=32).contains(&name.chars().count())
        || !name.chars().all(|ch| ch.is_alphanumeric() || "-_. ".contains(ch))
    {
        return Err(bad("Pseudo : 2 à 32 caractères (lettres, chiffres, - _ .)"));
    }
    if !(8..=128).contains(&c.password.len()) {
        return Err(bad("Mot de passe : 8 caractères minimum"));
    }
    let password = c.password;
    let hash = tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("{e}"))
    })
    .await??;
    let user = {
        let db = app.db.lock().unwrap();
        let count: i64 = db.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        if count > 0 && !app.cfg.allow_registration {
            return Err(bad("Les inscriptions sont fermées"));
        }
        let inserted = db.execute(
            "INSERT OR IGNORE INTO users(username,pass_hash,is_admin,created_at) VALUES(?1,?2,?3,?4)",
            params![name, hash, count == 0, now()],
        )?;
        if inserted == 0 {
            return Err(bad("Ce pseudo est déjà pris"));
        }
        User { id: db.last_insert_rowid(), username: name, is_admin: count == 0 }
    };
    session(&app, user)
}

pub async fn login(State(app): State<Shared>, Json(c): Json<Credentials>) -> Res<impl IntoResponse> {
    let row: Option<(User, String)> = app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id,username,is_admin,pass_hash FROM users WHERE username=?1",
            [c.username.trim()],
            |r| Ok((User { id: r.get(0)?, username: r.get(1)?, is_admin: r.get(2)? }, r.get(3)?)),
        )
        .optional()?;
    let password = c.password;
    let user = tokio::task::spawn_blocking(move || {
        row.filter(|(_, hash)| {
            PasswordHash::new(hash)
                .is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
        })
        .map(|r| r.0)
    })
    .await?;
    match user {
        Some(u) => session(&app, u),
        None => {
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            Err(AppError(StatusCode::UNAUTHORIZED, "Identifiants incorrects".into()))
        }
    }
}

pub async fn logout(State(app): State<Shared>, headers: HeaderMap) -> Res<impl IntoResponse> {
    if let Some(t) = cookie_token(&headers) {
        app.db.lock().unwrap().execute("DELETE FROM sessions WHERE token=?1", [digest(&t)])?;
    }
    let cookie = format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
    Ok(([(header::SET_COOKIE, cookie)], Json(serde_json::json!({}))))
}
