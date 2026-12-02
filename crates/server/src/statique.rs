//! Interface web intégrée au binaire (fichiers compilés de `frontend/dist`).

use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

/// Fichiers de l'interface web. Le dossier est choisi par `build.rs`.
#[derive(rust_embed::RustEmbed)]
#[folder = "$SCANTOCK_FRONTEND_DIR"]
struct Interface;

/// Sert un fichier de l'interface ; les routes inconnues renvoient `index.html`
/// (application monopage).
pub async fn servir(uri: Uri) -> Response {
    let chemin = uri.path().trim_start_matches('/');
    let chemin = if chemin.is_empty() {
        "index.html"
    } else {
        chemin
    };
    if let Some(f) = Interface::get(chemin) {
        return reponse(chemin, f.data.into_owned());
    }
    // Un fichier avec extension absent : vraie 404.
    let dernier = chemin.rsplit('/').next().unwrap_or("");
    if dernier.contains('.') {
        return (StatusCode::NOT_FOUND, "Fichier introuvable").into_response();
    }
    match Interface::get("index.html") {
        Some(f) => reponse("index.html", f.data.into_owned()),
        None => (StatusCode::NOT_FOUND, "Interface introuvable").into_response(),
    }
}

fn reponse(chemin: &str, octets: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(chemin).first_or_octet_stream();
    // Les fichiers de `assets/` ont un nom haché : cache long. Le reste : revalidation.
    let cache = if chemin.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut r = octets.into_response();
    if let Ok(v) = HeaderValue::from_str(mime.as_ref()) {
        r.headers_mut().insert(header::CONTENT_TYPE, v);
    }
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    r
}
