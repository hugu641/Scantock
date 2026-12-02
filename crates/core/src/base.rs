//! Ouverture de la base SQLite et utilitaires communs.

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use crate::erreur::Resultat;

/// Migrations intégrées au binaire.
pub(crate) static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Accès à la base de données Scantock.
///
/// Toutes les opérations métier sont des méthodes de cette structure
/// (réparties dans les modules `produits`, `mouvements`, `utilisateurs`...).
#[derive(Clone, Debug)]
pub struct Base {
    pub(crate) pool: SqlitePool,
}

impl Base {
    /// Ouvre (ou crée) la base au chemin indiqué, en mode WAL, et applique les migrations.
    pub async fn ouvrir(chemin: &Path) -> Resultat<Self> {
        let options = SqliteConnectOptions::new()
            .filename(chemin)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await?;
        MIGRATIONS.run(&pool).await?;
        Ok(Self { pool })
    }

    /// Base en mémoire, utilisée pour les tests.
    pub async fn en_memoire() -> Resultat<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        // Une seule connexion : chaque connexion `:memory:` est une base distincte.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        MIGRATIONS.run(&pool).await?;
        Ok(Self { pool })
    }

    /// Accès direct au pool (tests, outils).
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Ferme proprement la base.
    pub async fn fermer(&self) {
        self.pool.close().await;
    }
}

/// Date et heure courantes au format ISO 8601 UTC (millisecondes).
pub fn maintenant() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Nettoie un texte saisi : supprime les espaces en trop et les caractères de contrôle.
pub(crate) fn nettoyer(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

/// Nettoie un code scanné : supprime espaces et caractères de contrôle (préfixes / suffixes de scanner).
pub fn nettoyer_code(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}
