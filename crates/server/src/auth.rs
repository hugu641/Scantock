//! Authentification par jeton et extracteurs Axum.

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Uri};
use axum::Json;
use serde::de::DeserializeOwned;

use scantock_core::modeles::{Role, Utilisateur};
use scantock_core::Erreur;

use crate::erreur::ApiErreur;
use crate::etat::Etat;

/// Extrait le jeton d'une requête : en-tête `Authorization: Bearer …`,
/// ou paramètre `?jeton=…` (WebSocket, téléchargements, images).
pub fn extraire_jeton(headers: &HeaderMap, uri: &Uri) -> Option<String> {
    if let Some(v) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(j) = v.strip_prefix("Bearer ") {
            return Some(j.trim().to_string());
        }
    }
    uri.query().and_then(|q| {
        q.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == "jeton").then(|| v.to_string())
        })
    })
}

/// Utilisateur authentifié (extracteur : refuse la requête sinon).
pub struct Auth(pub Utilisateur);

impl Auth {
    /// Exige au minimum le rôle indiqué.
    pub fn exiger(&self, role: Role) -> Result<&Utilisateur, ApiErreur> {
        if self.0.role >= role {
            Ok(&self.0)
        } else {
            Err(Erreur::Interdit.into())
        }
    }
}

impl FromRequestParts<Etat> for Auth {
    type Rejection = ApiErreur;

    async fn from_request_parts(parts: &mut Parts, etat: &Etat) -> Result<Self, Self::Rejection> {
        let jeton = extraire_jeton(&parts.headers, &parts.uri).ok_or(Erreur::NonAuthentifie)?;
        // Un jeton valide est hexadécimal de 64 caractères : on évite une requête inutile.
        if jeton.len() != 64 || !jeton.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Erreur::NonAuthentifie.into());
        }
        Ok(Auth(etat.base.session(&jeton).await?))
    }
}

/// Corps JSON dont les erreurs de désérialisation sont traduites en français.
pub struct JsonFr<T>(pub T);

impl<T, S> FromRequest<S> for JsonFr<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiErreur;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(v) = Json::<T>::from_request(req, state).await?;
        Ok(JsonFr(v))
    }
}
