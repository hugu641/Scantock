//! Postes de scan : liens permanents à imprimer en QR code.
//!
//! Un poste de scan permet à n'importe quel téléphone du réseau, sans connexion ni
//! PC allumé, de scanner un article puis d'ajouter ou retirer du stock. Les
//! mouvements sont enregistrés au nom de l'utilisateur rattaché au poste.

use rand::RngCore;
use serde::Serialize;

use crate::base::{maintenant, nettoyer, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::Role;

/// Nombre maximal de postes de scan.
const POSTES_MAX: i64 = 50;

/// Un poste de scan (lien permanent).
#[derive(Debug, Clone, Serialize)]
pub struct PosteScan {
    pub id: i64,
    pub nom: String,
    /// Jeton secret présent dans le lien du QR code.
    pub jeton: String,
    /// Utilisateur au nom duquel les mouvements sont enregistrés.
    pub utilisateur_id: i64,
    pub utilisateur: String,
    pub role: Role,
    pub cree_le: String,
}

type Ligne = (i64, String, String, i64, String, String, String);

fn depuis_ligne((id, nom, jeton, utilisateur_id, utilisateur, role, cree_le): Ligne) -> PosteScan {
    PosteScan {
        id,
        nom,
        jeton,
        utilisateur_id,
        utilisateur,
        role: Role::depuis_str(&role).unwrap_or(Role::Lecture),
        cree_le,
    }
}

const SELECT: &str = "SELECT p.id, p.nom, p.jeton, p.utilisateur_id, u.nom, u.role, p.cree_le
     FROM postes_scan p JOIN utilisateurs u ON u.id = p.utilisateur_id";

fn nouveau_jeton() -> String {
    let mut octets = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut octets);
    hex::encode(octets)
}

fn valider_nom(nom: &str) -> Resultat<String> {
    let nom = nettoyer(nom).replace('\n', " ");
    if nom.is_empty() {
        return Err(Erreur::invalide(
            "Donnez un nom au poste (ex : Atelier, Réserve)",
        ));
    }
    if nom.chars().count() > 80 {
        return Err(Erreur::invalide("Nom trop long (80 caractères au plus)"));
    }
    Ok(nom)
}

impl Base {
    /// Liste des postes de scan.
    pub async fn postes_scan(&self) -> Resultat<Vec<PosteScan>> {
        let lignes: Vec<Ligne> = sqlx::query_as(&format!("{SELECT} ORDER BY p.nom COLLATE NOCASE"))
            .fetch_all(&self.pool)
            .await?;
        Ok(lignes.into_iter().map(depuis_ligne).collect())
    }

    /// Un poste de scan par identifiant.
    pub async fn poste_scan(&self, id: i64) -> Resultat<PosteScan> {
        let ligne: Option<Ligne> = sqlx::query_as(&format!("{SELECT} WHERE p.id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        ligne
            .map(depuis_ligne)
            .ok_or_else(|| Erreur::introuvable("Poste de scan introuvable"))
    }

    /// Crée un poste de scan rattaché à un utilisateur pouvant modifier le stock.
    pub async fn creer_poste_scan(&self, nom: &str, utilisateur_id: i64) -> Resultat<PosteScan> {
        let nom = valider_nom(nom)?;
        let u = self.utilisateur(utilisateur_id).await?;
        if u.role < Role::Utilisateur {
            return Err(Erreur::invalide(
                "Cet utilisateur est en lecture seule : il ne peut pas modifier le stock",
            ));
        }
        let nombre: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM postes_scan")
            .fetch_one(&self.pool)
            .await?;
        if nombre >= POSTES_MAX {
            return Err(Erreur::invalide("Trop de postes de scan"));
        }
        let id = sqlx::query(
            "INSERT INTO postes_scan (nom, jeton, utilisateur_id, cree_le) VALUES (?, ?, ?, ?)",
        )
        .bind(&nom)
        .bind(nouveau_jeton())
        .bind(utilisateur_id)
        .bind(maintenant())
        .execute(&self.pool)
        .await?
        .last_insert_rowid();
        self.poste_scan(id).await
    }

    /// Change le lien d'un poste (QR perdu ou volé) : l'ancien QR ne fonctionne plus.
    pub async fn renouveler_poste_scan(&self, id: i64) -> Resultat<PosteScan> {
        let n = sqlx::query("UPDATE postes_scan SET jeton = ? WHERE id = ?")
            .bind(nouveau_jeton())
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Poste de scan introuvable"));
        }
        self.poste_scan(id).await
    }

    /// Supprime un poste de scan : son QR code ne fonctionne plus.
    pub async fn supprimer_poste_scan(&self, id: i64) -> Resultat<()> {
        sqlx::query("DELETE FROM postes_scan WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
