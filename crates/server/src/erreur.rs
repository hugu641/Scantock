//! Conversion des erreurs en réponses HTTP JSON (messages en français).

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use scantock_core::Erreur;

/// Erreur renvoyée par les routes de l'API.
#[derive(Debug)]
pub struct ApiErreur {
    pub statut: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// Article concerné (doublon de nom : l'article qui existe déjà).
    pub produit_id: Option<i64>,
}

impl ApiErreur {
    /// Construit une erreur avec un statut HTTP explicite.
    pub fn new(statut: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            statut,
            code,
            message: message.into(),
            produit_id: None,
        }
    }

    /// Requête invalide (400).
    pub fn invalide(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalide", message)
    }

    /// Ressource introuvable (404).
    pub fn introuvable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "introuvable", message)
    }

    /// Erreur interne (500) : le détail est journalisé, pas renvoyé au client.
    pub fn interne(detail: impl std::fmt::Display) -> Self {
        tracing::error!("erreur interne : {detail}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "interne",
            "Erreur interne du serveur",
        )
    }
}

impl From<Erreur> for ApiErreur {
    fn from(e: Erreur) -> Self {
        let (statut, code) = match &e {
            Erreur::Introuvable(_) => (StatusCode::NOT_FOUND, "introuvable"),
            Erreur::Invalide(_) => (StatusCode::BAD_REQUEST, "invalide"),
            Erreur::Conflit(_) => (StatusCode::CONFLICT, "conflit"),
            Erreur::NomExistant { id, .. } => {
                let mut a = Self::new(StatusCode::CONFLICT, "nom_existant", e.to_string());
                a.produit_id = Some(*id);
                return a;
            }
            Erreur::StockInsuffisant { .. } => (StatusCode::CONFLICT, "stock_insuffisant"),
            Erreur::PinIncorrect => (StatusCode::UNAUTHORIZED, "pin_incorrect"),
            Erreur::TropDeTentatives(_) => (StatusCode::TOO_MANY_REQUESTS, "trop_de_tentatives"),
            Erreur::NonAuthentifie => (StatusCode::UNAUTHORIZED, "non_authentifie"),
            Erreur::Interdit => (StatusCode::FORBIDDEN, "interdit"),
            Erreur::BaseDeDonnees(_) | Erreur::Migration(_) | Erreur::Interne(_) => {
                return Self::interne(e);
            }
        };
        Self::new(statut, code, e.to_string())
    }
}

impl From<JsonRejection> for ApiErreur {
    fn from(r: JsonRejection) -> Self {
        let message = match &r {
            JsonRejection::MissingJsonContentType(_) => {
                "Le contenu doit être au format JSON (Content-Type: application/json)".to_string()
            }
            JsonRejection::JsonSyntaxError(_) => "JSON mal formé".to_string(),
            JsonRejection::JsonDataError(e) => format!("Données invalides : {}", e.body_text()),
            _ => format!("Requête invalide : {}", r.body_text()),
        };
        Self::invalide(message)
    }
}

impl From<QueryRejection> for ApiErreur {
    fn from(r: QueryRejection) -> Self {
        Self::invalide(format!("Paramètres invalides : {}", r.body_text()))
    }
}

impl From<PathRejection> for ApiErreur {
    fn from(r: PathRejection) -> Self {
        Self::invalide(format!("Chemin invalide : {}", r.body_text()))
    }
}

impl From<std::io::Error> for ApiErreur {
    fn from(e: std::io::Error) -> Self {
        Self::interne(e)
    }
}

impl IntoResponse for ApiErreur {
    fn into_response(self) -> Response {
        (
            self.statut,
            Json(match self.produit_id {
                Some(id) => json!({ "erreur": self.message, "code": self.code, "produit_id": id }),
                None => json!({ "erreur": self.message, "code": self.code }),
            }),
        )
            .into_response()
    }
}

/// Résultat des routes de l'API.
pub type ApiResultat<T> = Result<T, ApiErreur>;
