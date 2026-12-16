//! Utilisateurs, codes PIN et sessions.

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::base::{maintenant, nettoyer, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::{DonneesUtilisateur, Role, Utilisateur};

/// Durée de validité d'une session (jours).
const DUREE_SESSION_JOURS: i64 = 30;

/// Vérifie le format d'un PIN : 4 à 8 chiffres.
fn valider_pin(pin: &str) -> Resultat<()> {
    if !(4..=8).contains(&pin.len()) || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(Erreur::invalide("Le code PIN doit contenir 4 à 8 chiffres"));
    }
    Ok(())
}

/// Hache un PIN avec Argon2 (dans un thread dédié : l'opération est volontairement lente).
async fn hacher_pin(pin: String) -> Resultat<String> {
    tokio::task::spawn_blocking(move || {
        let sel = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(pin.as_bytes(), &sel)
            .map(|h| h.to_string())
            .map_err(|e| Erreur::Interne(format!("hachage du PIN : {e}")))
    })
    .await
    .map_err(|e| Erreur::Interne(e.to_string()))?
}

/// Vérifie un PIN contre son hash.
async fn pin_correspond(pin: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash)
            .map(|h| {
                Argon2::default()
                    .verify_password(pin.as_bytes(), &h)
                    .is_ok()
            })
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

/// Empreinte SHA-256 (hexadécimale) d'un jeton de session.
fn empreinte_jeton(jeton: &str) -> String {
    hex::encode(Sha256::digest(jeton.as_bytes()))
}

type LigneUtilisateur = (i64, String, String, String);

fn depuis_ligne((id, nom, role, cree_le): LigneUtilisateur) -> Utilisateur {
    Utilisateur {
        id,
        nom,
        role: Role::depuis_str(&role).unwrap_or(Role::Lecture),
        cree_le,
        restreint: false,
        emplacements: Vec::new(),
    }
}

