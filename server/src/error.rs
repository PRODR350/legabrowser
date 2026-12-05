use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

pub struct AppError(pub StatusCode, pub String);

pub type Res<T> = Result<T, AppError>;

pub fn bad(msg: impl Into<String>) -> AppError {
    AppError(StatusCode::BAD_REQUEST, msg.into())
}
pub fn forbidden() -> AppError {
    AppError(StatusCode::FORBIDDEN, "Action non autorisée".into())
}
pub fn not_found() -> AppError {
    AppError(StatusCode::NOT_FOUND, "Introuvable".into())
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

macro_rules! internal {
    ($($t:ty),*) => {$(
        impl From<$t> for AppError {
            fn from(e: $t) -> Self {
                eprintln!("erreur interne: {e}");
                AppError(StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne".into())
            }
        }
    )*};
}
internal!(anyhow::Error, tokio::task::JoinError, zip::result::ZipError);

const FULL: &str = "Plus de place sur le disque du serveur";

fn told(status: StatusCode, message: String, cause: &dyn std::fmt::Display) -> AppError {
    eprintln!("erreur interne: {cause}");
    AppError(status, message)
}

// Les erreurs de fichier du système ne citent aucun chemin : leur cause peut être montrée.
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let message = match e.kind() {
            K::StorageFull | K::QuotaExceeded => FULL.into(),
            K::PermissionDenied => "Le serveur n'a pas le droit d'accéder à ce dossier".into(),
            K::ReadOnlyFilesystem => "Dossier en lecture seule sur le serveur".into(),
            K::InvalidFilename => "Nom de fichier trop long ou refusé par le disque du serveur".into(),
            _ => format!("Erreur de fichier sur le serveur : {e}"),
        };
        let status = if message == FULL { StatusCode::INSUFFICIENT_STORAGE } else { StatusCode::INTERNAL_SERVER_ERROR };
        told(status, message, &e)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        let (status, message) = match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => (StatusCode::INSUFFICIENT_STORAGE, FULL),
            Some(rusqlite::ErrorCode::ReadOnly) => (StatusCode::INTERNAL_SERVER_ERROR, "Base de données en lecture seule"),
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne"),
        };
        told(status, message.into(), &e)
    }
}
