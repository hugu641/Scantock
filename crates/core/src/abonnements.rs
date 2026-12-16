//! Abonnements aux notifications Web Push.

use serde::{Deserialize, Serialize};

use crate::base::{maintenant, Base};
use crate::erreur::{Erreur, Resultat};

/// Abonnement d'un appareil (tel que fourni par `PushSubscription.toJSON()`).
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AbonnementPush {
    #[serde(default)]
    pub utilisateur_id: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

impl Base {
    /// Enregistre (ou rattache à cet utilisateur) l'abonnement d'un appareil.
    pub async fn ajouter_abonnement_push(
        &self,
        utilisateur_id: i64,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
    ) -> Resultat<()> {
        if !endpoint.starts_with("https://") || endpoint.len() > 2000 {
            return Err(Erreur::invalide("Adresse d'abonnement invalide"));
        }
        if p256dh.is_empty() || auth.is_empty() || p256dh.len() > 200 || auth.len() > 100 {
            return Err(Erreur::invalide("Clés d'abonnement invalides"));
        }
        sqlx::query(
            "INSERT INTO abonnements_push (utilisateur_id, endpoint, p256dh, auth, cree_le) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(endpoint) DO UPDATE SET utilisateur_id = excluded.utilisateur_id, \
             p256dh = excluded.p256dh, auth = excluded.auth",
        )
        .bind(utilisateur_id)
        .bind(endpoint)
        .bind(p256dh)
        .bind(auth)
        .bind(maintenant())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Supprime l'abonnement d'un appareil.
    pub async fn supprimer_abonnement_push(&self, endpoint: &str) -> Resultat<()> {
        sqlx::query("DELETE FROM abonnements_push WHERE endpoint = ?")
            .bind(endpoint)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Tous les abonnements.
    pub async fn abonnements_push(&self) -> Resultat<Vec<AbonnementPush>> {
        Ok(
            sqlx::query_as("SELECT utilisateur_id, endpoint, p256dh, auth FROM abonnements_push")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Abonnements d'un utilisateur.
    pub async fn abonnements_push_de(&self, utilisateur_id: i64) -> Resultat<Vec<AbonnementPush>> {
        Ok(sqlx::query_as(
            "SELECT utilisateur_id, endpoint, p256dh, auth FROM abonnements_push WHERE utilisateur_id = ?",
        )
        .bind(utilisateur_id)
        .fetch_all(&self.pool)
        .await?)
    }
}