impl Base {
    /// Nombre d'utilisateurs (0 = premier lancement).
    pub async fn nombre_utilisateurs(&self) -> Resultat<i64> {
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM utilisateurs")
            .fetch_one(&self.pool)
            .await?)
    }

    /// Liste des utilisateurs.
    pub async fn utilisateurs(&self) -> Resultat<Vec<Utilisateur>> {
        let lignes: Vec<LigneUtilisateur> = sqlx::query_as(
            "SELECT id, nom, role, cree_le FROM utilisateurs ORDER BY nom COLLATE NOCASE",
        )
        .fetch_all(&self.pool)
        .await?;
        self.avec_portees(lignes.into_iter().map(depuis_ligne).collect())
            .await
    }

    /// Renseigne l'accès limité par emplacement de chaque utilisateur.
    async fn avec_portees(&self, mut liste: Vec<Utilisateur>) -> Resultat<Vec<Utilisateur>> {
        let restreints: Vec<(i64, i64)> = sqlx::query_as("SELECT id, restreint FROM utilisateurs")
            .fetch_all(&self.pool)
            .await?;
        let acces: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT utilisateur_id, emplacement_id FROM utilisateur_emplacements ORDER BY emplacement_id",
        )
        .fetch_all(&self.pool)
        .await?;
        for u in &mut liste {
            u.restreint = restreints.iter().any(|(id, r)| *id == u.id && *r != 0);
            u.emplacements = acces
                .iter()
                .filter(|(id, _)| *id == u.id)
                .map(|(_, e)| *e)
                .collect();
        }
        Ok(liste)
    }

    /// Enregistre l'accès limité d'un utilisateur (si demandé).
    async fn ecrire_portee(&self, id: i64, d: &DonneesUtilisateur) -> Resultat<()> {
        if let Some(r) = d.restreint {
            sqlx::query("UPDATE utilisateurs SET restreint = ? WHERE id = ?")
                .bind(i64::from(r))
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        if let Some(liste) = &d.emplacements {
            sqlx::query("DELETE FROM utilisateur_emplacements WHERE utilisateur_id = ?")
                .bind(id)
                .execute(&self.pool)
                .await?;
            for e in liste {
                // Un emplacement inexistant est ignoré (clé étrangère).
                sqlx::query(
                    "INSERT OR IGNORE INTO utilisateur_emplacements (utilisateur_id, emplacement_id) \
                     SELECT ?, id FROM emplacements WHERE id = ?",
                )
                .bind(id)
                .bind(e)
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(())
    }

    /// Un utilisateur par identifiant.
    pub async fn utilisateur(&self, id: i64) -> Resultat<Utilisateur> {
        let ligne: Option<LigneUtilisateur> =
            sqlx::query_as("SELECT id, nom, role, cree_le FROM utilisateurs WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let u = ligne
            .map(depuis_ligne)
            .ok_or_else(|| Erreur::introuvable("Utilisateur introuvable"))?;
        Ok(self.avec_portees(vec![u]).await?.remove(0))
    }

    /// Vrai si l'utilisateur a déjà vu (ou passé) le tutoriel.
    pub async fn tutoriel_vu(&self, id: i64) -> Resultat<bool> {
        let vu: Option<i64> =
            sqlx::query_scalar("SELECT tutoriel_vu FROM utilisateurs WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        vu.map(|v| v != 0)
            .ok_or_else(|| Erreur::introuvable("Utilisateur introuvable"))
    }

    /// Note que l'utilisateur a vu le tutoriel (ou demande à le revoir : `false`).
    pub async fn marquer_tutoriel(&self, id: i64, vu: bool) -> Resultat<()> {
        sqlx::query("UPDATE utilisateurs SET tutoriel_vu = ? WHERE id = ?")
            .bind(i64::from(vu))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Crée un utilisateur.
    pub async fn creer_utilisateur(&self, d: &DonneesUtilisateur) -> Resultat<Utilisateur> {
        let nom = nettoyer(&d.nom);
        if nom.is_empty() || nom.chars().count() > 50 {
            return Err(Erreur::invalide("Le nom doit contenir 1 à 50 caractères"));
        }
        let pin = d
            .pin
            .clone()
            .ok_or_else(|| Erreur::invalide("Le code PIN est obligatoire"))?;
        valider_pin(&pin)?;
        let hash = hacher_pin(pin).await?;
        let date = maintenant();
        let id = sqlx::query(
            "INSERT INTO utilisateurs (nom, pin_hash, role, cree_le, tutoriel_vu) VALUES (?, ?, ?, ?, 0)",
        )
        .bind(&nom)
        .bind(&hash)
        .bind(d.role.as_str())
        .bind(&date)
        .execute(&self.pool)
        .await
        .map_err(|e| Erreur::depuis_sqlx(e, "Un utilisateur porte déjà ce nom"))?
        .last_insert_rowid();
        self.ecrire_portee(id, d).await?;
        self.utilisateur(id).await
    }

    /// Nombre d'administrateurs, hors l'utilisateur indiqué.
    async fn autres_admins(&self, sauf: i64) -> Resultat<i64> {
        Ok(
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM utilisateurs WHERE role = 'admin' AND id <> ?",
            )
            .bind(sauf)
            .fetch_one(&self.pool)
            .await?,
        )
    }

    /// Modifie un utilisateur (nom, rôle, et PIN si fourni).
    pub async fn modifier_utilisateur(
        &self,
        id: i64,
        d: &DonneesUtilisateur,
    ) -> Resultat<Utilisateur> {
        let actuel = self.utilisateur(id).await?;
        let nom = nettoyer(&d.nom);
        if nom.is_empty() || nom.chars().count() > 50 {
            return Err(Erreur::invalide("Le nom doit contenir 1 à 50 caractères"));
        }
        if actuel.role == Role::Admin && d.role != Role::Admin && self.autres_admins(id).await? == 0
        {
            return Err(Erreur::invalide(
                "Impossible : il doit rester au moins un administrateur",
            ));
        }
        sqlx::query("UPDATE utilisateurs SET nom = ?, role = ? WHERE id = ?")
            .bind(&nom)
            .bind(d.role.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Un utilisateur porte déjà ce nom"))?;
        self.ecrire_portee(id, d).await?;
        if let Some(pin) = d.pin.clone().filter(|p| !p.is_empty()) {
            valider_pin(&pin)?;
            let hash = hacher_pin(pin).await?;
            sqlx::query("UPDATE utilisateurs SET pin_hash = ? WHERE id = ?")
                .bind(&hash)
                .bind(id)
                .execute(&self.pool)
                .await?;
            // Changement de PIN : on déconnecte les autres appareils.
            sqlx::query("DELETE FROM sessions WHERE utilisateur_id = ?")
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        self.utilisateur(id).await
    }

    /// Supprime un utilisateur (ses mouvements restent dans l'historique).
    pub async fn supprimer_utilisateur(&self, id: i64) -> Resultat<()> {
        let actuel = self.utilisateur(id).await?;
        if actuel.role == Role::Admin && self.autres_admins(id).await? == 0 {
            return Err(Erreur::invalide(
                "Impossible de supprimer le dernier administrateur",
            ));
        }
        sqlx::query("DELETE FROM utilisateurs WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Vérifie le PIN d'un utilisateur.
    pub async fn verifier_pin(&self, id: i64, pin: &str) -> Resultat<Utilisateur> {
        let hash: Option<String> =
            sqlx::query_scalar("SELECT pin_hash FROM utilisateurs WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let hash = hash.ok_or_else(|| Erreur::introuvable("Utilisateur introuvable"))?;
        if pin_correspond(pin.to_string(), hash).await {
            self.utilisateur(id).await
        } else {
            Err(Erreur::PinIncorrect)
        }
    }

    /// Ouvre une session et renvoie le jeton (à transmettre au client, jamais stocké en clair).
    pub async fn ouvrir_session(&self, utilisateur_id: i64) -> Resultat<String> {
        let mut octets = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut octets);
        let jeton = hex::encode(octets);
        let expire = (chrono::Utc::now() + chrono::Duration::days(DUREE_SESSION_JOURS))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        sqlx::query(
            "INSERT INTO sessions (jeton_hash, utilisateur_id, cree_le, expire_le) VALUES (?, ?, ?, ?)",
        )
        .bind(empreinte_jeton(&jeton))
        .bind(utilisateur_id)
        .bind(maintenant())
        .bind(expire)
        .execute(&self.pool)
        .await?;
        Ok(jeton)
    }

    /// Retrouve l'utilisateur d'une session valide.
    pub async fn session(&self, jeton: &str) -> Resultat<Utilisateur> {
        let ligne: Option<LigneUtilisateur> = sqlx::query_as(
            "SELECT u.id, u.nom, u.role, u.cree_le FROM sessions s \
             JOIN utilisateurs u ON u.id = s.utilisateur_id \
             WHERE s.jeton_hash = ? AND s.expire_le > ?",
        )
        .bind(empreinte_jeton(jeton))
        .bind(maintenant())
        .fetch_optional(&self.pool)
        .await?;
        let u = ligne.map(depuis_ligne).ok_or(Erreur::NonAuthentifie)?;
        Ok(self.avec_portees(vec![u]).await?.remove(0))
    }

    /// Ferme une session (déconnexion).
    pub async fn fermer_session(&self, jeton: &str) -> Resultat<()> {
        sqlx::query("DELETE FROM sessions WHERE jeton_hash = ?")
            .bind(empreinte_jeton(jeton))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Supprime les sessions expirées.
    pub async fn purger_sessions(&self) -> Resultat<u64> {
        Ok(sqlx::query("DELETE FROM sessions WHERE expire_le <= ?")
            .bind(maintenant())
            .execute(&self.pool)
            .await?
            .rows_affected())
    }
}
