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
internal!(rusqlite::Error, std::io::Error, anyhow::Error, tokio::task::JoinError, zip::result::ZipError);
