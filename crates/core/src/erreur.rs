//! Erreurs métier de Scantock.
//!
//! Chaque variante porte un message en français destiné à l'utilisateur final.
//! Le serveur se charge de les convertir en réponses HTTP (code + JSON).

use thiserror::Error;

/// Erreur renvoyée par toutes les opérations du cœur.
#[derive(Debug, Error)]
pub enum Erreur {
    /// Ressource introuvable (produit, catégorie...).
    #[error("{0}")]
    Introuvable(String),

    /// Données envoyées invalides.
    #[error("{0}")]
    Invalide(String),

    /// Conflit : code déjà utilisé, nom en double...
    #[error("{0}")]
    Conflit(String),

    /// Un autre article porte déjà ce nom (doublon refusé).
    #[error("Un article « {nom} » existe déjà (code {code}) : deux articles ne peuvent pas porter le même nom.")]
    NomExistant { id: i64, nom: String, code: String },

    /// Stock insuffisant pour effectuer une sortie.
    #[error("Stock insuffisant : {disponible} {unite} disponible(s), {demande} demandé(s)")]
    StockInsuffisant {
        disponible: f64,
        demande: f64,
        unite: String,
    },

    /// Identifiants de connexion incorrects.
    #[error("Code PIN incorrect")]
    PinIncorrect,

    /// Trop de tentatives de connexion.
    #[error("Trop de tentatives, réessayez dans {0} secondes")]
    TropDeTentatives(u64),

    /// Session absente ou expirée.
    #[error("Connexion requise (session absente ou expirée)")]
    NonAuthentifie,

    /// Droits insuffisants.
    #[error("Vous n'avez pas les droits pour cette action")]
    Interdit,

    /// Erreur de base de données inattendue.
    #[error("Erreur de base de données : {0}")]
    BaseDeDonnees(#[from] sqlx::Error),

    /// Erreur de migration.
    #[error("Erreur de migration de la base : {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    /// Toute autre erreur interne.
    #[error("Erreur interne : {0}")]
    Interne(String),
}

impl Erreur {
    /// Raccourci pour une erreur de validation.
    pub fn invalide(msg: impl Into<String>) -> Self {
        Self::Invalide(msg.into())
    }

    /// Raccourci pour une ressource introuvable.
    pub fn introuvable(msg: impl Into<String>) -> Self {
        Self::Introuvable(msg.into())
    }

    /// Raccourci pour un conflit.
    pub fn conflit(msg: impl Into<String>) -> Self {
        Self::Conflit(msg.into())
    }

    /// Convertit une erreur SQLite de contrainte UNIQUE en `Conflit` lisible.
    pub(crate) fn depuis_sqlx(e: sqlx::Error, msg_unique: &str) -> Self {
        if let sqlx::Error::Database(db) = &e {
            if db.is_unique_violation() {
                return Self::Conflit(msg_unique.to_string());
            }
        }
        Self::BaseDeDonnees(e)
    }
}

/// Résultat standard du cœur.
pub type Resultat<T> = Result<T, Erreur>;
