//! Envoi vers le navigateur : interface embarquée mise en cache, réponses compressées.

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use flate2::{write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::sync::OnceLock;

/// Empreinte et version compressée d'un fichier de l'interface, calculées au premier envoi.
pub type Packed = (String, Vec<u8>);

fn gzip(data: &[u8], level: Compression) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), level);
    out.write_all(data).and_then(|()| out.finish()).expect("écriture en mémoire")
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|e| e.trim().starts_with("gzip") && !e.ends_with("q=0")))
}

pub fn asset(headers: &HeaderMap, mime: &'static str, body: &'static str, cache: &'static OnceLock<Packed>) -> Response {
    let (tag, packed) = cache.get_or_init(|| {
        let hash: String = Sha256::digest(body.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
        (format!("W/\"{hash}\""), gzip(body.as_bytes(), Compression::best()))
    });
    let mut out = HeaderMap::new();
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    out.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    out.insert(header::ETAG, HeaderValue::from_str(tag).expect("empreinte hexadécimale"));
    out.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'"),
    );
    if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == tag.as_bytes()) {
        return (StatusCode::NOT_MODIFIED, out).into_response();
    }
    if accepts_gzip(headers) {
        out.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        return (out, packed.clone()).into_response();
    }
    (out, body).into_response()
}

/// Les listes JSON sont compressées ; les fichiers servis (audio, ZIP) gardent leurs plages d'octets.
pub async fn compress_json(req: Request, next: Next) -> Response {
    let wanted = accepts_gzip(req.headers());
    let res = next.run(req).await;
    let json = res.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    let file = [header::CONTENT_ENCODING, header::CONTENT_DISPOSITION, header::ACCEPT_RANGES]
        .iter()
        .any(|h| res.headers().contains_key(h));
    if !wanted || !json || file || res.status() != StatusCode::OK {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if bytes.len() < 1024 {
        return Response::from_parts(parts, Body::from(bytes));
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    parts.headers.append(header::VARY, HeaderValue::from_static("accept-encoding"));
    // Une grande liste (samples, packs…) ne doit pas immobiliser le worker Tokio
    // qui sert aussi les requêtes d'écoute et l'interface.
    let packed = if bytes.len() >= 64 * 1024 {
        match tokio::task::spawn_blocking(move || gzip(&bytes, Compression::fast())).await {
            Ok(packed) => packed,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    } else {
        gzip(&bytes, Compression::fast())
    };
    Response::from_parts(parts, Body::from(packed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        pairs.iter().map(|(k, v)| (k.clone(), HeaderValue::from_str(v).unwrap())).collect()
    }

    #[tokio::test]
    async fn assets_are_compressed_and_revalidated() {
        static CACHE: OnceLock<Packed> = OnceLock::new();
        static TEXT: &str = "const a = 1;\nconst a = 1;\nconst a = 1;\n";
        let first = asset(&headers(&[(header::ACCEPT_ENCODING, "br, gzip")]), "text/javascript", TEXT, &CACHE);
        assert_eq!(first.headers()[header::CONTENT_ENCODING], "gzip");
        let tag = first.headers()[header::ETAG].to_str().unwrap().to_string();
        let mut text = String::new();
        let bytes = to_bytes(first.into_body(), usize::MAX).await.unwrap();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
        assert_eq!(text, TEXT);
        let again = asset(&headers(&[(header::IF_NONE_MATCH, &tag)]), "text/javascript", TEXT, &CACHE);
        assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
        let plain = asset(&HeaderMap::new(), "text/javascript", TEXT, &CACHE);
        assert!(!plain.headers().contains_key(header::CONTENT_ENCODING));
    }
}
